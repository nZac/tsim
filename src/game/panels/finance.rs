//! The finances panel (C): the books by category, cash, the price level,
//! monthly profit and the standings. Money is nominal: the dollars of the day.

use super::*;

/// Height of the panel above the standings, in UI units.
const BODY_H: i32 = 248;

impl Layout {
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
            self.t(BODY_H + standings),
        )
    }
}

impl Game {
    /// The company's books: this year and last by category, cash, and a chart of
    /// monthly profit.
    pub(super) fn draw_finances(&self, canvas: &mut Canvas, s: &Session, l: &Layout, alpha: u8) {
        let me = s.sim.company(PLAYER);
        let (x, y, w, _) = l.finance_rect(s.sim.companies.len());
        let h = l.t(BODY_H);
        panel(canvas, l, l.finance_rect(s.sim.companies.len()), alpha);
        let pad = l.t(8);
        let title = format!("FINANCES  {}", s.sim.difficulty.label());
        canvas.text_f(x + pad, y + l.t(9), &title, l.text, ACCENT);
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
        ry += l.t(14);
        // Prices are nominal: show how far they have risen since 1950 and by
        // how much over the last year.
        let year_bp = crate::sim::economy::inflation_bp(year - 1);
        canvas.text_f(x + pad, ry, "PRICES VS 1950", l.text, DIM);
        let rate = if year > 1950 {
            format!("{:+.1}%/YR", year_bp as f64 / 100.0)
        } else {
            String::new()
        };
        right(canvas, c1, ry, &rate, DIM);
        let level = format!("x{:.2}", s.sim.prices.level());
        right(canvas, c2, ry, &level, TEXT);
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
}

pub(super) const FINANCE: PanelDef = PanelDef {
    draw: |g, c, s, l, x| {
        if s.panels.finance {
            g.draw_finances(c, s, l, x.alpha);
        }
    },
    redraw_key: |_, s, h| {
        if s.panels.finance {
            let me = s.sim.company(PLAYER);
            (
                s.sim.day(),
                me.money,
                s.sim.companies.len(),
                s.sim.prices.inflation_bp,
            )
                .hash(h);
        }
    },
    covers: |_, s, l, x, y| s.panels.finance && inside(l.finance_rect(s.sim.companies.len()), x, y),
};
