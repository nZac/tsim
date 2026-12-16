//! Drawing: layout of the in-world UI, colours, menus and every `draw*` method.

use super::*;
use crate::sim::clock::SPEEDS;

/// Keyboard and mouse shortcuts listed by the help tooltip.
pub(super) const SHORTCUTS: [(&str, &str); 11] = [
    ("WASD/ARROWS", "MOVE"),
    ("Q / E", "ROTATE"),
    ("R / F", "TILT"),
    ("+ / -", "ZOOM"),
    ("SCROLL", "ZOOM"),
    ("DRAG", "PAN"),
    ("SPACE", "PAUSE TIME"),
    (", / .", "SLOWER / FASTER"),
    ("F5", "SAVE"),
    ("F11", "FULLSCREEN"),
    ("ESC", "MENU"),
];

pub(super) fn ui_scale(height: f32) -> usize {
    (height as usize / 400).max(1)
}

pub(super) const HELP_TITLE: &str = "KEYBOARD SHORTCUTS";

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
            text: ui as f32 * settings.frac(0),
            radius: (ui as f32 * 10.0 * settings.frac(1)).round().max(4.0) as i32,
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

    pub(super) fn drawer_width(&self) -> i32 {
        self.t(190)
    }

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

pub(super) const BACKGROUND: u32 = 0x0B0F1A;
pub(super) const TEXT: u32 = 0xE8ECF4;
pub(super) const DIM: u32 = 0x8892A6;
pub(super) const ACCENT: u32 = 0xE0B040;

