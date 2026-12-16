//! The inspector: details of the selected town, stop, vehicle or industry,
//! and buttons to act on it. Each kind of selection is one file with
//! `rows(s, id)` and, if it has buttons, `act(s, id, action)`; `Selection`
//! picks the file. A new kind of selection is a `Selection` variant, a file
//! and an arm in `Session::inspector` (and `do_action` if it has buttons).

use super::*;
use crate::sim::stations::StationKind;
use crate::sim::vehicles::VehicleKind;

mod industry;
mod station;
mod town;
mod vehicle;

/// `text` cut with ".." to fit `w` pixels.
fn cut(text: &str, w: i32, scale: f32) -> String {
    if font::text_width(text, scale) as i32 <= w {
        return text.to_string();
    }
    let mut t = text.to_string();
    while !t.is_empty() && font::text_width(&format!("{t}.."), scale) as i32 > w {
        t.pop();
    }
    format!("{}..", t.trim_end())
}

/// A button in the inspector.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Action {
    /// Keep the camera on this bus.
    Follow,
    /// Another bus on the same route.
    CloneBus,
    SellBus,
    /// Start a new route from this stop in the timetable.
    StartRoute,
    /// Open the bus's route in the timetable.
    Timetable,
    /// Pick another route for the vehicle.
    MoveRoute,
    RemoveStop,
}

impl Action {
    fn label(self, following: bool) -> &'static str {
        match self {
            Action::Follow if following => "UNFOLLOW",
            Action::Follow => "FOLLOW",
            Action::CloneBus => "ADD ONE [N]",
            Action::SellBus => "SELL [DEL]",
            Action::StartRoute => "NEW ROUTE",
            Action::Timetable => "ROUTE [T]",
            Action::MoveRoute => "CHANGE ROUTE",
            Action::RemoveStop => "REMOVE [DEL]",
        }
    }
}

pub(super) struct Inspector {
    pub(super) title: String,
    pub(super) rows: Vec<(String, String)>,
    pub(super) actions: Vec<Action>,
}

fn days_ago(today: u64, day: u64) -> String {
    match today.saturating_sub(day) {
        0 => "TODAY".into(),
        1 => "YESTERDAY".into(),
        n => format!("{n} DAYS AGO"),
    }
}

/// The kind of vehicle that calls at a kind of stop.
pub(super) fn calls_at(stop: StationKind) -> VehicleKind {
    VehicleKind::ALL
        .into_iter()
        .find(|k| k.spec().stop == stop)
        .unwrap_or_default()
}

impl Session {
    /// What the inspector shows for the selection, if it still exists.
    pub(super) fn inspector(&self) -> Option<Inspector> {
        match self.selected? {
            Selection::Town(id) => town::rows(self, id),
            Selection::Industry(id) => industry::rows(self, id),
            Selection::Station(id) => station::rows(self, id),
            Selection::Vehicle(id) => vehicle::rows(self, id),
        }
    }

    /// Carries out an inspector button; returns a message for the status line.
    pub(super) fn do_action(&mut self, a: Action) -> Option<String> {
        match self.selected? {
            Selection::Station(id) => station::act(self, id, a),
            Selection::Vehicle(id) => vehicle::act(self, id, a),
            Selection::Town(_) | Selection::Industry(_) => None,
        }
    }
}

/// Lines of inspector buttons for `n` of them: up to four fit on a line.
fn button_lines(n: usize) -> usize {
    n.div_ceil(4)
}

impl Layout {
    /// The inspector panel, on the right under the top bar (left of the debug
    /// drawer when that is open), tall enough for `rows` lines and its
    /// `actions` buttons.
    pub(super) fn inspector_rect(&self, debug_open: bool, rows: usize, actions: usize) -> Rect {
        let w = self.t(220);
        let right = self.w as i32 - self.margin - if debug_open { self.drawer_width() } else { 0 };
        let buttons = match button_lines(actions) {
            0 => 12,
            n => 28 + (n as i32 - 1) * 20,
        };
        let h = self.t(30 + rows as i32 * 13 + buttons);
        (right - w, self.top_h() + self.margin, w, h)
    }

    /// The `i`th of `n` buttons along the bottom of the inspector (in lines
    /// of up to four, shared out evenly).
    pub(super) fn action_rect(&self, panel: Rect, i: usize, n: usize) -> Rect {
        let pad = self.t(8);
        let gap = self.t(4);
        let h = self.t(16);
        let lines = button_lines(n).max(1);
        let per = n.div_ceil(lines);
        let (line, k) = (i / per, i % per);
        let on_line = per.min(n - line * per) as i32;
        let w = (panel.2 - pad * 2 - gap * (on_line - 1)) / on_line;
        let up = (lines - 1 - line) as i32 * (h + gap);
        (
            panel.0 + pad + k as i32 * (w + gap),
            panel.1 + panel.3 - pad - h - up,
            w,
            h,
        )
    }
}

