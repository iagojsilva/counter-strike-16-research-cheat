use libc::{c_char, c_int, c_void};
use std::sync::OnceLock;
use thiserror::Error;

mod engine;
use crate::engine::*;

mod goldsrc_entity_types;
use crate::goldsrc_entity_types::*;

const FILL_RGBA_FUNCTION_OFFSET: usize = 0x04 * 11;
const HUD_VID_REDRAW_SLOT_OFFSET: usize = 0x00f2002c;
const GENGFUNCS_STRUCT_OFFSET: usize = 0x00958260;
const GET_MAX_CLIENTS_FUNCTION_OFFSET: usize = 0x90;
const GET_ENTITY_BY_INDEX_FUNCTION_OFFSET: usize = 0xd4;
const GET_SCREEN_INFO_FUNCTION_OFFSET: usize = 0x30;
const P_TRI_API_STRUCT_OFFSET: usize = 0x148;
const WORLD_TO_SCREEN_OFFSET: usize = 0x30;
const GET_LOCAL_PLAYER_FUNCTION_OFFSET: usize = 51 * 4;

static ORIGINAL_GET_RELATIVE_MOUSE_STATE: OnceLock<GetRelativeMouseStateFunction> = OnceLock::new();
static ORIGINAL_HUD_REDRAW: OnceLock<HudRedrawFunction> = OnceLock::new();
static BASE_ADDRESSES: OnceLock<BaseAddresses> = OnceLock::new();
static GET_SCREEN_INFO: OnceLock<GetScreenInfoFunction> = OnceLock::new();
static GET_ENTITY_BY_INDEX: OnceLock<GetEntityByIndexFunction> = OnceLock::new();
static GET_MAX_CLIENTS: OnceLock<GetMaxClientsFunction> = OnceLock::new();
static SCREEN_TRANSFORM: OnceLock<ScreenTransformFunction> = OnceLock::new();
static FILL_RGBA: OnceLock<FillRGBAFunction> = OnceLock::new();
static GET_LOCAL_PLAYER: OnceLock<GetLocalPlayerFunction> = OnceLock::new();
static PLAYER_INFO_ADDRESS: OnceLock<usize> = OnceLock::new();
static ENGINE_API: OnceLock<EngineApi> = OnceLock::new();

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

fn get_player_info_array() {
    if PLAYER_INFO_ADDRESS.get().is_some() {
        return;
    }

    const CLIENT_PATH: &[u8] = b"/home/iago/probe/hello_cs/HLCS/game/cstrike/cl_dlls/client.so\0";

    const SYMBOL_NAME: &[u8] = b"g_PlayerExtraInfo\0";

    let handle = unsafe {
        libc::dlopen(
            CLIENT_PATH.as_ptr().cast::<c_char>(),
            libc::RTLD_NOW | libc::RTLD_NOLOAD,
        )
    };

    if handle.is_null() {
        return;
    }

    let symbol = unsafe { libc::dlsym(handle, SYMBOL_NAME.as_ptr().cast::<c_char>()) };

    if symbol.is_null() {
        return;
    }

    let address = symbol as usize;
    let _ = PLAYER_INFO_ADDRESS.set(address);
}