impl Game {
    pub fn draw(&self, canvas: &mut Canvas) {
        let ui = (canvas.height / 400).max(1);
        let cx = canvas.width as i32 / 2;
        let line = (ui * 12) as i32;
        match &self.screen {
            Screen::Main { sel } => {
                canvas.clear(BACKGROUND);
                canvas.text_centered(
                    cx,
                    canvas.height as i32 / 5,
                    "TRANSPORTATION SIM",
                    ui * 4,
                    ACCENT,
                );
                menu(
                    canvas,
                    &MAIN_ITEMS,
                    *sel,
                    canvas.height as i32 / 2 - line * 2,
                    ui,
                );
                canvas.text_centered(
                    cx,
                    canvas.height as i32 - line * 2,
                    "UP/DOWN + ENTER",
                    ui,
                    DIM,
                );
            }
            Screen::NewWorld(o) => {
                canvas.clear(BACKGROUND);
                canvas.text_centered(cx, canvas.height as i32 / 6, "NEW WORLD", ui * 3, ACCENT);
                let (label, tiles) = SIZES[o.size_step];
                let bars =
                    "=".repeat(o.water_step + 1) + &"-".repeat(WATER_PCTS.len() - o.water_step - 1);
                let generated = o.terrain == Terrain::Generated;
                let rows = [
                    format!("TERRAIN  {}", if generated { "GENERATED" } else { "FLAT" }),
                    format!("SIZE  {label}  ({tiles} X {tiles})"),
                    if generated {
                        format!("WATER  {bars}  {}%", WATER_PCTS[o.water_step])
                    } else {
                        "WATER  NONE".to_string()
                    },
                    if generated {
                        format!("SEED  {:016X}", o.seed)
                    } else {
                        "SEED  -".to_string()
                    },
                    "GENERATE".to_string(),
                    "BACK".to_string(),
                ];
                let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
                menu(canvas, &refs, o.sel, canvas.height as i32 / 3, ui);
                let hint = match o.sel {
                    0..=2 => "LEFT/RIGHT CHANGE   UP/DOWN MOVE   ESC BACK",
                    3 if generated => "TYPE HEX DIGITS   BACKSPACE DELETE   ENTER RANDOM",
                    _ => "UP/DOWN MOVE   ENTER SELECT   ESC BACK",
                };
                canvas.text_centered(cx, canvas.height as i32 - line * 2, hint, ui, DIM);
            }
            Screen::Load { sel, saves } => {
                canvas.clear(BACKGROUND);
                canvas.text_centered(cx, canvas.height as i32 / 6, "LOAD WORLD", ui * 3, ACCENT);
                let y0 = canvas.height as i32 / 3;
                if saves.is_empty() {
                    canvas.text_centered(cx, y0, "NO SAVED WORLDS", ui * 2, DIM);
                } else {
                    let names: Vec<String> = saves
                        .iter()
                        .take(12)
                        .map(|s| format!("WORLD {}", s.id))
                        .collect();
                    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                    menu(canvas, &refs, *sel, y0, ui);
                }
                canvas.text_centered(
                    cx,
                    canvas.height as i32 - line * 2,
                    "ENTER LOAD   ESC BACK",
                    ui,
                    DIM,
                );
            }
            Screen::Play(s) => {
                canvas.clear(0); // transparent: the 3D scene shows through
                let l = Layout::new(canvas.width as f32, canvas.height as f32, &self.settings);
                self.draw_play_ui(canvas, s, &l, false);
                if let Some(sel) = s.paused {
                    let h = canvas.height as i32;
                    let (pw, ph) = (ui as i32 * 220, ui as i32 * 150);
                    let top = h / 2 - ph / 2;
                    canvas.fill_rect(cx - pw / 2, top, pw, ph, shade(BACKGROUND, 1.6));
                    canvas.text_centered(cx, top + line / 2, "PAUSED", ui * 2, ACCENT);
                    menu(canvas, &PAUSE_ITEMS, sel, top + ui as i32 * 34, ui);
                }
            }
            Screen::Settings { sel, back } => {
                let over_world = if let Screen::Play(s) = &**back {
                    // Draw the real UI with both panels open so changes show live.
                    canvas.clear(0);
                    let l = Layout::new(canvas.width as f32, canvas.height as f32, &self.settings);
                    self.draw_play_ui(canvas, s, &l, true);
                    true
                } else {
                    canvas.clear(BACKGROUND);
                    false
                };
                let rows: Vec<String> = FIELDS
                    .iter()
                    .enumerate()
                    .map(|(i, f)| format!("{}  {}%", f.label, self.settings.field(i)))
                    .chain(["RESET DEFAULTS".to_string(), "BACK".to_string()])
                    .collect();
                let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
                let y0 = canvas.height as i32 / 3;
                if over_world {
                    let (pw, ph) = (ui as i32 * 260, ui as i32 * 190);
                    let (px, py) = (cx - pw / 2, y0 - ui as i32 * 36);
                    canvas.fill_rect_alpha(px, py, pw, ph, BACKGROUND, 235);
                    canvas.fill_rect(px, py, pw, ui as i32 * 2, ACCENT);
                }
                canvas.text_centered(cx, y0 - ui as i32 * 30, "SETTINGS", ui * 3, ACCENT);
                menu(canvas, &refs, *sel, y0, ui);
                let hint = "LEFT/RIGHT CHANGE   UP/DOWN MOVE   ENTER SELECT   ESC BACK";
                canvas.text_centered(cx, canvas.height as i32 - line * 2, hint, ui, DIM);
            }
        }
        if self.session().is_none() {
            let fps = format!("{} FPS", self.fps);
            let fps_x =
                canvas.width as i32 - font::text_width(&fps, (ui * 2) as f32) as i32 - line / 2;
            canvas.text_shadowed(fps_x, line / 2, &fps, ui * 2, TEXT);
        }
        if let Some((msg, _)) = &self.status {
            canvas.text_centered(cx, canvas.height as i32 - line * 4, msg, ui * 2, ACCENT);
        }
    }
}

