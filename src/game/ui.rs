//! Drawing: layout of the in-world UI, colours, menus and every `draw*` method.

use super::*;
use crate::sim::clock::SPEEDS;

/// Keyboard and mouse shortcuts listed by the help tooltip.
pub(super) const SHORTCUTS: [(&str, &str); 19] = [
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
    ("L", "NEWS"),
    ("RIGHT-CLICK", "CANCEL / PAN"),
    ("SPACE", "PAUSE TIME"),
    ("C", "FINANCES"),
    (", / .", "SLOWER / FASTER"),
    ("F5", "SAVE"),
    ("F11", "FULLSCREEN"),
    ("ESC", "BACK / MENU"),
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

    /// The finances panel, on the left under the top bar.
    /// The finance panel, with a row per company in the standings.
    pub(super) fn finance_rect(&self, companies: usize) -> Rect {
        let standings = if companies > 1 {
            22 + companies as i32 * 13
        } else {
            0
        };
        (
            self.margin,
            self.top_h() + self.margin,
            self.t(250),
            self.t(232 + standings),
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
pub(super) const NEGATIVE: u32 = 0xF07060;
pub(super) const POSITIVE: u32 = 0x70D090;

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
                    match o.rivals {
                        0 => "RIVALS  NONE".to_string(),
                        n => format!("RIVALS  {n}"),
                    },
                    "GENERATE".to_string(),
                    "BACK".to_string(),
                ];
                let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
                menu(canvas, &refs, o.sel, canvas.height as i32 / 3, ui);
                let hint = match o.sel {
                    0..=2 | 4 => "LEFT/RIGHT CHANGE   UP/DOWN MOVE   ESC BACK",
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
        let panel_alpha = (self.settings.panel_opacity() * 255.0) as u8;
        let (debug_open, help_open) = (s.debug_open || preview, s.help_open || preview);
        self.draw_labels(canvas, s, l);
        self.draw_popups(canvas, s, l);
        if !preview {
            self.draw_inspector(canvas, s, l, panel_alpha);
        }
        self.draw_top_bar(canvas, s, l, panel_alpha);
        self.draw_toolbar(canvas, s, l, panel_alpha);
        if !preview
            && s.paused.is_none()
            && let Some(p) = s.preview()
            && !self.over_ui(self.mouse.0, self.mouse.1)
        {
            self.draw_cursor_tip(canvas, l, &p);
        }
        if s.finance_open {
            self.draw_finances(canvas, s, l, panel_alpha);
        }
        if !preview {
            self.draw_news(canvas, s, l, panel_alpha);
            self.draw_window(canvas, s, l, panel_alpha);
            self.draw_bankrupt(canvas, s, l);
        }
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
            let base = self.settings.button_opacity();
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
        let me = s.sim.company(PLAYER);
        let (mx, _, mw, _) = l.rect(UiButton::Money);
        if hovered == Some(UiButton::Money) || s.finance_open {
            canvas.fill_rect(mx, 0, mw, h - l.ui as i32, shade(BACKGROUND, 2.2));
        }
        canvas.fill_rect(mx + l.t(6), l.t(6), l.t(4), h - l.t(12), me.color);
        canvas.text_f(mx + l.t(14), ty, &me.name, l.text, DIM);
        let cash = fmt_money(me.money);
        let cash_x = mx + mw - l.t(8) - font::text_width(&cash, l.text) as i32;
        let cash_color = if me.money < 0 { NEGATIVE } else { TEXT };
        canvas.text_f(cash_x, ty, &cash, l.text, cash_color);
        // Public opinion, red when it is costing riders.
        let low = me.opinion < crate::sim::economy::OPINION_LOW;
        let ox = mx + mw + l.t(10);
        canvas.text_f(ox, ty, "OPINION", l.text, DIM);
        let ow = font::text_width("OPINION ", l.text) as i32;
        let label = format!("{}%", me.opinion);
        canvas.text_f(
            ox + ow,
            ty,
            &label,
            l.text,
            if low { NEGATIVE } else { POSITIVE },
        );
        if low {
            let lw = font::text_width(&label, l.text) as i32;
            canvas.text_f(ox + ow + lw + l.t(6), ty, "FEWER RIDERS", l.text, NEGATIVE);
        }
        for (i, &speed) in SPEEDS.iter().enumerate() {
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
                let label = format!("{speed}X");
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

    /// The toolbar, the open menu above it, and the name, key and hint of the
    /// hovered (or else active) tool above that.
    pub(super) fn draw_toolbar(&self, canvas: &mut Canvas, s: &Session, l: &Layout, alpha: u8) {
        let (bx, by, bw, bh) = l.toolbar_rect();
        canvas.fill_rect_alpha(bx, by, bw, bh, BACKGROUND, alpha);
        let hovered = self.button_at(self.mouse.0, self.mouse.1);
        let button = |canvas: &mut Canvas, b: UiButton, icon: Icon, active: bool, key: &str| {
            let (x, y, w, h) = l.rect(b);
            let bg = if active {
                shade(ACCENT, 0.45)
            } else if hovered == Some(b) {
                shade(BACKGROUND, 2.6)
            } else {
                shade(BACKGROUND, 1.7)
            };
            canvas.fill_rect(x, y, w, h, bg);
            let ink = if active { ACCENT } else { TEXT };
            let size = (w as f32 * 0.62) as usize;
            canvas.icon(
                x + (w - size as i32) / 2,
                y + (h - size as i32) / 2,
                icon,
                size,
                ink,
            );
            canvas.text_f(x + l.t(2), y + l.t(2), key, l.text * 0.7, DIM);
        };
        for g in Group::all() {
            let b = UiButton::Group(g);
            let active = s.tools.tool.group() == g;
            button(canvas, b, g.icon(), active, &g.key().to_string());
            if g.has_menu() {
                // A notch on top: this button opens a menu.
                let (x, y, w, _) = l.rect(b);
                let ink = if active { ACCENT } else { DIM };
                canvas.fill_rect(x + w / 2 - l.t(4), y, l.t(8), l.ui as i32, ink);
            }
        }
        let open = s.window.as_ref().map(Window::kind);
        for k in WindowKind::ALL {
            button(
                canvas,
                UiButton::Window(k),
                k.icon(),
                open == Some(k),
                k.key(),
            );
        }
        let (gx, ..) = l.rect(UiButton::Window(WindowKind::ALL[0]));
        canvas.fill_rect(
            gx - l.t(6),
            by + l.t(6),
            l.ui as i32,
            bh - l.t(12),
            shade(DIM, 0.6),
        );
        let mut tip_bottom = by;
        if let Some(g) = s.tools.open_menu() {
            let r = l.menu_rect(g);
            panel(canvas, l, r, alpha);
            for t in g.tools() {
                button(canvas, UiButton::Tool(t), t.icon(), s.tools.tool == t, "");
            }
            tip_bottom = r.1;
        }
        // Name and hint of the hovered button, or else of the active tool.
        let shown = match hovered {
            Some(UiButton::Tool(t)) => Some((t.name(), t.key_label(), t.hint())),
            Some(UiButton::Group(g)) if s.tools.tool.group() != g => {
                Some((g.name(), g.key().to_string(), g.hint()))
            }
            Some(UiButton::Window(k)) => Some((k.name(), k.key().to_string(), k.hint())),
            _ if s.tools.tool != Tool::Inspect => {
                let t = s.tools.tool;
                Some((t.name(), t.key_label(), t.hint()))
            }
            _ => None,
        };
        if let Some((name, key, hint)) = shown {
            let title = format!("{name}  [{key}]");
            let tw = font::text_width(&title, l.text) as i32;
            let hw = font::text_width(hint, l.text) as i32;
            let w = tw.max(hw) + l.t(16);
            let h = l.t(34);
            let x = bx + bw / 2 - w / 2;
            let y = tip_bottom - l.t(6) - h;
            panel(canvas, l, (x, y, w, h), alpha);
            canvas.text_f(x + l.t(8), y + l.t(8), &title, l.text, ACCENT);
            canvas.text_f(x + l.t(8), y + l.t(21), hint, l.text, TEXT);
        }
    }

    /// The tool's preview text, next to the mouse.
    pub(super) fn draw_cursor_tip(&self, canvas: &mut Canvas, l: &Layout, p: &Preview) {
        let tw = font::text_width(&p.title, l.text) as i32;
        let dw = font::text_width(&p.detail, l.text) as i32;
        let w = tw.max(dw) + l.t(12);
        let h = l.t(30);
        let mut x = self.mouse.0 as i32 + l.t(14);
        let mut y = self.mouse.1 as i32 + l.t(14);
        if x + w > canvas.width as i32 {
            x = self.mouse.0 as i32 - l.t(8) - w;
        }
        if y + h > canvas.height as i32 {
            y = self.mouse.1 as i32 - l.t(8) - h;
        }
        canvas.fill_rect_alpha(x, y, w, h, BACKGROUND, 230);
        canvas.fill_rect(
            x,
            y,
            l.ui as i32 * 2,
            h,
            if p.ok { POSITIVE } else { NEGATIVE },
        );
        canvas.text_f(x + l.t(6), y + l.t(5), &p.title, l.text, TEXT);
        let color = if p.ok { POSITIVE } else { NEGATIVE };
        canvas.text_f(x + l.t(6), y + l.t(17), &p.detail, l.text, color);
    }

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
        let far = s.camera.distance() > 160.0;
        for town in &s.sim.towns {
            let (x, z) = (town.center.0 as f32 + 0.5, town.center.1 as f32 + 0.5);
            let y = s.world.surface_at(x, z) + 2.5;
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
        if s.camera.distance() > 70.0 {
            return;
        }
        for ind in &s.sim.industries {
            let c = ind.center();
            let y = s.world.surface_at(c[0], c[1]) + 1.6;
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
        if s.camera.distance() > 90.0 {
            return;
        }
        for st in &s.sim.stations {
            let (x, z) = (st.tile.0 as f32 + 0.5, st.tile.1 as f32 + 0.5);
            let y = s.world.surface_at(x, z) + 0.9;
            let Some((sx, sy)) = self.to_screen(s, [x, y, z]) else {
                continue;
            };
            let selected = s.selected == Some(Selection::Station(st.id));
            let scale = l.text * 0.85;
            let count = match st.kind {
                crate::sim::stations::StationKind::Bus => st.waiting.to_string(),
                crate::sim::stations::StationKind::Truck => format!("{}T", st.waiting_total()),
            };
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

    /// The company's books: this year and last by category, cash, and a chart of
    /// monthly profit.
    pub(super) fn draw_finances(&self, canvas: &mut Canvas, s: &Session, l: &Layout, alpha: u8) {
        let me = s.sim.company(PLAYER);
        let (x, y, w, _) = l.finance_rect(s.sim.companies.len());
        let h = l.t(232);
        panel(canvas, l, l.finance_rect(s.sim.companies.len()), alpha);
        let pad = l.t(8);
        canvas.text_f(x + pad, y + l.t(9), "FINANCES", l.text, ACCENT);
        let hint = "C TO CLOSE";
        let hw = font::text_width(hint, l.text) as i32;
        canvas.text_f(x + w - pad - hw, y + l.t(9), hint, l.text, DIM);
        let year = s.sim.date().year;
        let (c1, c2) = (x + w - pad - l.t(78), x + w - pad);
        let right = |canvas: &mut Canvas, rx: i32, ry: i32, t: &str, color: u32| {
            let tw = font::text_width(t, l.text) as i32;
            canvas.text_f(rx - tw, ry, t, l.text, color);
        };
        let mut ry = y + l.t(28);
        right(canvas, c1, ry, &year.to_string(), DIM);
        right(canvas, c2, ry, &(year - 1).to_string(), DIM);
        ry += l.t(14);
        let money_color = |v: i64| match v {
            0 => DIM,
            v if v < 0 => NEGATIVE,
            _ => POSITIVE,
        };
        for cat in crate::sim::company::Category::ALL {
            let (now, last) = (
                me.ledger.this_year[cat as usize],
                me.ledger.last_year[cat as usize],
            );
            canvas.text_f(x + pad, ry, cat.label(), l.text, TEXT);
            right(canvas, c1, ry, &fmt_money(now), money_color(now));
            right(canvas, c2, ry, &fmt_money(last), money_color(last));
            ry += l.t(13);
        }
        canvas.fill_rect(
            x + pad,
            ry - l.t(3),
            w - pad * 2,
            l.ui as i32,
            shade(DIM, 0.6),
        );
        ry += l.t(2);
        let (now, last) = (me.ledger.year_total(false), me.ledger.year_total(true));
        canvas.text_f(x + pad, ry, "PROFIT", l.text, ACCENT);
        right(canvas, c1, ry, &fmt_money(now), money_color(now));
        right(canvas, c2, ry, &fmt_money(last), money_color(last));
        ry += l.t(18);
        canvas.text_f(x + pad, ry, "CASH", l.text, ACCENT);
        right(
            canvas,
            c2,
            ry,
            &fmt_money(me.money),
            if me.money < 0 { NEGATIVE } else { TEXT },
        );
        ry += l.t(20);

        // Monthly profit, oldest on the left; this month (so far) last.
        canvas.text_f(x + pad, ry, "PROFIT BY MONTH", l.text, DIM);
        ry += l.t(12);
        let months: Vec<i64> = me
            .ledger
            .months
            .iter()
            .copied()
            .chain([me.ledger.this_month])
            .collect();
        let chart_h = y + h - pad - ry;
        let mid = ry + chart_h / 2;
        canvas.fill_rect(x + pad, mid, w - pad * 2, 1, shade(DIM, 0.6));
        let peak = months.iter().map(|v| v.abs()).max().unwrap_or(0).max(1);
        let n = crate::sim::company::HISTORY_MONTHS as i32 + 1;
        let bw = (w - pad * 2) / n;
        for (i, &v) in months.iter().enumerate() {
            let bh = ((v.abs() as f64 / peak as f64) * (chart_h / 2) as f64) as i32;
            let bx = x + pad + (n - months.len() as i32 + i as i32) * bw;
            let (by, color) = if v >= 0 {
                (mid - bh, POSITIVE)
            } else {
                (mid, NEGATIVE)
            };
            canvas.fill_rect(bx, by, (bw - 1).max(1), bh.max(1), color);
        }
        if peak > 1 {
            let peak_label = fmt_money_short(peak);
            let pw = font::text_width(&peak_label, l.text * 0.8) as i32;
            canvas.text_f(
                x + w - pad - pw,
                ry - l.t(12),
                &peak_label,
                l.text * 0.8,
                DIM,
            );
        }

        // Standings: every company's cash and fleet, richest first.
        if s.sim.companies.len() < 2 {
            return;
        }
        let mut ry = y + h + l.t(4);
        canvas.text_f(x + pad, ry, "COMPANIES", l.text, DIM);
        right(canvas, c1, ry, "CASH", DIM);
        right(canvas, c2, ry, "BUSES", DIM);
        ry += l.t(14);
        let mut order: Vec<_> = s.sim.companies.iter().collect();
        order.sort_by_key(|c| std::cmp::Reverse(if c.bankrupt { i64::MIN } else { c.money }));
        for c in order {
            canvas.fill_rect(x + pad, ry + l.t(1), l.t(3), l.t(7), c.color);
            let name = if c.agent {
                format!("{} (AGENT)", c.name)
            } else {
                c.name.clone()
            };
            let ink = if c.id == PLAYER { ACCENT } else { TEXT };
            canvas.text_f(x + pad + l.t(7), ry, &name, l.text, ink);
            if c.bankrupt {
                right(canvas, c2, ry, "BANKRUPT", NEGATIVE);
            } else {
                let buses = s.sim.vehicles.iter().filter(|v| v.owner == c.id).count();
                let cash_color = if c.money < 0 { NEGATIVE } else { TEXT };
                right(canvas, c1, ry, &fmt_money_short(c.money), cash_color);
                right(canvas, c2, ry, &buses.to_string(), TEXT);
            }
            ry += l.t(13);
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

/// A short-lived label that floats up from a tile (money spent or earned).
#[derive(Clone, Debug)]
pub(super) struct Popup {
    pub(super) tile: crate::sim::roads::Tile,
    pub(super) text: String,
    pub(super) color: u32,
    /// Seconds since it appeared.
    pub(super) age: f32,
}

pub(super) const POPUP_SECONDS: f32 = 1.6;

impl Popup {
    pub(super) fn money(tile: crate::sim::roads::Tile, amount: crate::sim::economy::Money) -> Self {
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
