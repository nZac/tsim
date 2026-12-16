//! The news: a ticker for the latest item, a panel with the recent ones (L),
//! and the bankruptcy notice.

use super::input::inside;
use super::*;
use crate::sim::calendar::Date;
use crate::sim::news::{News, NewsKind};

/// Seconds the ticker shows a new item.
pub(super) const TICKER_SECS: f32 = 8.0;
/// Items the panel lists.
const PANEL_ROWS: usize = 12;

fn kind_color(k: NewsKind) -> u32 {
    match k {
        NewsKind::Town => POSITIVE,
        NewsKind::Company => 0x9EC5FF,
        NewsKind::Warning => NEGATIVE,
        NewsKind::Report => ACCENT,
    }
}

impl Layout {
    /// Bottom-left, above the help button: one line for the ticker, or the panel.
    pub(super) fn news_rect(&self, open: bool) -> Rect {
        let (_, hy) = self.center(UiButton::Help);
        let bottom = hy - self.radius - self.margin;
        let w = self.t(440);
        let h = if open {
            self.t(28 + PANEL_ROWS as i32 * 13 + 6)
        } else {
            self.t(18)
        };
        (self.margin, bottom - h, w, h)
    }

    /// The `i`th row of the open news panel.
    fn news_row(&self, i: usize) -> Rect {
        let (x, y, w, _) = self.news_rect(true);
        (x, y + self.t(26) + i as i32 * self.t(13), w, self.t(13))
    }
}

impl Session {
    /// The item the ticker is showing.
    pub(super) fn ticker(&self) -> Option<&News> {
        let (id, _) = self.ticker?;
        self.sim.news.iter().find(|n| n.id == id)
    }

    /// Starts showing any news posted since last frame (the newest one).
    pub(super) fn update_news(&mut self, dt: f32) {
        if let Some((_, t)) = &mut self.ticker {
            *t -= dt;
            if *t <= 0.0 {
                self.ticker = None;
            }
        }
        if let Some(n) = self.sim.news.last()
            && n.id > self.news_seen
        {
            self.news_seen = n.id;
            self.ticker = Some((n.id, TICKER_SECS));
        }
    }

    /// The newest items, newest first, as the panel lists them.
    fn recent_news(&self) -> impl Iterator<Item = &News> {
        self.sim.news.iter().rev().take(PANEL_ROWS)
    }

    /// Points the camera at where a news item happened.
    pub(super) fn jump_to(&mut self, tile: crate::sim::roads::Tile) {
        self.follow = None;
        self.camera.x = tile.0 as f32 + 0.5;
        self.camera.y = tile.1 as f32 + 0.5;
        self.camera.focus_y = self.world.surface_at(self.camera.x, self.camera.y);
    }
}

impl Game {
    /// The news line under a point: the ticker, or a panel row. Its place, if any.
    pub(super) fn news_at(
        &self,
        s: &Session,
        l: &Layout,
        x: f32,
        y: f32,
    ) -> Option<Option<crate::sim::roads::Tile>> {
        if s.panels.news {
            if !inside(l.news_rect(true), x, y) {
                return None;
            }
            return Some(
                s.recent_news()
                    .enumerate()
                    .find(|&(i, _)| inside(l.news_row(i), x, y))
                    .and_then(|(_, n)| n.tile),
            );
        }
        let n = s.ticker()?;
        inside(l.news_rect(false), x, y).then_some(n.tile)
    }