impl Game {
    /// The in-world UI: the two round buttons, the debug drawer and the help tooltip.
    /// With `preview` both panels are drawn open (the settings page uses this).
    pub(super) fn draw_play_ui(&self, canvas: &mut Canvas, s: &Session, l: &Layout, preview: bool) {
        let u = l.ui as i32;
        let panel_alpha = (self.settings.frac(3) * 255.0) as u8;
        let (debug_open, help_open) = (s.debug_open || preview, s.help_open || preview);
        self.draw_top_bar(canvas, s, l, panel_alpha);
        if debug_open {
            self.draw_drawer(canvas, s, l, panel_alpha);
        }
        if help_open {
            let (x, y, pw, ph) = l.help_rect();
            canvas.fill_rect_alpha(x, y, pw, ph, BACKGROUND, panel_alpha);
            canvas.fill_rect(x, y, pw, u * 2, ACCENT);
            canvas.text_f(x + l.t(8), y + l.t(9), HELP_TITLE, l.text, ACCENT);
            let mut ry = y + l.t(28);
            for (key, what) in SHORTCUTS.iter() {
                canvas.text_f(x + l.t(8), ry, key, l.text, ACCENT);
                canvas.text_f(x + l.t(8) + l.help_columns().0, ry, what, l.text, TEXT);
                ry += l.t(13);
            }
        }
        let hovered = if preview {
            None
        } else {
            self.button_at(self.mouse.0, self.mouse.1)
        };
        for (b, open, icon) in [
            (UiButton::Debug, debug_open, Icon::Bug),
            (UiButton::Help, help_open, Icon::Help),
        ] {
            let (cx, cy) = l.center(b);
            let r = l.radius;
            // Translucent so the world shows through; firmer under the mouse.
            let base = self.settings.frac(2);
            let (fill_a, ring_a) = if hovered == Some(b) {
                ((base + 0.4).min(1.0), (base + 0.55).min(1.0))
            } else {
                (base, (base + 0.15).min(1.0))
            };
            let byte = |f: f32| (f * 255.0) as u8;
            canvas.fill_circle(cx, cy, r, if open { ACCENT } else { DIM }, byte(ring_a));
            canvas.fill_circle(cx, cy, r - u, shade(BACKGROUND, 1.8), byte(fill_a));
            let ink = if open { ACCENT } else { TEXT };
            let size = (r as f32 * 1.4).round() as usize;
            canvas.icon(cx - size as i32 / 2, cy - size as i32 / 2, icon, size, ink);
        }
    }

    /// The bar along the top: money on the left, the date and speed buttons on the right.
    pub(super) fn draw_top_bar(&self, canvas: &mut Canvas, s: &Session, l: &Layout, alpha: u8) {
        let h = l.top_h();
        canvas.fill_rect_alpha(0, 0, canvas.width as i32, h, BACKGROUND, alpha);
        canvas.fill_rect(
            0,
            h - l.ui as i32,
            canvas.width as i32,
            l.ui as i32,
            shade(ACCENT, 0.5),
        );
        let ty = (h - font::cap_height(l.text)) / 2;
        let hovered = self.button_at(self.mouse.0, self.mouse.1);
        for i in 0..SPEEDS.len() {
            let b = UiButton::Speed(i);
            let (x, y, w, bh) = l.rect(b);
            let active = s.clock.speed == i;
            let bg = if active {
                shade(ACCENT, 0.45)
            } else if hovered == Some(b) {
                shade(BACKGROUND, 2.6)
            } else {
                shade(BACKGROUND, 1.7)
            };
            canvas.fill_rect(x, y, w, bh, bg);
            let ink = if active { ACCENT } else { TEXT };
            if i == 0 {
                let size = (bh as f32 * 0.7) as usize;
                canvas.icon(
                    x + (w - size as i32) / 2,
                    y + (bh - size as i32) / 2,
                    Icon::Pause,
                    size,
                    ink,
                );
            } else {
                let label = format!("{}X", SPEEDS[i]);
                let tw = font::text_width(&label, l.text) as i32;
                canvas.text_f(x + (w - tw) / 2, ty, &label, l.text, ink);
            }
        }
        let date = s.sim.date().label();
        let (first, ..) = l.rect(UiButton::Speed(0));
        let dw = font::text_width(&date, l.text) as i32;
        let color = if s.clock.paused() { DIM } else { TEXT };
        canvas.text_f(first - l.t(10) - dw, ty, &date, l.text, color);
        if s.clock.paused() {
            let p = "PAUSED";
            let pw = font::text_width(p, l.text) as i32;
            canvas.text_f(first - l.t(20) - dw - pw, ty, p, l.text, ACCENT);
        }
    }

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
