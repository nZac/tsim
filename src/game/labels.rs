//! Things drawn over the world itself: town, industry and stop labels, and
//! the money popups that float up from where it was spent or earned.

use super::*;
use crate::sim::economy::Money;
use crate::sim::roads::Tile;

impl Game {
    /// Where a point in the world appears on screen, if in front of the camera.
    pub(super) fn to_screen(&self, s: &Session, p: [f32; 3]) -> Option<(i32, i32)> {
        let vp = s.camera.view_proj(self.view_w / self.view_h.max(1.0));
        let ndc = crate::render::math::project_visible(&vp, p)?;
        if ndc[0].abs() > 1.2 || ndc[1].abs() > 1.2 {
            return None;
        }
        Some((
            ((ndc[0] + 1.0) / 2.0 * self.view_w) as i32,
            ((1.0 - ndc[1]) / 2.0 * self.view_h) as i32,
        ))
    }

    /// Town names over the towns.
    pub(super) fn draw_labels(&self, canvas: &mut Canvas, s: &Session, l: &Layout) {
        let far = s.camera.distance_m() > 1_920.0;
        for town in &s.sim.towns {
            let (x, z) = (town.center.0 as f32 + 0.5, town.center.1 as f32 + 0.5);
            let y = s.world.surface_at(x, z) + s.world.scale().tiles(30.0);
            let Some((sx, sy)) = self.to_screen(s, [x, y, z]) else {
                continue;
            };
            let selected = s.selected == Some(Selection::Town(town.id));
            let name = &town.name;
            let pop = format!("{}", town.population);
            let scale = l.text;
            let nw = font::text_width(name, scale) as i32;
            let pw = if far {
                0
            } else {
                font::text_width(&pop, scale * 0.85) as i32 + l.t(6)
            };
            let w = nw + pw + l.t(10);
            let h = l.t(13);
            let (bx, by) = (sx - w / 2, sy - h);
            canvas.fill_rect_alpha(bx, by, w, h, BACKGROUND, if selected { 240 } else { 190 });
            if selected {
                canvas.fill_rect(bx, by + h - l.ui as i32, w, l.ui as i32, ACCENT);
            }
            let ty = by + (h - font::cap_height(scale)) / 2;
            canvas.text_f(
                bx + l.t(5),
                ty,
                name,
                scale,
                if selected { ACCENT } else { TEXT },
            );
            if !far {
                canvas.text_f(
                    bx + l.t(5) + nw + l.t(6),
                    ty + l.ui as i32 / 2,
                    &pop,
                    scale * 0.85,
                    DIM,
                );
            }
        }
        self.draw_industry_labels(canvas, s, l);
        self.draw_stop_labels(canvas, s, l);
    }

    /// Industry names, with what they make, when close enough.
    pub(super) fn draw_industry_labels(&self, canvas: &mut Canvas, s: &Session, l: &Layout) {
        if s.camera.distance_m() > 840.0 {
            return;
        }
        for ind in &s.sim.industries {
            let c = ind.center();
            let y = s.world.surface_at(c[0], c[1]) + s.world.scale().tiles(19.2);
            let Some((sx, sy)) = self.to_screen(s, [c[0], y, c[1]]) else {
                continue;
            };
            let selected = s.selected == Some(Selection::Industry(ind.id));
            let scale = l.text * 0.85;
            let what = match ind.kind.produces() {
                Some(c) => c.name(),
                None => "FOOD, GOODS",
            };
            let nw = font::text_width(&ind.name, scale) as i32;
            let ww = font::text_width(what, scale) as i32;
            let w = nw + ww + l.t(16);
            let h = l.t(11);
            let (bx, by) = (sx - w / 2, sy - h);
            canvas.fill_rect_alpha(bx, by, w, h, BACKGROUND, if selected { 240 } else { 180 });
            let swatch = ind.kind.produces().map_or(0x8A8F96, |c| c.color());
            canvas.fill_rect(bx, by, l.t(3), h, swatch);
            let ty = by + (h - font::cap_height(scale)) / 2;
            let ink = if selected { ACCENT } else { TEXT };
            canvas.text_f(bx + l.t(6), ty, &ind.name, scale, ink);
            canvas.text_f(bx + l.t(10) + nw, ty, what, scale, DIM);
        }
    }