    pub(super) fn draw_news(&self, canvas: &mut Canvas, s: &Session, l: &Layout, alpha: u8) {
        let pad = l.t(8);
        let row = |canvas: &mut Canvas, n: &News, x: i32, y: i32, w: i32, with_date: bool| {
            canvas.fill_rect(x, y + l.t(2), l.t(3), l.t(7), kind_color(n.kind));
            let mut tx = x + l.t(8);
            if with_date {
                let d = Date::from_day(n.day);
                let date = format!("{} {}", d.day, d.month_name());
                canvas.text_f(tx, y, &date, l.text * 0.9, DIM);
                tx += l.t(44);
            }
            let hover =
                n.tile.is_some() && inside((x, y - l.t(2), w, l.t(13)), self.mouse.0, self.mouse.1);
            let ink = if hover { ACCENT } else { TEXT };
            canvas.text_f(tx, y, &n.text, l.text * 0.9, ink);
        };
        if s.panels.news {
            let r = l.news_rect(true);
            panel(canvas, l, r, alpha);
            let (x, y, w, _) = r;
            canvas.text_f(x + pad, y + l.t(9), "NEWS", l.text * 1.1, ACCENT);
            let hint = "L CLOSE   CLICK TO GO THERE";
            let hw = font::text_width(hint, l.text * 0.8) as i32;
            canvas.text_f(x + w - pad - hw, y + l.t(10), hint, l.text * 0.8, DIM);
            if s.sim.news.is_empty() {
                canvas.text_f(x + pad, y + l.t(28), "NOTHING YET", l.text, DIM);
            }
            for (i, n) in s.recent_news().enumerate() {
                let (rx, ry, rw, _) = l.news_row(i);
                row(canvas, n, rx + pad, ry + l.t(2), rw - pad * 2, true);
            }
        } else if let Some(n) = s.ticker() {
            let (x, y, _, h) = l.news_rect(false);
            let w = font::text_width(&n.text, l.text * 0.9) as i32 + pad * 2 + l.t(8);
            canvas.fill_rect_alpha(x, y, w, h, BACKGROUND, alpha);
            row(
                canvas,
                n,
                x + pad,
                y + (h - font::cap_height(l.text * 0.9)) / 2,
                w,
                false,
            );
        }
    }

    /// A banner across the middle when the player's company has gone under.
    pub(super) fn draw_bankrupt(&self, canvas: &mut Canvas, s: &Session, l: &Layout) {
        let me = s.sim.company(PLAYER);
        if !me.bankrupt {
            return;
        }
        let (w, h) = (canvas.width as i32, l.t(64));
        let y = canvas.height as i32 / 3;
        canvas.fill_rect_alpha(0, y, w, h, BACKGROUND, 235);
        canvas.fill_rect(0, y, w, l.t(2), NEGATIVE);
        let title = format!("{} HAS GONE BANKRUPT", me.name);
        let tw = font::text_width(&title, l.text * 2.0) as i32;
        canvas.text_f(w / 2 - tw / 2, y + l.t(14), &title, l.text * 2.0, NEGATIVE);
        let hint = "THE CREDITORS HAVE TAKEN YOUR BUSES AND STOPS.  ESC FOR THE MENU";
        let hw = font::text_width(hint, l.text) as i32;
        canvas.text_f(w / 2 - hw / 2, y + l.t(44), hint, l.text, TEXT);
    }
}

/// The news ticker, or the panel when open.
pub(super) const NEWS: PanelDef = PanelDef {
    draw: |g, c, s, l, x| {
        if !x.preview {
            g.draw_news(c, s, l, x.alpha);
        }
    },
    redraw_key: |g, s, h| {
        (
            s.panels.news,
            s.ticker.map(|t| t.0),
            s.sim.news.last().map(|n| n.id),
        )
            .hash(h);
        // Rows light up under the mouse.
        if s.panels.news || s.ticker.is_some() {
            ((g.mouse.0 / 4.0) as i32, (g.mouse.1 / 4.0) as i32).hash(h);
        }
    },
    covers: |g, s, l, x, y| g.news_at(s, l, x, y).is_some(),
};

/// The banner when the player's company has gone bankrupt.
pub(super) const BANKRUPT: PanelDef = PanelDef {
    draw: |g, c, s, l, x| {
        if !x.preview {
            g.draw_bankrupt(c, s, l);
        }
    },
    redraw_key: |_, s, h| s.sim.company(PLAYER).bankrupt.hash(h),
    covers: never,
};
