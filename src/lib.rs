use libc::c_int;
use std::sync::OnceLock;

use crate::runtime::Runtime;

mod engine;
mod overlay;
mod runtime;

mod goldsrc_entity_types;

static RUNTIME: OnceLock<runtime::Runtime> = OnceLock::new();

const BOX_COLOR: [u8; 4] = [0, 255, 0, 255];
const ENEMIES_ONLY: bool = true;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn SDL_GetRelativeMouseState(x: *mut c_int, y: *mut c_int) -> u32 {
    let Runtime { overlay: _, engine } = RUNTIME.get_or_init(|| {
        let engine = match engine::EngineApi::new() {
            Ok(engine) => engine,
            Err(err) => {
                panic!("{err}");
            }
        };

        let overlay = overlay::Overlay {
            color: BOX_COLOR,
            enemies_only: ENEMIES_ONLY,
        };

        return Runtime { engine, overlay };
    });
    engine.install_hud_redraw_function(HookedHud_Redraw);

    let result = unsafe { (engine.original_get_relative_mouse_state_function)(x, y) };
    return result;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn HookedHud_Redraw(time: f32, intermission: c_int) -> c_int {
    if let Some(Runtime { overlay, engine }) = RUNTIME.get() {
        let result = unsafe { (engine.original_hud_redraw_function)(time, intermission) };

        overlay.draw_players(engine);
        return result;
    }
    return 0;
}
