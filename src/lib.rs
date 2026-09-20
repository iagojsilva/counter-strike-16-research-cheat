use libc::{c_char, c_int, c_void};
use std::{
    ffi::CString,
    sync::{Once, OnceLock},
};

type GetRelativeMouseStateFunction = unsafe extern "C" fn(*mut c_int, *mut c_int) -> u32;
static ORIGINAL_GET_RELATIVE_MOUSE_STATE: OnceLock<GetRelativeMouseStateFunction> = OnceLock::new();

type HudVidInitFunction = unsafe extern "C" fn() -> c_int;
static ORIGINAL_HUD_VID_INIT: OnceLock<HudVidInitFunction> = OnceLock::new();

type HudRedrawFunction = unsafe extern "C" fn(f32, c_int) -> c_int;
static ORIGINAL_HUD_REDRAW: OnceLock<HudRedrawFunction> = OnceLock::new();

// type = int (int, int, const char *, int, int, int)
type DrawStringReverseClientFunction =
    unsafe extern "C" fn(c_int, c_int, *const c_char, c_int, c_int, c_int) -> c_int;
static DRAW_STRING_REVERSE_CLIENT: OnceLock<DrawStringReverseClientFunction> =
    OnceLock::new();

static PRINT_ONCE: Once = Once::new();
static PRINT_ONCE_REDRAW: Once = Once::new();

const HUD_VID_INIT_SLOT_OFFSET: usize = 0x00f20028;
const HUD_VID_REDRAW_SLOT_OFFSET: usize = 0x00f2002c;
const DRAW_STRING_REVERSE_CLIENT_SLOT_OFFSET: usize = 0x0020a160;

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

fn hello_cs(caller: &str) {
    let raw_message = format!("Hello counter-striker 1.6 from {caller} \n");
    let message: &[u8] = &raw_message.into_bytes();

    unsafe {
        libc::write(
            libc::STDERR_FILENO,
            message.as_ptr().cast::<c_void>(),
            message.len(),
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

    let _ = install_hud_vid_init_hook();
    let _ = install_hud_redraw_init_hook();

    PRINT_ONCE.call_once(|| {
        hello_cs("SDL_GetRelativeMouseState");
    });

    unsafe { original_function(x, y) }
}

fn install_hud_redraw_init_hook() -> bool {
    if ORIGINAL_HUD_REDRAW.get().is_some() {
        return true;
    }

    let Some(hw_address) = find_hw_base() else {
        return false;
    };

    let slot = (hw_address + HUD_VID_REDRAW_SLOT_OFFSET) as *mut usize;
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

fn install_hud_vid_init_hook() -> bool {
    if ORIGINAL_HUD_VID_INIT.get().is_some() {
        return true;
    }

    let Some(hw_base) = find_hw_base() else {
        return false;
    };

    let slot = (hw_base + HUD_VID_INIT_SLOT_OFFSET) as *mut usize;

    let original_address = unsafe { std::ptr::read(slot) };

    if original_address == 0 {
        return false;
    }

    let original = unsafe { std::mem::transmute::<usize, HudVidInitFunction>(original_address) };

    if ORIGINAL_HUD_VID_INIT.set(original).is_err() {
        return true;
    }

    unsafe {
        std::ptr::write(slot, HookedHUD_VidInit as *const () as usize);
    }

    true
}

fn get_draw_string_reverse_client_function() -> Result<DrawStringReverseClientFunction, bool> {
    if let Some(function) = DRAW_STRING_REVERSE_CLIENT.get() {
        return Ok(function.to_owned());
    };

    let Some(hw_address) = find_hw_base() else {
        return Err(false);
    };

    let slot = hw_address + DRAW_STRING_REVERSE_CLIENT_SLOT_OFFSET;

    let function = unsafe { std::mem::transmute::<usize, DrawStringReverseClientFunction>(slot) };
    return Ok(function);
}

fn find_hw_base() -> Option<usize> {
    let maps = std::fs::read_to_string("/proc/self/maps").ok()?;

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
            let start = range.split_once('-')?.0;
            return usize::from_str_radix(start, 16).ok();
        }
    }

    None
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn HookedHud_Redraw(time: f32, intermission: c_int) -> c_int {
    let Some(original) = ORIGINAL_HUD_REDRAW.get().copied() else {
        return 0;
    };

    let result = unsafe { original(time, intermission) };

    let draw_string_reverse_client = get_draw_string_reverse_client_function();

    if draw_string_reverse_client.is_err() {
        PRINT_ONCE_REDRAW.call_once(|| {
            log("failed to get DrawStringReverseClient function");
        });
    } else {
        let draw_string_reverse_client = draw_string_reverse_client.unwrap();
        // x=776, y=338, str=0xffbfb170 "40", r=255, g=160, b=0)
        let x = 776;
        let y = 338 + 50;
        let r = 255;
        let g = 160;
        let b = 0;
        unsafe {
            let text = CString::new("AK-47").unwrap();
            draw_string_reverse_client(x, y, text.as_ptr(), r, g, b);
        }
    }

    result
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn HookedHUD_VidInit() -> c_int {
    let Some(original) = ORIGINAL_HUD_VID_INIT.get().copied() else {
        return 0;
    };

    let result = unsafe { original() };

    hello_cs("HookedHud_VidInit");

    result
}
