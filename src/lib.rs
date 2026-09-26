use libc::{c_char, c_int, c_void};
use std::{ffi::c_short, sync::OnceLock};
use thiserror::Error;

type GetRelativeMouseStateFunction = unsafe extern "C" fn(*mut c_int, *mut c_int) -> u32;
static ORIGINAL_GET_RELATIVE_MOUSE_STATE: OnceLock<GetRelativeMouseStateFunction> = OnceLock::new();

type HudRedrawFunction = unsafe extern "C" fn(f32, c_int) -> c_int;
static ORIGINAL_HUD_REDRAW: OnceLock<HudRedrawFunction> = OnceLock::new();

static BASE_ADDRESSES: OnceLock<BaseAddresses> = OnceLock::new();

const HUD_VID_REDRAW_SLOT_OFFSET: usize = 0x00f2002c;

const PREDICTED_PLAYERS_OFFSET: usize = 0x36e3e0;
const PREDICTED_PLAYER_SIZE: usize = 0x28;

const GENGFUNCS_STRUCT_OFFSET: usize = 0x00958260;
const GET_SCREEN_INFO_FUNCTION_OFFSET: usize = 0x30;
const P_TRI_API_STRUCT_OFFSET: usize = 0x148;
const WORLD_TO_SCREEN_OFFSET: usize = 0x30;

#[repr(C)]
struct ScreenInfo {
    i_size: c_int,
    i_width: c_int,
    i_height: c_int,
    i_flags: c_int,
    i_char_height: c_int,
    i_char_widths: [c_short; 256],
}

type GetScreenInfoFunction = unsafe extern "C" fn(*mut ScreenInfo) -> c_int;
static GET_SCREEN_INFO: OnceLock<GetScreenInfoFunction> = OnceLock::new();

type ScreenTransformFunction = unsafe extern "C" fn(*const f32, *mut f32) -> c_int;
static SCREEN_TRANSFORM: OnceLock<ScreenTransformFunction> = OnceLock::new();

const FILL_RGBA_FUNCTION_OFFSET: usize = 0x04 * 11;
type FillRGBAFunction =
    unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_int, c_int, c_int, c_int) -> ();
static FILL_RGBA: OnceLock<FillRGBAFunction> = OnceLock::new();

#[derive(Copy, Clone)]
struct BaseAddresses {
    hw: usize,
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

    // Resolve the already-loaded SDL library independently of the installation directory.
    const SDL_PATH: &[u8] = b"libSDL2-2.0.so.0\0";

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
        // SDL permits null output pointers. Never leave movement values uninitialized.
        unsafe {
            if !x.is_null() {
                *x = 0;
            }
            if !y.is_null() {
                *y = 0;
            }
        }
        return 0;
    };

    let _ = install_hud_redraw_init_hook();
    let _ = get_screen_transform_function();
    let _ = get_fill_rgba_function();
    let _ = get_screen_info_function();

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

fn get_screen_info_function() {
    if GET_SCREEN_INFO.get().is_some() {
        return;
    }

    let addresses = match find_base_addresses() {
        Ok(base_addresses) => base_addresses,
        Err(err) => {
            log(&err.to_string());
            return;
        }
    };

    let get_screen_info_slot =
        (addresses.hw + GENGFUNCS_STRUCT_OFFSET + GET_SCREEN_INFO_FUNCTION_OFFSET) as *const *const c_void;

    let get_screen_info_ptr = unsafe { std::ptr::read(get_screen_info_slot) };
    let function =
        unsafe { std::mem::transmute::<*const c_void, GetScreenInfoFunction>(get_screen_info_ptr) };

    let _ = GET_SCREEN_INFO.set(function);
}

fn get_fill_rgba_function() {
    if FILL_RGBA.get().is_some() {
        return;
    }

    let addresses = match find_base_addresses() {
        Ok(base_addresses) => base_addresses,
        Err(err) => {
            log(&err.to_string());
            return;
        }
    };

    let fill_rgba_address_slot =
        (addresses.hw + GENGFUNCS_STRUCT_OFFSET + FILL_RGBA_FUNCTION_OFFSET) as *const usize;

    let fill_rgba_address = unsafe { std::ptr::read(fill_rgba_address_slot) as *const usize };

    let function =
        unsafe { std::mem::transmute::<*const usize, FillRGBAFunction>(fill_rgba_address) };

    let _ = FILL_RGBA.set(function);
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

    let world_to_screen_address =
        (p_tri_api as usize + WORLD_TO_SCREEN_OFFSET) as *const *const c_void;
    let function_address = unsafe { std::ptr::read(world_to_screen_address) };

    if function_address.is_null() {
        return;
    }

    let function =
        unsafe { std::mem::transmute::<*const c_void, ScreenTransformFunction>(function_address) };

    let _ = SCREEN_TRANSFORM.set(function);
}

