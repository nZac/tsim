//! The keyboard-shortcuts tooltip above the help button.

use super::*;

/// Keyboard and mouse shortcuts listed by the help tooltip.
pub(super) const SHORTCUTS: [(&str, &str); 20] = [
    ("WASD/ARROWS", "MOVE"),
    ("Q / E", "ROTATE"),
    ("R / F", "TILT"),
    ("+ / -", "ZOOM"),
    ("SCROLL", "ZOOM"),
    ("DRAG", "PAN"),
    ("1 - 3", "TOOLS (AGAIN: NEXT IN MENU)"),
    ("ENTER", "BUY BUS (ROUTE)"),
    ("N / DEL", "ADD BUS / SELL"),
    ("T", "TIMETABLE (ROUTES)"),
    ("V", "ASSETS"),
    ("I", "INDUSTRIES (SERVICE)"),
    ("L", "NEWS"),
    ("RIGHT-CLICK", "CANCEL / PAN"),
    ("SPACE", "PAUSE TIME"),
    ("C", "FINANCES"),
    (", / .", "SLOWER / FASTER"),
    ("F5", "SAVE"),
    ("F11", "FULLSCREEN"),
    ("ESC", "BACK / MENU"),
];

pub(super) const HELP_TITLE: &str = "KEYBOARD SHORTCUTS";

impl Layout {
    /// Width of the shortcut-key column and of the whole help tooltip, in pixels.
    pub(super) fn help_columns(&self) -> (i32, i32) {
        let mut keys = 0;
        let mut what = 0;
        for (k, w) in SHORTCUTS {
            keys = keys.max(font::text_width(k, self.text) as i32);
            what = what.max(font::text_width(w, self.text) as i32);
        }
        let title = font::text_width(HELP_TITLE, self.text) as i32;
        (
            keys + self.t(12),
            (keys + self.t(12) + what).max(title) + self.t(16),
        )
    }

    /// The help tooltip's rectangle (x, y, w, h), sitting just above the help button.
    pub(super) fn help_rect(&self) -> (i32, i32, i32, i32) {
        let (_, by) = self.center(UiButton::Help);
        let (_, pw) = self.help_columns();
        let ph = self.t(28 + SHORTCUTS.len() as i32 * 13 + 6);
        (self.margin, by - self.radius - self.t(8) - ph, pw, ph)
    }
}

impl Game {
    fn draw_help(&self, canvas: &mut Canvas, l: &Layout, alpha: u8) {
        let (x, y, pw, ph) = l.help_rect();
        canvas.fill_rect_alpha(x, y, pw, ph, BACKGROUND, alpha);
        canvas.fill_rect(x, y, pw, l.ui as i32 * 2, ACCENT);
        canvas.text_f(x + l.t(8), y + l.t(9), HELP_TITLE, l.text, ACCENT);
        let mut ry = y + l.t(28);
        for (key, what) in SHORTCUTS.iter() {
            canvas.text_f(x + l.t(8), ry, key, l.text, ACCENT);
            canvas.text_f(x + l.t(8) + l.help_columns().0, ry, what, l.text, TEXT);
            ry += l.t(13);
        }
    }
}

pub(super) const HELP: PanelDef = PanelDef {
    draw: |g, c, s, l, x| {
        if s.panels.help || x.preview {
            g.draw_help(c, l, x.alpha);
        }
    },
    redraw_key: |_, s, h| s.panels.help.hash(h),
    covers: |_, s, l, x, y| s.panels.help && inside(l.help_rect(), x, y),
};
