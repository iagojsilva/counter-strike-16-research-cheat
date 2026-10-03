use std::ffi::c_int;

use crate::engine::{EngineApi, PlayerDrawingInfo};

pub struct Line {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

struct CSColor {
    r: i32,
    g: i32,
    b: i32,
    a: i32,
}

pub struct Overlay {
    pub color: [u8; 4],
    pub enemies_only: bool,
}
impl Overlay {
    fn i32_color(&self) -> CSColor {
        return CSColor {
            r: i32::from(self.color[0]),
            g: i32::from(self.color[1]),
            b: i32::from(self.color[2]),
            a: i32::from(self.color[3]),
        };
    }
    fn draw_rectangle(&self, left: Line, right: Line, top: Line, bottom: Line, engine: &EngineApi) {
        let CSColor { r, g, b, a } = self.i32_color();
        engine.fill_rgba(left.x, left.y, left.w, left.h, r, g, b, a);
        engine.fill_rgba(right.x, right.y, right.w, right.h, r, g, b, a);
        engine.fill_rgba(top.x, top.y, top.w, top.h, r, g, b, a);
        engine.fill_rgba(bottom.x, bottom.y, bottom.w, bottom.h, r, g, b, a);
    }
    pub fn draw_players(&self, engine: &EngineApi) {
        let screen_info = match engine.screen_info() {
            Ok(info) => info,
            Err(_) => return,
        };

        for index in 1..engine.max_clients() {
            let PlayerDrawingInfo { x, y, z, is_enemy } = match engine.players_drawing_info(index) {
                Some(info) => info,
                None => return,
            };

            if self.enemies_only && !is_enemy {
                continue;
            }

            let torso_up = 28.0;
            let torso_down = 36.0;

            let coords_head = [x, y, z + torso_up];
            let coords_feet = [x, y, z - torso_down];

            let mut screen_head = [0.0_f32; 2];
            let mut screen_feet = [0.0_f32; 2];

            let head_behind =
                engine.world_to_screen(coords_head.as_ptr(), screen_head.as_mut_ptr());

            let feet_behind =
                engine.world_to_screen(coords_feet.as_ptr(), screen_feet.as_mut_ptr());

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

                self.draw_rectangle(left_line, right_line, top_line, bottom_line, engine);
            }
        }
    }
}
