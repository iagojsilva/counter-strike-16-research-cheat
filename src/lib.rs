use libc::{c_char, c_int, c_void};
use std::sync::{Once, OnceLock};

type GetRelativeMouseStateFunction =
    unsafe extern "C" fn(*mut c_int, *mut c_int) -> u32;

static PRINT_ONCE: Once = Once::new();

static ORIGINAL_GET_RELATIVE_MOUSE_STATE:
    OnceLock<GetRelativeMouseStateFunction> = OnceLock::new();

#[unsafe(no_mangle)]
pub extern "C" fn HelloCS() {
    const MESSAGE: &[u8] =
        b"Hello CS from SDL_GetRelativeMouseState hook\n";

    unsafe {
        libc::write(
            libc::STDERR_FILENO,
            MESSAGE.as_ptr().cast::<c_void>(),
            MESSAGE.len(),
        );
    }
}

fn find_original_function() -> Option<GetRelativeMouseStateFunction> {
    if let Some(function) = ORIGINAL_GET_RELATIVE_MOUSE_STATE.get() {
        return Some(*function);
    }

    const SDL_PATH: &[u8] =
        b"/home/iago/Documents/HLCS_Linux/HLCS/game/libSDL2-2.0.so.0\0";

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
            b"SDL_GetRelativeMouseState\0"
                .as_ptr()
                .cast::<c_char>(),
        )
    };

    if symbol.is_null() {
        return None;
    }

    let function = unsafe {
        std::mem::transmute::<
            *mut c_void,
            GetRelativeMouseStateFunction,
        >(symbol)
    };

    let _ = ORIGINAL_GET_RELATIVE_MOUSE_STATE.set(function);

    Some(function)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn SDL_GetRelativeMouseState(
    x: *mut c_int,
    y: *mut c_int,
) -> u32 {
    let Some(original_function) = find_original_function() else {
        return 0;
    };

    PRINT_ONCE.call_once(|| {
        HelloCS();
    });

    unsafe { original_function(x, y) }
}