struct Line {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Line {
    fn draw(&self) {
        let fill_rgba = match FILL_RGBA.get() {
            Some(function) => function,
            None => return,
        };
        let r = 255;
        let g = 0;
        let b = 0;
        let a = 255;
        unsafe {
            fill_rgba(self.x, self.y, self.w, self.h, r, g, b, a);
        }
    }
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

        let screen_transform = match SCREEN_TRANSFORM.get() {
            Some(function) => function,
            None => return,
        };

        let get_screen_info = match GET_SCREEN_INFO.get() {
            Some(function) => function,
            None => return,
        };

        let mut screen_info = ScreenInfo {
            i_size: std::mem::size_of::<ScreenInfo>() as c_int,
            i_width: 0,
            i_height: 0,
            i_flags: 0,
            i_char_height: 0,
            i_char_widths: [0; 256],
        };

        let _ = unsafe {
            get_screen_info(&mut screen_info);
        };

        let torso_up = 28.0;
        let torso_down = 36.0;

        let coords_head = [x, y, z + torso_up];
        let coords_feet = [x, y, z - torso_down];

        let mut screen_head = [0.0_f32; 2];
        let mut screen_feet = [0.0_f32; 2];

        let head_behind =
            unsafe { screen_transform(coords_head.as_ptr(), screen_head.as_mut_ptr()) };

        let feet_behind =
            unsafe { screen_transform(coords_feet.as_ptr(), screen_feet.as_mut_ptr()) };

        if head_behind == 0 && feet_behind == 0 {
            let head_x = ((screen_head[0] + 1.0) * 0.5 * screen_info.i_width as f32) as c_int;
            let head_y = ((1.0 - screen_head[1]) * 0.5 * screen_info.i_height as f32) as c_int;

            let feet_x = ((screen_feet[0] + 1.0) * 0.5 * screen_info.i_width as f32) as c_int;
            let feet_y = ((1.0 - screen_feet[1]) * 0.5 * screen_info.i_height as f32) as c_int;

            let top = head_y.min(feet_y);
            let bottom = head_y.max(feet_y);

            let box_height = bottom - top;
            let box_width = box_height / 2;

            let center_x = (head_x + feet_x) / 2;
            let left = center_x - box_width / 2;
            let right = center_x + box_width / 2;

            let thickness = ((box_height as f32 * 0.015).round() as c_int).clamp(1, 5);

            let left_line = Line {
                x: left,
                y: top,
                w: thickness,
                h: box_height,
            };

            let right_line = Line {
                x: right - thickness,
                y: top,
                w: thickness,
                h: box_height,
            };

            let top_line = Line {
                x: left,
                y: top,
                w: box_width,
                h: thickness,
            };

            let bottom_line = Line {
                x: left,
                y: bottom - thickness,
                w: box_width,
                h: thickness,
            };

            Line::draw(&left_line);
            Line::draw(&right_line);
            Line::draw(&top_line);
            Line::draw(&bottom_line);
        }
    }
}

fn find_base_addresses() -> Result<BaseAddresses, BaseAddressError> {
    let _ = match BASE_ADDRESSES.get().copied() {
        Some(base_addresses) => return Ok(base_addresses),
        None => {}
    };
    let maps = std::fs::read_to_string("/proc/self/maps").map_err(BaseAddressError::ReadMaps)?;
    let mut hw_address: Option<usize> = None;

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
    }

    let hw_address = match hw_address {
        Some(result) => result,
        None => {
            return Err(BaseAddressError::AddressNotFound {
                name: String::from("hw_address"),
            });
        }
    };

    let base_addresses = BaseAddresses { hw: hw_address };

    let _ = BASE_ADDRESSES.set(base_addresses);

    return Ok(base_addresses);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn HookedHud_Redraw(time: f32, intermission: c_int) -> c_int {
    let Some(original) = ORIGINAL_HUD_REDRAW.get().copied() else {
        return 0;
    };

    let result = unsafe { original(time, intermission) };
    print_players_position();

    result
}
