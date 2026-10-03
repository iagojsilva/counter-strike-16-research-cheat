use std::ffi::c_int;

use crate::engine::{EngineApi, PlayerDrawingInfo};

struct Line {
    x: i64,
    y: i64,
    w: i64,
    h: i64,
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
        CSColor {
            r: i32::from(self.color[0]),
            g: i32::from(self.color[1]),
            b: i32::from(self.color[2]),
            a: i32::from(self.color[3]),
        }
    }
    fn draw_rectangle(&self, edges: [Line; 4], engine: &EngineApi, width: i32, height: i32) {
        let CSColor { r, g, b, a } = self.i32_color();
        for edge in edges {
            if let Some([x, y, w, h]) = clip_line(edge, width, height) {
                engine.fill_rgba(x, y, w, h, r, g, b, a);
            }
        }
    }
    pub fn draw_players(&self, engine: &EngineApi) {
        let screen_info = match engine.screen_info() {
            Ok(info) => info,
            Err(_) => return,
        };

        let Some(local) = engine.local_player_info() else {
            return;
        };
        let Some(indices) = engine.player_indices() else {
            return;
        };
        for index in indices {
            let PlayerDrawingInfo { x, y, z, is_enemy } =
                match engine.players_drawing_info(index, &local) {
                    Some(info) => info,
                    None => continue,
                };

            if self.enemies_only && !is_enemy {
                continue;
            }

            let torso_up = 28.0;
            let torso_down = 36.0;

            let coords_head = [x, y, z + torso_up];
            let coords_feet = [x, y, z - torso_down];

            let Some(screen_head) = engine.world_to_screen(coords_head) else {
                continue;
            };
            let Some(screen_feet) = engine.world_to_screen(coords_feet) else {
                continue;
            };

            let head_x = ((screen_head.x + 1.0) * 0.5 * screen_info.i_width as f32) as c_int as i64;
            let head_y =
                ((1.0 - screen_head.y) * 0.5 * screen_info.i_height as f32) as c_int as i64;

            let feet_x = ((screen_feet.x + 1.0) * 0.5 * screen_info.i_width as f32) as c_int as i64;
            let feet_y =
                ((1.0 - screen_feet.y) * 0.5 * screen_info.i_height as f32) as c_int as i64;

            let top = head_y.min(feet_y);
            let bottom = head_y.max(feet_y);

            let box_height = bottom - top;
            if box_height <= 0 {
                continue;
            }
            let box_width = box_height / 2;

            let center_x = (head_x + feet_x) / 2;
            let left = center_x - box_width / 2;
            let right = center_x + box_width / 2;

            let thickness = ((box_height as f32 * 0.015).round() as i64).clamp(1, 5);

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

            self.draw_rectangle(
                [left_line, right_line, top_line, bottom_line],
                engine,
                screen_info.i_width,
                screen_info.i_height,
            );
        }
    }
}

fn clip_line(line: Line, width: i32, height: i32) -> Option<[i32; 4]> {
    if width <= 0 || height <= 0 || line.w <= 0 || line.h <= 0 {
        return None;
    }
    let left = line.x.max(0);
    let top = line.y.max(0);
    let right = line.x.saturating_add(line.w).min(i64::from(width));
    let bottom = line.y.saturating_add(line.h).min(i64::from(height));
    if right <= left || bottom <= top {
        return None;
    }
    Some([
        left as i32,
        top as i32,
        (right - left) as i32,
        (bottom - top) as i32,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clips_edges_without_overflow_or_negative_dimensions() {
        assert_eq!(
            clip_line(
                Line {
                    x: -5,
                    y: 2,
                    w: 20,
                    h: 3
                },
                10,
                10
            ),
            Some([0, 2, 10, 3])
        );
        assert!(
            clip_line(
                Line {
                    x: 20,
                    y: 2,
                    w: 5,
                    h: 3
                },
                10,
                10
            )
            .is_none()
        );
        assert!(
            clip_line(
                Line {
                    x: i64::MAX,
                    y: 2,
                    w: 20,
                    h: 3
                },
                10,
                10
            )
            .is_none()
        );
        assert!(
            clip_line(
                Line {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 3
                },
                10,
                10
            )
            .is_none()
        );
    }
}
