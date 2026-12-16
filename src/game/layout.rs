//! Where things go on screen: the `Layout` of the in-world UI, the colours,
//! and the plain panel and menu backgrounds every screen draws with.

use super::*;
use crate::sim::clock::SPEEDS;

pub(super) fn ui_scale(height: f32) -> usize {
    (height as usize / 400).max(1)
}

/// A screen rectangle: x, y, width, height in pixels.
pub(super) type Rect = (i32, i32, i32, i32);

/// Sizes and positions of the in-world UI, derived from the window and the settings.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub(super) w: f32,
    pub(super) h: f32,
    pub(super) ui: usize,
    /// Text scale in the panels: `ui` times the text-size setting.
    pub(super) text: f32,
    /// Corner button radius.
    pub(super) radius: i32,
    pub(super) margin: i32,
}

impl Layout {
    pub(super) fn new(w: f32, h: f32, settings: &Settings) -> Self {
        let ui = ui_scale(h);
        Self {
            w,
            h,
            ui,
            text: ui as f32 * settings.text_scale(),
            radius: (ui as f32 * 10.0 * settings.button_scale())
                .round()
                .max(4.0) as i32,
            margin: ui as i32 * 5,
        }
    }

    /// `n` panel units in pixels (a unit is 1px at the smallest UI scale and text size).
    pub(super) fn t(&self, n: i32) -> i32 {
        (n as f32 * self.text).round() as i32
    }

    pub(super) fn center(&self, b: UiButton) -> (i32, i32) {
        let (r, m) = (self.radius, self.margin);
        let y = self.h as i32 - m - r;
        match b {
            UiButton::Debug => (self.w as i32 - m - r, y),
            _ => (m + r, y), // Help; the only other round button
        }
    }

    /// Height of the bar along the top of the screen.
    pub(super) fn top_h(&self) -> i32 {
        self.t(22)
    }

    /// Rectangles of the rectangular buttons (not the round corner ones).
    pub(super) fn rect(&self, b: UiButton) -> Rect {
        match b {
            UiButton::Speed(i) => {
                let w = self.t(24);
                let n = SPEEDS.len() as i32;
                let x = self.w as i32 - self.t(6) - (n - i as i32) * w;
                (x, self.t(3), w - self.t(2), self.top_h() - self.t(6))
            }
            UiButton::Money => (0, 0, self.t(200), self.top_h()),
            UiButton::Group(g) => {
                let (x, y, _, h) = self.toolbar_rect();
                let i = g.index() as i32;
                let size = self.tool_size();
                let gap = self.t(4);
                (x + gap + i * (size + gap), y + gap, size, h - gap * 2)
            }
            UiButton::Window(k) => {
                let (x, y, _, h) = self.toolbar_rect();
                let i = Group::all().count() as i32
                    + WindowKind::ALL.iter().position(|&o| o == k).unwrap() as i32;
                let size = self.tool_size();
                let gap = self.t(4);
                let sep = self.t(8);
                (x + gap + sep + i * (size + gap), y + gap, size, h - gap * 2)
            }
            UiButton::Tool(t) => {
                let g = t.group();
                let (x, y, _, h) = self.menu_rect(g);
                let i = t.index() as i32;
                let size = self.tool_size();
                let gap = self.t(4);
                (x + gap + i * (size + gap), y + gap, size, h - gap * 2)
            }
            // Inspector and window buttons depend on what they show; see
            // `Game::action_at` and `Session::sheet`.
            UiButton::Action(_) | UiButton::Click(_) => (0, 0, 0, 0),
            UiButton::Debug | UiButton::Help => {
                let (cx, cy) = self.center(b);
                (
                    cx - self.radius,
                    cy - self.radius,
                    self.radius * 2,
                    self.radius * 2,
                )
            }
        }
    }

    fn tool_size(&self) -> i32 {
        self.t(26)
    }

    /// The menu of a toolbar button, just above it.
    pub(super) fn menu_rect(&self, g: Group) -> Rect {
        let n = g.tools().len() as i32;
        let (size, gap) = (self.tool_size(), self.t(4));
        let w = n * size + (n + 1) * gap;
        let h = size + gap * 2;
        let (bx, by, bw, _) = self.rect(UiButton::Group(g));
        let x = (bx + bw / 2 - w / 2).max(self.margin);
        (x, by - gap - self.t(6) - h, w, h)
    }

    /// The toolbar along the bottom middle.
    pub(super) fn toolbar_rect(&self) -> Rect {
        let n = (Group::all().count() + WindowKind::ALL.len()) as i32;
        let (size, gap) = (self.tool_size(), self.t(4));
        let w = n * size + (n + 1) * gap + self.t(8);
        let h = size + gap * 2;
        (
            (self.w as i32 - w) / 2,
            self.h as i32 - self.margin - h,
            w,
            h,
        )
    }

    /// The inspector panel, on the right under the top bar (left of the debug
    /// drawer when that is open), tall enough for `rows` lines and a row of buttons.
    pub(super) fn inspector_rect(&self, debug_open: bool, rows: usize, actions: bool) -> Rect {
        let w = self.t(220);
        let right = self.w as i32 - self.margin - if debug_open { self.drawer_width() } else { 0 };
        let h = self.t(30 + rows as i32 * 13 + if actions { 28 } else { 12 });
        (right - w, self.top_h() + self.margin, w, h)
    }

    /// The `i`th of `n` buttons along the bottom of the inspector.
    pub(super) fn action_rect(&self, panel: Rect, i: usize, n: usize) -> Rect {
        let pad = self.t(8);
        let gap = self.t(4);
        let h = self.t(16);
        let w = (panel.2 - pad * 2 - gap * (n as i32 - 1)) / n as i32;
        (
            panel.0 + pad + i as i32 * (w + gap),
            panel.1 + panel.3 - pad - h,
            w,
            h,
        )
    }
}

pub(super) const BACKGROUND: u32 = 0x0B0F1A;
pub(super) const TEXT: u32 = 0xE8ECF4;
pub(super) const DIM: u32 = 0x8892A6;
pub(super) const ACCENT: u32 = 0xE0B040;
pub(super) const NEGATIVE: u32 = 0xF07060;
pub(super) const POSITIVE: u32 = 0x70D090;

/// A panel background with an accent strip along its top.
pub(super) fn panel(canvas: &mut Canvas, l: &Layout, r: Rect, alpha: u8) {
    canvas.fill_rect_alpha(r.0, r.1, r.2, r.3, BACKGROUND, alpha);
    canvas.fill_rect(r.0, r.1, r.2, l.ui as i32 * 2, ACCENT);
}

pub(super) fn menu(canvas: &mut Canvas, items: &[&str], sel: usize, y0: i32, ui: usize) {
    let cx = canvas.width as i32 / 2;
    let step = (ui * 20) as i32;
    for (i, item) in items.iter().enumerate() {
        let (label, color) = if i == sel {
            (format!("> {item} <"), ACCENT)
        } else {
            (item.to_string(), TEXT)
        };
        canvas.text_centered(cx, y0 + i as i32 * step, &label, ui * 2, color);
    }
}
