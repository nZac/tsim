//! The Industries window (I): every industry, what it makes and takes, and
//! how the company serves it. Clicking a row selects the industry and moves
//! the camera to it.

use super::*;
use crate::sim::report::{IndustryRow, ServiceStatus};

pub(super) const WINDOW: WindowDef = WindowDef {
    kind: WindowKind::Industries,
    name: "INDUSTRIES",
    key: Key::I,
    key_label: "I",
    hint: "EVERY INDUSTRY AND HOW YOU SERVE IT",
    icon: Icon::Package,
    open: |_| Window::Industries { scroll: 0 },
    sheet: |s, l, w| match w {
        Window::Industries { scroll } => s.industries_sheet(l, *scroll),
        _ => unreachable!("the industries sheet is built for the industries window"),
    },
    click: |_, _| None,
};

/// The colour a status is shown in.
pub(in crate::game) fn status_color(s: ServiceStatus) -> u32 {
    match s {
        ServiceStatus::NotServed => NEGATIVE,
        ServiceStatus::Partly => ACCENT,
        ServiceStatus::NoOutput => DIM,
        ServiceStatus::Served => POSITIVE,
    }
}

/// "FOOD", or "ORE, STEEL", or "-".
pub(in crate::game) fn cargo_list(cargoes: &[Cargo]) -> String {
    if cargoes.is_empty() {
        return "-".to_string();
    }
    let names: Vec<_> = cargoes.iter().map(|c| c.name()).collect();
    names.join(", ")
}

/// What a row makes and takes, in a few words: "MAKES FOOD", "TAKES ORE".
fn trade(r: &IndustryRow) -> String {
    let mut parts = Vec::new();
    if let Some(c) = r.produces {
        parts.push(format!("MAKES {}", c.name()));
    }
    if !r.accepts.is_empty() {
        parts.push(format!("TAKES {}", cargo_list(&r.accepts)));
    }
    parts.join("; ")
}

/// How it is served, on one line: stops, routes, vehicles and tonnes moved.
fn service_line(sim: &crate::sim::Sim, r: &IndustryRow) -> String {
    if r.stops.is_empty() {
        return "NO STOP OF YOURS REACHES IT: BUILD A TRUCK STOP WITHIN 3 TILES".to_string();
    }
    let stops: Vec<_> = r
        .stops
        .iter()
        .map(|&id| sim.station(id).map_or("?", |s| s.name.as_str()))
        .collect();
    let mut s = format!("STOPS {}", stops.join(", "));
    if r.produces.is_some() {
        s += &format!(
            "   {} ROUTES {} VEHICLES OUT   CARRIED {}/{} T ({}%) LAST MONTH {}/{}",
            r.routes_out.len(),
            r.vehicles_out.len(),
            r.transported_month,
            r.produced_month,
            r.transported_percent(),
            r.transported_last_month,
            r.produced_last_month,
        );
    }
    if !r.accepts.is_empty() {
        s += &format!(
            "   {} ROUTES {} VEHICLES IN   RECEIVED {} T, {} LAST MONTH",
            r.routes_in.len(),
            r.vehicles_in.len(),
            r.received_month,
            r.received_last_month,
        );
    }
    s
}

impl Session {
    fn industries_sheet(&self, l: &Layout, scroll: usize) -> Sheet {
        let mut sheet = Sheet::new(l.window_rect());
        self.title(&mut sheet, l, WindowKind::Industries);
        let (x, y, w, h) = sheet.rect;
        let pad = l.t(8);
        let sim = &self.sim;
        let report = sim.industry_report(PLAYER);
        let count = |s: ServiceStatus| report.iter().filter(|r| r.status == s).count();
        let summary = format!(
            "{} INDUSTRIES   {} NOT SERVED   {} PARTLY   {} SERVED   {} NO OUTPUT   CLICK ONE TO GO TO IT",
            report.len(),
            count(ServiceStatus::NotServed),
            count(ServiceStatus::Partly),
            count(ServiceStatus::Served),
            count(ServiceStatus::NoOutput),
        );
        let iw = w - pad * 2;
        sheet.text(x + pad, y + l.t(26), fit(&summary, iw, l.text), l.text, DIM);

        let col = |f: f32| (iw as f32 * f) as i32;
        let row_h = l.t(13);
        let area = (x + pad, y + l.t(40), iw, h - l.t(40) - pad);
        // Two lines a row: the figures, then how it is served.
        let fits_rows = (area.3 / row_h).max(1) as usize - 1;
        let fits = fits_rows / 2;
        sheet.max_scroll = report.len().saturating_sub(fits);
        sheet.scroll_area = Some(area);
        let scroll = scroll.min(sheet.max_scroll);

        let head = (area.0, area.1, area.2, row_h);
        sheet.items.push(Item::Row {
            r: head,
            click: None,
            cells: vec![
                cell(0, "INDUSTRY", ACCENT),
                cell(col(0.21), "TOWN", DIM),
                cell(col(0.37), "TRADE", DIM),
                cell_r(col(0.70), "MADE/IN", DIM),
                cell_r(col(0.78), "LAST MO", DIM),
                cell_r(col(0.86), "STOCK", DIM),
                cell_r(iw, "STATUS", DIM),
            ],
            selected: false,
        });
        sheet.items.push(Item::Fill {
            r: (head.0, head.1 + row_h - l.ui as i32, head.2, l.ui as i32),
            color: shade(DIM, 0.5),
        });
        let selected = match self.selected {
            Some(Selection::Industry(id)) => Some(id),
            _ => None,
        };
        for (i, r) in report.iter().skip(scroll).take(fits).enumerate() {
            let top = area.1 + row_h + i as i32 * row_h * 2;
            let click = Some(Click::Industry(r.id));
            let town = r
                .town
                .and_then(|t| sim.towns.get(t as usize))
                .map_or("-".to_string(), |t| t.name.clone());
            let (month, last) = if r.is_sink() {
                (r.received_month, r.received_last_month)
            } else {
                (r.produced_month, r.produced_last_month)
            };
            let sel = selected == Some(r.id);
            sheet.items.push(Item::Row {
                r: (area.0, top, area.2, row_h),
                click,
                cells: vec![
                    cell(0, fit(&r.name, col(0.2), l.text), TEXT),
                    cell(col(0.21), fit(&town, col(0.15), l.text), TEXT),
                    cell(col(0.37), fit(&trade(r), col(0.2), l.text), TEXT),
                    cell_r(col(0.70), format!("{month} T"), TEXT),
                    cell_r(col(0.78), format!("{last} T"), TEXT),
                    cell_r(col(0.86), format!("{} T", r.stock), TEXT),
                    cell_r(iw, r.status.label(), status_color(r.status)),
                ],
                selected: sel,
            });
            sheet.items.push(Item::Row {
                r: (area.0, top + row_h, area.2, row_h),
                click,
                cells: vec![cell(
                    col(0.02),
                    fit(&service_line(sim, r), iw - col(0.02), l.text),
                    DIM,
                )],
                selected: sel,
            });
        }
        if sheet.max_scroll > 0 {
            let hint = if scroll < sheet.max_scroll {
                "SCROLL FOR MORE"
            } else {
                "END"
            };
            let hw = font::text_width(hint, l.text * 0.8) as i32;
            sheet.text(
                x + w - pad - hw,
                y + h - l.t(2) - font::cap_height(l.text * 0.8),
                hint,
                l.text * 0.8,
                DIM,
            );
        }
        sheet
    }
}
