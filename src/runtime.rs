use std::thread::{self, ThreadId};

use crate::{engine::EngineApi, overlay::Overlay};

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
    pub unsafe fn install_hook(&self, hook: crate::goldsrc_entity_types::HudRedrawFunction) {
        // SAFETY: forwarded installation requirements are guaranteed by the caller.
        unsafe {
            self.engine.install_hud_redraw_function(hook);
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

    fn draw(&self) {
        self.overlay.draw_players(&self.engine);
    }
}