impl Game {
    /// The inspector's rectangle, if it is showing.
    pub(super) fn inspector_panel(&self, s: &Session, l: &Layout) -> Option<Rect> {
        let i = s.inspector()?;
        Some(l.inspector_rect(s.panels.debug, i.rows.len(), i.actions.len()))
    }

    /// The inspector button under a point.
    pub(super) fn action_at(&self, s: &Session, l: &Layout, x: f32, y: f32) -> Option<Action> {
        let i = s.inspector()?;
        let panel = l.inspector_rect(s.panels.debug, i.rows.len(), i.actions.len());
        let n = i.actions.len();
        i.actions
            .iter()
            .enumerate()
            .find(|&(k, _)| inside(l.action_rect(panel, k, n), x, y))
            .map(|(_, &a)| a)
    }

    pub(super) fn draw_inspector(&self, canvas: &mut Canvas, s: &Session, l: &Layout, alpha: u8) {
        let Some(i) = s.inspector() else { return };
        let panel_r = l.inspector_rect(s.panels.debug, i.rows.len(), i.actions.len());
        let (x, y, w, h) = panel_r;
        panel(canvas, l, panel_r, alpha);
        let pad = l.t(8);
        canvas.text_f(x + pad, y + l.t(9), &i.title, l.text * 1.1, ACCENT);
        let hint = "ESC";
        let hw = font::text_width(hint, l.text * 0.8) as i32;
        canvas.text_f(x + w - pad - hw, y + l.t(10), hint, l.text * 0.8, DIM);
        let mut ry = y + l.t(28);
        for (label, value) in &i.rows {
            canvas.text_f(x + pad, ry, label, l.text, DIM);
            // A long value (a stop's name) gives way to the label.
            let room = w - pad * 2 - font::text_width(label, l.text) as i32 - l.t(8);
            let value = &cut(value, room, l.text);
            let vw = font::text_width(value, l.text) as i32;
            let color = if value.starts_with('-')
                || value.starts_with("NO ROAD")
                || value.starts_with("NO TRACK")
            {
                NEGATIVE
            } else if value.starts_with('>') {
                ACCENT
            } else {
                TEXT
            };
            canvas.text_f(x + w - pad - vw, ry, value, l.text, color);
            ry += l.t(13);
        }
        let hovered = self.action_at(s, l, self.mouse.0, self.mouse.1);
        let n = i.actions.len();
        for (k, &a) in i.actions.iter().enumerate() {
            let (bx, by, bw, bh) = l.action_rect(panel_r, k, n);
            let on = a == Action::Follow
                && s.selected.is_some_and(|sel| match sel {
                    Selection::Vehicle(id) => s.follow == Some(id),
                    _ => false,
                });
            let bg = if on {
                shade(ACCENT, 0.45)
            } else if hovered == Some(a) {
                shade(BACKGROUND, 2.8)
            } else {
                shade(BACKGROUND, 1.9)
            };
            canvas.fill_rect(bx, by, bw, bh, bg);
            let label = a.label(on);
            let tw = font::text_width(label, l.text * 0.9) as i32;
            let ty = by + (bh - font::cap_height(l.text * 0.9)) / 2;
            let ink = if a == Action::SellBus || a == Action::RemoveStop {
                NEGATIVE
            } else {
                TEXT
            };
            canvas.text_f(bx + (bw - tw) / 2, ty, label, l.text * 0.9, ink);
            let _ = h;
        }
    }
}

/// Details of the selection, and buttons to act on it.
pub(super) const INSPECTOR: PanelDef = PanelDef {
    draw: |g, c, s, l, x| {
        if !x.preview {
            g.draw_inspector(c, s, l, x.alpha);
        }
    },
    redraw_key: |_, s, h| {
        (s.selected, s.follow, s.panels.debug).hash(h);
        if s.selected.is_some() {
            (s.sim.version, s.sim.day()).hash(h);
        }
        if let Some(Selection::Vehicle(id)) = s.selected
            && let Some(v) = s.sim.vehicle(id)
        {
            (
                v.passengers(),
                v.next,
                format!("{:?}", v.state).len(),
                v.profit_this_year,
            )
                .hash(h);
            if let Some(t) = s.sim.train_view(v) {
                (t.speed_kmh as i32, t.status as u8).hash(h);
            }
        }
    },
    covers: |g, s, l, x, y| g.inspector_panel(s, l).is_some_and(|r| inside(r, x, y)),
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_stop_kind_is_served_by_its_vehicle() {
        // Trams share the bus stops, so the first vehicle of a stop kind
        // stands for it; every kind still maps to a vehicle for its stops.
        for k in VehicleKind::ALL {
            assert_eq!(calls_at(k.spec().stop).spec().stop, k.spec().stop);
        }
        assert_eq!(calls_at(StationKind::Bus), VehicleKind::Bus);
    }
}