fn get_player_info(index: usize) -> Option<ExtraPlayerInfo> {
    if index >= 65 {
        return None;
    }

    let address = *PLAYER_INFO_ADDRESS.get()?;

    let array = address as *const ExtraPlayerInfo;

    Some(unsafe { std::ptr::read_volatile(array.add(index)) })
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

    ENGINE_API.get_or_init(|| {
        let api = EngineApi::new();
        api.init();
        api
    });

    let _ = install_hud_redraw_init_hook();
    let _ = get_screen_transform_function();
    let _ = get_fill_rgba_function();
    let _ = get_screen_info_function();
    let _ = get_max_clients_function();
    let _ = get_entity_by_index_function();
    let _ = get_player_info_array();
    let _ = get_local_player_function();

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

fn get_entity_by_index_function() {
    if GET_ENTITY_BY_INDEX.get().is_some() {
        return;
    }

    let addresses = match find_base_addresses() {
        Ok(base_addresses) => base_addresses,
        Err(err) => {
            log(&err.to_string());
            return;
        }
    };

    let get_entity_by_index_slot =
        (addresses.hw + GENGFUNCS_STRUCT_OFFSET + GET_ENTITY_BY_INDEX_FUNCTION_OFFSET)
            as *const *const c_void;

    let get_entity_index_ptr = unsafe { std::ptr::read(get_entity_by_index_slot) };
    let function = unsafe {
        std::mem::transmute::<*const c_void, GetEntityByIndexFunction>(get_entity_index_ptr)
    };

    let _ = GET_ENTITY_BY_INDEX.set(function);
}

fn get_local_player_function() {
    if GET_LOCAL_PLAYER.get().is_some() {
        return;
    }

    let addresses = match find_base_addresses() {
        Ok(base_addresses) => base_addresses,
        Err(err) => {
            log(&err.to_string());
            return;
        }
    };

    let get_local_player_slot = (addresses.hw
        + GENGFUNCS_STRUCT_OFFSET
        + GET_LOCAL_PLAYER_FUNCTION_OFFSET) as *const *const c_void;

    let get_local_player_ptr = unsafe { std::ptr::read(get_local_player_slot) };
    let function = unsafe {
        std::mem::transmute::<*const c_void, GetLocalPlayerFunction>(get_local_player_ptr)
    };

    let _ = GET_LOCAL_PLAYER.set(function);
}

fn get_max_clients_function() {
    if GET_MAX_CLIENTS.get().is_some() {
        return;
    }

    let addresses = match find_base_addresses() {
        Ok(base_addresses) => base_addresses,
        Err(err) => {
            log(&err.to_string());
            return;
        }
    };

    let get_max_clients_slot = (addresses.hw
        + GENGFUNCS_STRUCT_OFFSET
        + GET_MAX_CLIENTS_FUNCTION_OFFSET) as *const *const c_void;

    let get_max_clients_ptr = unsafe { std::ptr::read(get_max_clients_slot) };
    let function =
        unsafe { std::mem::transmute::<*const c_void, GetMaxClientsFunction>(get_max_clients_ptr) };

    let _ = GET_MAX_CLIENTS.set(function);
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

    let get_screen_info_slot = (addresses.hw
        + GENGFUNCS_STRUCT_OFFSET
        + GET_SCREEN_INFO_FUNCTION_OFFSET) as *const *const c_void;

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

fn print_players_position(eng_api: &EngineApi) {
    let get_max_clients = match GET_MAX_CLIENTS.get() {
        Some(function) => function,
        None => return,
    };
    let get_entity_by_index = match GET_ENTITY_BY_INDEX.get() {
        Some(function) => function,
        None => return,
    };
    let get_local_player = match GET_LOCAL_PLAYER.get() {
        Some(function) => function,
        None => return,
    };

    let clients = unsafe { get_max_clients() };

    for index in 1..clients {
        let entity = unsafe { get_entity_by_index(index) };
        if entity.is_null() {
            log("entity is null");
            continue;
        }

        let entity = unsafe { entity.read() };

        if entity.player == 0 {
            continue;
        }

        let player_info = match get_player_info(index as usize) {
            Some(info) => info,
            None => return,
        };

        if player_info.dead != 0 {
            continue;
        }

        let local_player = unsafe { get_local_player() };

        if local_player.is_null() {
            return;
        }

        let local_player = unsafe { local_player.read() };

        let local_player_info = match get_player_info(local_player.index as usize) {
            Some(info) => info,
            None => return,
        };

        if local_player_info.teamnumber == player_info.teamnumber {
            continue;
        }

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

        let x = entity.origin[0];
        let y = entity.origin[1];
        let z = entity.origin[2];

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
    if let Some(eng_api) = ENGINE_API.get() {
        print_players_position(eng_api);
    }

    result
}
