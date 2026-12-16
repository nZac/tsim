//! The debug drawer down the right side: frame rate, world and camera facts,
//! and the hovered tile.

use super::*;

impl Layout {
    pub(in crate::game) fn drawer_width(&self) -> i32 {
        self.t(190)
    }
}

impl Game {
    pub(super) fn draw_drawer(&self, canvas: &mut Canvas, s: &Session, l: &Layout, alpha: u8) {
        let dw = l.drawer_width();
        let ch = canvas.height as i32;
        let x = canvas.width as i32 - dw;
        let top = l.top_h();
        canvas.fill_rect_alpha(x, top, dw, ch - top, BACKGROUND, alpha);
        canvas.fill_rect(x, top, l.ui as i32 * 2, ch - top, ACCENT);
        let pad = l.t(10);
        canvas.text_f(x + pad, top + l.t(9), "DEBUG", l.text, ACCENT);
        let tile = match s.hover {
            Some((tx, tz)) => {
                let t = s.world.height_at(tx as f32 + 0.5, tz as f32 + 0.5);
                let sea = s.world.sea_level;
                if t < sea {
                    (
                        format!("{tx}, {tz}"),
                        format!("WATER, DEPTH {:.1}", sea - t),
                    )
                } else {
                    (format!("{tx}, {tz}"), format!("LAND, ELEV {:.1}", t - sea))
                }
            }
            None => ("-".to_string(), "-".to_string()),
        };
        let rows = [
            ("FPS", self.fps.to_string()),
            ("TICK", s.sim.tick.to_string()),
            ("WORLD", s.world.id_string()),
            ("SEED", format!("{:016X}", s.world.seed)),
            ("SIZE", s.world.size_label().to_string()),
            ("WATER", format!("{}%", s.world.water_pct())),
            (
                "ROTATION",
                format!("{}", s.camera.rot_steps.rem_euclid(4) * 90),
            ),
            (
                "PITCH",
                format!("{}", s.camera.pitch.to_degrees().round() as i32),
            ),
            ("ZOOM", format!("{:.2}", s.camera.zoom)),
            ("CAMERA", format!("{:.1}, {:.1}", s.camera.x, s.camera.y)),
            ("TILE", tile.0),
            ("TERRAIN", tile.1),
        ];
        let right = x + dw - pad;
        let mut y = top + l.t(28);
        for (label, value) in rows {
            canvas.text_f(x + pad, y, label, l.text, DIM);
            let vw = font::text_width(&value, l.text) as i32;
            canvas.text_f(right - vw, y, &value, l.text, TEXT);
            y += l.t(13);
        }
    }
}

pub(super) const DEBUG: PanelDef = PanelDef {
    draw: |g, c, s, l, x| {
        if s.panels.debug || x.preview {
            g.draw_drawer(c, s, l, x.alpha);
        }
    },
    redraw_key: |_, s, h| {
        s.panels.debug.hash(h);
        if s.panels.debug {
            (
                (s.camera.x * 10.0) as i32,
                (s.camera.y * 10.0) as i32,
                s.camera.rot_steps.rem_euclid(4),
                s.camera.pitch.to_degrees().round() as i32,
                (s.camera.zoom * 100.0).round() as i32,
                s.sim.day(),
            )
                .hash(h);
        }
    },
    covers: |g, s, l, x, _| s.panels.debug && x >= g.view_w - l.drawer_width() as f32,
};
