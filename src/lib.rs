use libc::{c_char, c_int, c_void};
use std::{
    ffi::CString,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use thiserror::Error;

type GetRelativeMouseStateFunction = unsafe extern "C" fn(*mut c_int, *mut c_int) -> u32;
static ORIGINAL_GET_RELATIVE_MOUSE_STATE: OnceLock<GetRelativeMouseStateFunction> = OnceLock::new();

type HudRedrawFunction = unsafe extern "C" fn(f32, c_int) -> c_int;
static ORIGINAL_HUD_REDRAW: OnceLock<HudRedrawFunction> = OnceLock::new();

// type = int (int, int, const char *, int, int, int)
type DrawStringReverseClientFunction =
    unsafe extern "C" fn(c_int, c_int, *const c_char, c_int, c_int, c_int) -> c_int;
static DRAW_STRING_REVERSE_CLIENT: OnceLock<DrawStringReverseClientFunction> = OnceLock::new();
static BASE_ADDRESSES: OnceLock<BaseAddresses> = OnceLock::new();

static LAST_COORDINATE_PRINT: OnceLock<Mutex<Instant>> = OnceLock::new();

const HUD_VID_REDRAW_SLOT_OFFSET: usize = 0x00f2002c;

const PREDICTED_PLAYERS_OFFSET: usize = 0x36e3e0;
const PREDICTED_PLAYER_SIZE: usize = 0x28;

// triangleapi_s:
// int version                = +0x00
// 11 function pointers      = +0x04 through +0x2c
// WorldToScreen             = +0x30
const WORLD_TO_SCREEN_OFFSET: usize = 0x30;
const GENGFUNCS_STRUCT_OFFSET: usize = 0x00958260;
const P_TRI_API_STRUCT_OFFSET: usize = 0x148;
type ScreenTransformFunction = unsafe extern "C" fn(*const f32, *mut f32) -> c_int;
static SCREEN_TRANSFORM: OnceLock<ScreenTransformFunction> = OnceLock::new();

const DRAW_STRING_REVERSE_CLIENT_SLOT_OFFSET: usize = 0x0020a160;
const WEAPON_ID_OFFSET: usize = 0x22A4F0;
const WEAPON_NAMES: [&str; 31] = [
    "None",
    "P228",
    "Shield",
    "Scout",
    "HE Grenade",
    "XM1014",
    "C4",
    "MAC-10",
    "AUG",
    "Smoke Grenade",
    "Dual Elites",
    "Five-Seven",
    "UMP45",
    "SG550",
    "Galil",
    "Famas",
    "USP",
    "Glock 18",
    "AWP",
    "MP5 Navy",
    "M249",
    "M3",
    "M4A1",
    "TMP",
    "G3SG1",
    "Flashbang",
    "Desert Eagle",
    "SG552",
    "AK-47",
    "Knife",
    "P90",
];
#[derive(Copy, Clone)]
struct BaseAddresses {
    hw: usize,
    client: usize,
}

#[derive(Debug, Error)]
enum BaseAddressError {
    #[error(transparent)]
    ReadMaps(#[from] std::io::Error),
    #[error(transparent)]
    ConverStringToUsize(#[from] std::num::ParseIntError),
    #[error("spliting at - didn't return nothing")]
    SplitNone,
    #[error("failed to get base address: {name}")]
    AddressNotFound { name: String },
}

fn log(msg: &str) {
    let msg = msg.to_string().into_bytes();

    unsafe {
        libc::write(
            libc::STDERR_FILENO,
            msg.as_ptr().cast::<c_void>(),
            msg.len(),
        );
    }
}

fn find_original_function() -> Option<GetRelativeMouseStateFunction> {
    if let Some(function) = ORIGINAL_GET_RELATIVE_MOUSE_STATE.get() {
        return Some(*function);
    }

    const SDL_PATH: &[u8] = b"/home/iago/Documents/HLCS_Linux/HLCS/game/libSDL2-2.0.so.0\0";

    let handle = unsafe {
        libc::dlopen(
            SDL_PATH.as_ptr().cast::<c_char>(),
            libc::RTLD_NOW | libc::RTLD_NOLOAD,
        )
    };

    if handle.is_null() {
        return None;
    }

    let symbol = unsafe {
        libc::dlsym(
            handle,
            b"SDL_GetRelativeMouseState\0".as_ptr().cast::<c_char>(),
        )
    };

    if symbol.is_null() {
        return None;
    }

    let function =
        unsafe { std::mem::transmute::<*mut c_void, GetRelativeMouseStateFunction>(symbol) };

    let _ = ORIGINAL_GET_RELATIVE_MOUSE_STATE.set(function);

    Some(function)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn SDL_GetRelativeMouseState(x: *mut c_int, y: *mut c_int) -> u32 {
    let Some(original_function) = find_original_function() else {
        return 0;
    };

    let _ = install_hud_redraw_init_hook();
    let _ = get_screen_transform_function();
    let _ = get_draw_string_reverse_client_function();

    unsafe { original_function(x, y) }
}

fn install_hud_redraw_init_hook() -> bool {
    if ORIGINAL_HUD_REDRAW.get().is_some() {
        return true;
    }

    let addresses = match find_base_addresses() {
        Ok(result) => result,
        Err(err) => {
            eprintln!("{err}");
            return false;
        }
    };

    let slot = (addresses.hw + HUD_VID_REDRAW_SLOT_OFFSET) as *mut usize;
    let original_address = unsafe { std::ptr::read(slot) };
    if original_address == 0 {
        return false;
    }

    let original = unsafe { std::mem::transmute::<usize, HudRedrawFunction>(original_address) };

    if ORIGINAL_HUD_REDRAW.set(original).is_err() {
        return true;
    }

    unsafe {
        std::ptr::write(slot, HookedHud_Redraw as *const () as usize);
    }
    true
}

fn get_screen_transform_function() {
    if SCREEN_TRANSFORM.get().is_some() {
        return;
    }

    let addresses = match find_base_addresses() {
        Ok(base_addresses) => base_addresses,
        Err(err) => {
            log(&err.to_string());
            return;
        }
    };

    let p_tri_api_address =
        (addresses.hw + GENGFUNCS_STRUCT_OFFSET + P_TRI_API_STRUCT_OFFSET) as *const *const c_void;
    let p_tri_api = unsafe { std::ptr::read(p_tri_api_address) };

    let world_to_screen_address = (p_tri_api as usize + WORLD_TO_SCREEN_OFFSET) as *const *const c_void;
    let function_address = unsafe {
        std::ptr::read(world_to_screen_address)
    };

    if function_address.is_null() {
        return
    }

    let function = unsafe {
        std::mem::transmute::<*const c_void, ScreenTransformFunction>(function_address)
            
    };

    let _ = SCREEN_TRANSFORM.set(function);
}

fn print_players_position() {
    let addresses = match find_base_addresses() {
        Ok(base_addresses) => base_addresses,
        Err(err) => {
            log(&err.to_string());
            return;
        }
    };

    for index in 0..32 {
        let entry = addresses.hw + PREDICTED_PLAYERS_OFFSET + (index * PREDICTED_PLAYER_SIZE);
        let active = unsafe { std::ptr::read_volatile((entry + 0xc) as *const c_int) };

        if active == 0 {
            continue;
        }

        let x = unsafe { std::ptr::read_volatile((entry + 0x10) as *const f32) };
        let y = unsafe { std::ptr::read_volatile((entry + 0x14) as *const f32) };
        let z = unsafe { std::ptr::read_volatile((entry + 0x18) as *const f32) };
        // log(&format!("player[{index}]: x={x}, y={y}, z={z}\n"));

        let coords = [x, y, z];
        let mut screen = [0.0_f32; 2];

        let screen_transform = match SCREEN_TRANSFORM.get() {
            Some(function) => function,
            None => return,
        };

        let is_behind = unsafe { screen_transform(coords.as_ptr(), screen.as_mut_ptr()) };

        // log(&format!("is_behind: {is_behind}\n"));

        let pixel_x = ((screen[0] + 1.0) * 0.5 * 800.0) as c_int;
        let pixel_y = ((1.0 - screen[1]) * 0.5 * 600.0) as c_int;

        // log(&format!("pixel_x: {pixel_x}, pixel_y: {pixel_y}\n"));

        let draw_string_reverse_client = match DRAW_STRING_REVERSE_CLIENT.get() {
            Some(function) => function,
            None => return,
        };
        if is_behind == 0 {
            unsafe {
                draw_string_reverse_client(pixel_x, pixel_y, b"X\0".as_ptr().cast(), 255, 0, 0);
            }
        }
    }
}

fn get_draw_string_reverse_client_function() {
    if DRAW_STRING_REVERSE_CLIENT.get().is_some() {
        return;
    };

    let addresses = match find_base_addresses() {
        Ok(base_addresses) => base_addresses,
        Err(err) => {
            log(&err.to_string());
            return;
        }
    };

    let slot = addresses.hw + DRAW_STRING_REVERSE_CLIENT_SLOT_OFFSET;

    let function = unsafe { std::mem::transmute::<usize, DrawStringReverseClientFunction>(slot) };

    let _ = DRAW_STRING_REVERSE_CLIENT.set(function);

    return;
}

fn find_base_addresses() -> Result<BaseAddresses, BaseAddressError> {
    let _ = match BASE_ADDRESSES.get().copied() {
        Some(base_addresses) => return Ok(base_addresses),
        None => {}
    };
    let maps = std::fs::read_to_string("/proc/self/maps").map_err(BaseAddressError::ReadMaps)?;
    let mut hw_address: Option<usize> = None;
    let mut client_address: Option<usize> = None;

    for line in maps.lines() {
        let mut fields = line.split_whitespace();

        let Some(range) = fields.next() else {
            continue;
        };

        let _permissions = fields.next();
        let Some(file_offset) = fields.next() else {
            continue;
        };

        let _device = fields.next();
        let _inode = fields.next();
        let path = fields.next().unwrap_or("");

        if file_offset == "00000000" && path.ends_with("/hw.so") {
            let start = range.split_once('-').ok_or(BaseAddressError::SplitNone)?.0;
            hw_address = Some(
                usize::from_str_radix(start, 16).map_err(BaseAddressError::ConverStringToUsize)?,
            );
        }
        if file_offset == "00000000" && path.ends_with("/client.so") {
            let start = range.split_once('-').ok_or(BaseAddressError::SplitNone)?.0;
            client_address = Some(
                usize::from_str_radix(start, 16).map_err(BaseAddressError::ConverStringToUsize)?,
            );
        }
    }

    let hw_address = match hw_address {
        Some(result) => result,
        None => {
            return Err(BaseAddressError::AddressNotFound {
                name: String::from("hw_address"),
            });
        }
    };

    let client_address = match client_address {
        Some(result) => result,
        None => {
            return Err(BaseAddressError::AddressNotFound {
                name: String::from("client_address"),
            });
        }
    };

    let base_addresses = BaseAddresses {
        hw: hw_address,
        client: client_address,
    };

    let _ = BASE_ADDRESSES.set(base_addresses);

    return Ok(base_addresses);
}

fn get_weapon_name() -> Result<CString, String> {
    let addresses = find_base_addresses().map_err(|err| err.to_string())?;
    let weapon_id_address = addresses.client + WEAPON_ID_OFFSET;

    let weapon_id = unsafe { std::ptr::read(weapon_id_address as *const c_int) };

    let weapon_name = usize::try_from(weapon_id)
        .ok()
        .and_then(|id| WEAPON_NAMES.get(id));

    let weapon_name = match weapon_name {
        Some(name) => (*name).to_owned(),
        None => format!("Unknown weapon ({weapon_id})"),
    };

    CString::new(weapon_name).map_err(|err| err.to_string())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn HookedHud_Redraw(time: f32, intermission: c_int) -> c_int {
    let Some(original) = ORIGINAL_HUD_REDRAW.get().copied() else {
        return 0;
    };

    let result = unsafe { original(time, intermission) };
    let draw_string_reverse_client = match DRAW_STRING_REVERSE_CLIENT.get() {
        Some(function) => function,
        None => return result,
    };

    // x=776, y=338, str=0xffbfb170 "40", r=255, g=160, b=0)
    let x = 776;
    let y = 100;
    let r = 255;
    let g = 160;
    let b = 0;
    unsafe {
        let text = match get_weapon_name() {
            Ok(result) => result,
            Err(err) => {
                log(&err);
                return result;
            }
        };
        draw_string_reverse_client(x, y, text.as_ptr(), r, g, b);
    }
    print_players_position();

    // let last_print =
    //     LAST_COORDINATE_PRINT.get_or_init(|| Mutex::new(Instant::now() - Duration::from_secs(2)));

    // if let Ok(mut last_print) = last_print.lock() {
    //     if last_print.elapsed() >= Duration::from_secs(2) {
    //         // print_players_position();
    //         *last_print = Instant::now();
    //     }
    // }

    result
}
