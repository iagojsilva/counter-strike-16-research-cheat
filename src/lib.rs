use libc::c_int;
use std::{ffi::c_char, sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
}};

use crate::{goldsrc_entity_types::GetRelativeMouseStateFunction, runtime::Runtime};

mod engine;
mod goldsrc_entity_types;
mod overlay;
mod runtime;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();
static ORIGINAL_MOUSE: OnceLock<GetRelativeMouseStateFunction> = OnceLock::new();
// Skip nested/concurrent initialization instead of blocking inside a foreign callback.
static INITIALIZING: AtomicBool = AtomicBool::new(false);
static REPORTED_INIT_ERROR: AtomicBool = AtomicBool::new(false);

struct InitializationGuard;
impl Drop for InitializationGuard {
    fn drop(&mut self) {
        INITIALIZING.store(false, Ordering::Release);
    }
}

fn report_init_error(error: &engine::InitError) {
    if !REPORTED_INIT_ERROR.swap(true, Ordering::Relaxed) {
        let message = format!("hello_cs: {error}\n");
        // SAFETY: write borrows this initialized buffer only during the call.
        // Diagnostics are best effort; a failed write must not panic across FFI.
        unsafe {
            libc::write(libc::STDERR_FILENO, message.as_ptr().cast(), message.len());
        }
    }
}

/// Forwards mouse input and attempts optional overlay initialization.
///
/// # Safety
/// Non-null output pointers must be aligned and writable for one c_int.
/// Initial setup must run on the engine thread at a point where the HUD slot
/// is not concurrently accessed. The supported engine and this library must
/// remain loaded while hooks are installed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SDL_GetRelativeMouseState(x: *mut c_int, y: *mut c_int) -> u32 {
    let mut original = ORIGINAL_MOUSE.get().copied();
    if RUNTIME.get().is_none()
        && INITIALIZING
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
    {
        let _guard = InitializationGuard;
        // Recheck after acquiring the initialization guard.
        original = ORIGINAL_MOUSE.get().copied();
        if original.is_none() {
            match engine::EngineApi::resolve_original_get_relative_mouse_state_function() {
                Ok(function) => {
                    let _ = ORIGINAL_MOUSE.set(function);
                    original = Some(function);
                }
                Err(error) => report_init_error(&error),
            }
        }
        if original.is_some() && RUNTIME.get().is_none() {
            match engine::EngineApi::new() {
                Ok(engine) => {
                    let runtime = Runtime::new(
                        engine,
                        overlay::Overlay {
                            color: [0, 255, 0, 255],
                            enemies_only: true,
                        },
                    );
                    if RUNTIME.set(runtime).is_ok()
                        && let Some(runtime) = RUNTIME.get()
                    {
                        // SAFETY: SDL entry contract supplies the quiescent engine
                        // thread; all callback dependencies have now been published.
                        unsafe {
                            runtime.install_hooks(HookedHud_Redraw, HookedHud_Key_Event);
                        }
                    }
                }
                // Leave RUNTIME empty so a later input call can retry.
                Err(error) => report_init_error(&error),
            }
        }
    }
    if let Some(original) = original.or_else(|| ORIGINAL_MOUSE.get().copied()) {
        // SAFETY: forward caller-provided outputs to the resolved SDL function.
        return unsafe { original(x, y) };
    }
    // SAFETY: SDL permits null outputs; the caller guarantees validity otherwise.
    unsafe {
        if !x.is_null() {
            *x = 0;
        }
        if !y.is_null() {
            *y = 0;
        }
    }
    0
}

/// # Safety
/// Invoked by the supported engine during HUD redraw, with valid engine state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn HookedHud_Redraw(time: f32, intermission: c_int) -> c_int {
    match RUNTIME.get() {
        // SAFETY: forwarded engine callback contract; no lock is held over FFI.
        Some(runtime) => unsafe { runtime.redraw(time, intermission) },
        None => 0,
    }
}

/// # Safety
/// Invoked by the supported engine during HUD key event, with valid engine state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn HookedHud_Key_Event(down: c_int, keynum: c_int, current_binding: *const c_char) -> c_int {
    match RUNTIME.get() {
        // SAFETY: forwarded engine callback contract; no lock is held over FFI.
        Some(runtime) => unsafe { runtime.key_event(down, keynum, current_binding) },
        None => 0,
    }
}