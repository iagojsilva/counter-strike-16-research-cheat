use libc::{c_char, c_int, c_void};
use std::sync::OnceLock;

mod engine;
use crate::engine::*;

mod goldsrc_entity_types;
use crate::goldsrc_entity_types::*;

static ORIGINAL_GET_RELATIVE_MOUSE_STATE: OnceLock<GetRelativeMouseStateFunction> = OnceLock::new();
static ENGINE_API: OnceLock<EngineApi> = OnceLock::new();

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

fn find_original_get_relative_mouse_state_function() -> Option<GetRelativeMouseStateFunction> {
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
    let Some(original_function) = find_original_get_relative_mouse_state_function() else {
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

    if ENGINE_API.get().is_none() {
        let api = match EngineApi::new(HookedHud_Redraw) {
            Ok(api) => api,
            Err(err) => {
                log(&err.to_string());

                // SAFETY: forwards the caller's output pointers to the
                // correctly resolved original SDL function.
                return unsafe { original_function(x, y) };
            }
        };

        let _ = ENGINE_API.set(api);
    }

    unsafe { original_function(x, y) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn HookedHud_Redraw(time: f32, intermission: c_int) -> c_int {
    if let Some(eng_api) = ENGINE_API.get() {
        let result = unsafe { (eng_api.original_hud_redraw_function)(time, intermission) };
        eng_api.print_players_position();
        return result
    }
    return 0
}