    /// Stop names and waiting passengers, shown when close enough to tell them apart.
    pub(super) fn draw_stop_labels(&self, canvas: &mut Canvas, s: &Session, l: &Layout) {
        if s.camera.distance_m() > 1_080.0 {
            return;
        }
        for st in &s.sim.stations {
            let (x, z) = (st.tile.0 as f32 + 0.5, st.tile.1 as f32 + 0.5);
            let y = s.world.surface_at(x, z) + s.world.scale().tiles(10.8);
            let Some((sx, sy)) = self.to_screen(s, [x, y, z]) else {
                continue;
            };
            let selected = s.selected == Some(Selection::Station(st.id));
            let scale = l.text * 0.85;
            let count = waiting_label(st);
            let nw = font::text_width(&st.name, scale) as i32;
            let cw = font::text_width(&count, scale) as i32;
            let w = nw + cw + l.t(16);
            let h = l.t(11);
            let (bx, by) = (sx - w / 2, sy - h);
            canvas.fill_rect_alpha(bx, by, w, h, BACKGROUND, if selected { 240 } else { 200 });
            let color = s.sim.company(st.owner).color;
            canvas.fill_rect(bx, by, l.t(3), h, color);
            let ty = by + (h - font::cap_height(scale)) / 2;
            canvas.text_f(
                bx + l.t(6),
                ty,
                &st.name,
                scale,
                if selected { ACCENT } else { TEXT },
            );
            canvas.text_f(bx + l.t(10) + nw, ty, &count, scale, ACCENT);
        }
    }

    /// Money labels floating up from where it was spent or earned.
    pub(super) fn draw_popups(&self, canvas: &mut Canvas, s: &Session, l: &Layout) {
        for p in &s.popups {
            let (x, z) = (p.tile.0 as f32 + 0.5, p.tile.1 as f32 + 0.5);
            let y = s.world.surface_at(x, z);
            let Some((sx, sy)) = self.to_screen(s, [x, y, z]) else {
                continue;
            };
            let rise = (p.age / POPUP_SECONDS * l.t(30) as f32) as i32;
            let tw = font::text_width(&p.text, l.text * 1.2) as i32;
            canvas.text_f(
                sx - tw / 2 + l.ui as i32,
                sy - rise + l.ui as i32,
                &p.text,
                l.text * 1.2,
                0x05070B,
            );
            canvas.text_f(sx - tw / 2, sy - rise, &p.text, l.text * 1.2, p.color);
        }
    }
}

/// A short-lived label that floats up from a tile (money spent or earned).
#[derive(Clone, Debug)]
pub(super) struct Popup {
    pub(super) tile: Tile,
    pub(super) text: String,
    pub(super) color: u32,
    /// Seconds since it appeared.
    pub(super) age: f32,
}

pub(super) const POPUP_SECONDS: f32 = 1.6;

impl Popup {
    pub(super) fn money(tile: Tile, amount: Money) -> Self {
        let (text, color) = if amount < 0 {
            (format!("-{}", fmt_money(-amount)), NEGATIVE)
        } else {
            (format!("+{}", fmt_money(amount)), POSITIVE)
        };
        Self {
            tile,
            text,
            color,
            age: 0.0,
        }
    }
}

/// Town, industry and stop labels over the world.
pub(super) const LABELS: PanelDef = PanelDef {
    draw: |g, c, s, l, _| g.draw_labels(c, s, l),
    // Labels float over the world, so they move with the camera.
    redraw_key: |_, s, h| {
        (
            s.camera.rot_steps.rem_euclid(4),
            s.camera.pitch.to_degrees().round() as i32,
            (s.camera.zoom * 100.0).round() as i32,
            (s.camera.x * 8.0) as i32,
            (s.camera.y * 8.0) as i32,
            (s.camera.angle * 200.0) as i32,
            (s.camera.focus_y * 8.0) as i32,
            s.sim.version,
            s.sim.day(),
            s.selected,
        )
            .hash(h)
    },
    covers: never,
};

/// Money floating up from where it was spent or earned.
pub(super) const POPUPS: PanelDef = PanelDef {
    draw: |g, c, s, l, _| g.draw_popups(c, s, l),
    redraw_key: |_, s, h| {
        for p in &s.popups {
            ((p.age * 30.0) as i32, p.tile).hash(h);
            // Popups float in the world, so they move with the camera.
            ((s.camera.x * 20.0) as i32, (s.camera.y * 20.0) as i32).hash(h);
        }
    },
    covers: never,
};

/// What waits at a stop, short: "12" passengers, or "30T" of cargo.
pub(super) fn waiting_label(st: &crate::sim::stations::Station) -> String {
    if st.is_rail() {
        format!("{} +{}T", st.waiting, st.waiting_total() - st.waiting)
    } else if st.kind.gathers_passengers() {
        st.waiting.to_string()
    } else {
        format!("{}T", st.waiting_total())
    }
}
