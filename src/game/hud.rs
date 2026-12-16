//! The heads-up display over the world: the top bar (money, opinion, date and
//! speed), the toolbar and its menus, the tool's cursor tip, and the round
//! corner buttons.

use super::*;
use crate::sim::clock::SPEEDS;

impl Game {
    /// The in-world UI: every entry in `PANELS`, bottom to top. With `preview`
    /// the settings page is drawing it, so the debug drawer and help show open
    /// and nothing that follows the mouse is drawn.
    pub(super) fn draw_play_ui(&self, canvas: &mut Canvas, s: &Session, l: &Layout, preview: bool) {
        let ctx = Ctx {
            alpha: (self.settings.panel_opacity() * 255.0) as u8,
            preview,
        };
        for p in PANELS {
            (p.draw)(self, canvas, s, l, &ctx);
        }
    }

    /// The round debug and help buttons in the bottom corners.
    fn draw_corner_buttons(&self, canvas: &mut Canvas, s: &Session, l: &Layout, ctx: &Ctx) {
        let u = l.ui as i32;
        let hovered = if ctx.preview {
            None
        } else {
            self.button_at(self.mouse.0, self.mouse.1)
        };
        for (b, open, icon) in [
            (UiButton::Debug, s.panels.debug || ctx.preview, Icon::Bug),
            (UiButton::Help, s.panels.help || ctx.preview, Icon::Help),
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
        if hovered == Some(UiButton::Money) || s.panels.finance {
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
}

/// The bar along the top.
pub(super) const TOP_BAR: PanelDef = PanelDef {
    draw: |g, c, s, l, x| g.draw_top_bar(c, s, l, x.alpha),
    redraw_key: |_, s, h| {
        let me = s.sim.company(PLAYER);
        (
            s.sim.day(),
            s.clock.speed,
            s.clock.paused(),
            me.money,
            me.opinion,
            s.panels.finance,
        )
            .hash(h)
    },
    covers: |_, _, l, _, y| y < l.top_h() as f32,
};

/// The toolbar, the menu open above it, and the tooltip over those.
pub(super) const TOOLBAR: PanelDef = PanelDef {
    draw: |g, c, s, l, x| g.draw_toolbar(c, s, l, x.alpha),
    redraw_key: |_, s, h| {
        (
            s.tools.tool,
            s.tools.last_in_menu,
            s.window.as_ref().map(Window::kind),
        )
            .hash(h)
    },
    covers: |_, s, l, x, y| {
        inside(l.toolbar_rect(), x, y)
            || s.tools
                .open_menu()
                .is_some_and(|g| inside(l.menu_rect(g), x, y))
    },
};

/// What a click with the current tool would do, by the mouse.
pub(super) const CURSOR_TIP: PanelDef = PanelDef {
    draw: |g, c, s, l, x| {
        if !x.preview
            && s.paused.is_none()
            && let Some(p) = s.preview()
            && !g.over_ui(g.mouse.0, g.mouse.1)
        {
            g.draw_cursor_tip(c, l, &p);
        }
    },
    redraw_key: |g, s, h| {
        (s.tools.anchor, s.tools.pressed, &s.tools.route).hash(h);
        if let Some(p) = s.preview() {
            (p.title, p.detail, p.ok).hash(h);
            ((g.mouse.0 / 4.0) as i32, (g.mouse.1 / 4.0) as i32).hash(h);
        }
    },
    covers: never,
};

/// The round buttons in the bottom corners.
pub(super) const CORNER_BUTTONS: PanelDef = PanelDef {
    draw: |g, c, s, l, x| g.draw_corner_buttons(c, s, l, x),
    redraw_key: |_, s, h| (s.panels.debug, s.panels.help).hash(h),
    // Their round shapes are hit-tested as buttons (`Game::button_at`).
    covers: never,
};
