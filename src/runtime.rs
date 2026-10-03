use std::thread::{self, ThreadId};

use crate::{
    engine::EngineApi,
    goldsrc_entity_types::{HudKeyEventFunction, HudRedrawFunction},
    overlay::Overlay,
};

pub struct Runtime {
    overlay: Overlay,
    engine: EngineApi,
    engine_thread: ThreadId,
}

impl Runtime {
    pub fn new(engine: EngineApi, overlay: Overlay) -> Self {
        Self {
            engine,
            overlay,
            engine_thread: thread::current().id(),
        }
    }

    /// # Safety
    /// Initialization must occur on the engine thread at a quiescent point.
    /// The runtime must already be published and the hook must remain loaded.
    pub unsafe fn install_hooks(
        &self,
        redraw_hook: HudRedrawFunction,
        key_event_hook: HudKeyEventFunction,
    ) {
        // SAFETY: forwarded installation requirements are guaranteed by the caller.
        unsafe {
            self.engine.install_hud_redraw_function(redraw_hook);
            self.engine.install_hud_key_event_function(key_event_hook);
        }
    }

    /// # Safety
    /// Called from the engine's HUD redraw phase with its original arguments.
    /// Engine entities must remain valid and stable while the overlay reads them.
    pub unsafe fn redraw(&self, time: f32, intermission: libc::c_int) -> libc::c_int {
        // SAFETY: original callback and arguments were captured from this engine.
        let result = unsafe { (self.engine.original_hud_redraw_function)(time, intermission) };
        if thread::current().id() == self.engine_thread {
            self.draw();
        }
        result
    }

    /// # Safety
    /// Called from the engine's HUD key event phase with its original arguments.
    /// Engine entities must remain valid and stable while the overlay reads them.
    pub unsafe fn key_event(
        &self,
        down: libc::c_int,
        keynum: libc::c_int,
        current_binding: *const libc::c_char,
    ) -> libc::c_int {
        // SAFETY: original callback and arguments were captured from this engine.
        let result =
            unsafe { (self.engine.original_hud_key_event_function)(down, keynum, current_binding) };
        if thread::current().id() == self.engine_thread {
            self.key_event_intercept(down, keynum, current_binding);
        }
        result
    }

    fn draw(&self) {
        self.overlay.draw_players(&self.engine);
    }
    fn key_event_intercept(&self, down: i32, keynum: i32, _: *const libc::c_char) {
        eprintln!("down: {down}, keynum: {keynum}")
    }
}
