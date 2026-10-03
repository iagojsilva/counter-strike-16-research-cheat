use libc::{c_int, c_void};
use std::sync::OnceLock;

mod engine;

mod overlay;

mod goldsrc_entity_types;

static ENGINE_API: OnceLock<engine::EngineApi> = OnceLock::new();
static OVERLAY: OnceLock<engine::EngineApi> = OnceLock::new();

const BOX_COLOR: [u8; 4] = [0, 255, 0, 255];
const ENEMIES_ONLY: bool = true;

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

#[unsafe(no_mangle)]
pub unsafe extern "C" fn SDL_GetRelativeMouseState(x: *mut c_int, y: *mut c_int) -> u32 {
    let api = match engine::EngineApi::new() {
        Ok(api) => api,
        Err(err) => {
            log(&err.to_string());
            return 0;
        }
    };

    api.install_hud_redraw_function(HookedHud_Redraw);

    let result = unsafe { (api.original_get_relative_mouse_state_function)(x, y) };

    let _ = ENGINE_API.set(api);
    return result;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn HookedHud_Redraw(time: f32, intermission: c_int) -> c_int {
    if let Some(eng_api) = ENGINE_API.get() {
        let result = unsafe { (eng_api.original_hud_redraw_function)(time, intermission) };

        let overlay = overlay::Overlay {
            color: BOX_COLOR,
            enemies_only: ENEMIES_ONLY,
        };

        overlay.draw_players(eng_api);
        return result;
    }
    return 0;
}
