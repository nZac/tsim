//! The Assets window (V): every route, vehicle and stop the company owns.

use super::*;
use crate::sim::stations::StationKind;

pub(super) const WINDOW: WindowDef = WindowDef {
    kind: WindowKind::Assets,
    name: "ASSETS",
    key: Key::V,
    key_label: "V",
    hint: "EVERY ROUTE, VEHICLE AND STOP YOU OWN",
    icon: Icon::List,
    open: |_| Window::Assets { scroll: 0 },
    sheet: |s, l, w| match w {
        Window::Assets { scroll } => s.assets_sheet(l, *scroll),
        _ => unreachable!("the assets sheet is built for the assets window"),
    },
    // Its rows only select and jump, which every window shares.
    click: |_, _| None,
};

impl Session {
    fn assets_sheet(&self, l: &Layout, scroll: usize) -> Sheet {
        let mut sheet = Sheet::new(l.window_rect());
        self.title(&mut sheet, l, WindowKind::Assets);
        let (x, y, w, h) = sheet.rect;
        let pad = l.t(8);
        let sim = &self.sim;
        let routes: Vec<_> = sim.routes.iter().filter(|r| r.owner == PLAYER).collect();
        let vehicles: Vec<_> = sim.vehicles.iter().filter(|v| v.owner == PLAYER).collect();
        let stops: Vec<_> = sim.stations.iter().filter(|s| s.owner == PLAYER).collect();
        let profit: i64 = vehicles.iter().map(|v| v.profit_this_year).sum();
        let summary = format!(
            "{} ROUTES   {} VEHICLES   {} STOPS   {} ROAD TILES   VEHICLE PROFIT THIS YEAR {}",
            routes.len(),
            vehicles.len(),
            stops.len(),
            sim.roads.count_owned(PLAYER),
            fmt_money(profit)
        );
        sheet.text(
            x + pad,
            y + l.t(26),
            fit(&summary, w - pad * 2, l.text),
            l.text,
            DIM,
        );

        // Every row of the three tables, then the ones that fit are placed.
        let iw = w - pad * 2;
        let col = |f: f32| (iw as f32 * f) as i32;
        let mut rows: Vec<(Option<Click>, Vec<Cell>, bool)> = Vec::new();
        let header = |cells: Vec<Cell>| (None, cells, true);
        rows.push(header(vec![
            cell(0, "ROUTE", ACCENT),
            cell(col(0.14), "STOPS", DIM),
            cell_r(col(0.80), "VEHICLES", DIM),
            cell_r(iw, "PROFIT THIS YEAR", DIM),
        ]));
        if routes.is_empty() {
            rows.push((
                None,
                vec![cell(0, "NONE YET: OPEN THE TIMETABLE [T] TO MAKE ONE", DIM)],
                false,
            ));
        }
        for r in &routes {
            let on: Vec<_> = sim.vehicles_on(r.id).collect();
            let p: i64 = on.iter().map(|v| v.profit_this_year).sum();
            let stops = fit(&sim.route_summary(&r.stops), col(0.62), l.text);
            rows.push((
                Some(Click::OpenRoute(r.id)),
                vec![
                    cell(0, r.name(), TEXT),
                    cell(col(0.14), stops, TEXT),
                    cell_r(col(0.80), on.len().to_string(), TEXT),
                    cell_r(iw, fmt_money(p), money_color(p)),
                ],
                false,
            ));
        }
        rows.push((None, vec![], false));
        rows.push(header(vec![
            cell(0, "VEHICLE", ACCENT),
            cell(col(0.14), "ROUTE", DIM),
            cell(col(0.28), "STATUS", DIM),
            cell_r(col(0.80), "LOAD", DIM),
            cell_r(iw, "PROFIT THIS YEAR", DIM),
        ]));
        for v in &vehicles {
            let route = sim.route(v.line).map(|r| r.name()).unwrap_or_default();
            let status = fit(&vehicle_status(sim, v), col(0.42), l.text);
            rows.push((
                Some(Click::Vehicle(v.id)),
                vec![
                    cell(0, v.name.clone(), TEXT),
                    cell(col(0.14), route, TEXT),
                    cell(col(0.28), status, TEXT),
                    cell_r(
                        col(0.80),
                        match v.freight {
                            Some(c) => format!("{}/{}T {}", v.passengers(), v.capacity, c.name()),
                            None => format!("{}/{}", v.passengers(), v.capacity),
                        },
                        TEXT,
                    ),
                    cell_r(
                        iw,
                        fmt_money(v.profit_this_year),
                        money_color(v.profit_this_year),
                    ),
                ],
                false,
            ));
        }
        rows.push((None, vec![], false));
        rows.push(header(vec![
            cell(0, "STOP", ACCENT),
            cell_r(col(0.58), "WAITING", DIM),
            cell_r(col(0.72), "RATING", DIM),
            cell_r(col(0.86), "ROUTES", DIM),
            cell_r(iw, "VEHICLES", DIM),
        ]));
        for st in &stops {
            let on_routes = routes.iter().filter(|r| r.stops.contains(&st.id)).count();
            rows.push((
                Some(Click::Stop(st.id)),
                vec![
                    cell(0, fit(&st.name, col(0.45), l.text), TEXT),
                    cell_r(
                        col(0.58),
                        match st.kind {
                            StationKind::Bus => st.waiting.to_string(),
                            StationKind::Truck => format!("{}T", st.waiting_total()),
                        },
                        ACCENT,
                    ),
                    cell_r(col(0.72), format!("{}%", st.rating), TEXT),
                    cell_r(col(0.86), on_routes.to_string(), TEXT),
                    cell_r(iw, sim.vehicles_calling_at(st.id).to_string(), TEXT),
                ],
                false,
            ));
        }

        let area = (x + pad, y + l.t(40), iw, h - l.t(40) - pad);
        let row_h = l.t(13);
        let fits = (area.3 / row_h).max(1) as usize;
        sheet.max_scroll = rows.len().saturating_sub(fits);
        sheet.scroll_area = Some(area);
        let scroll = scroll.min(sheet.max_scroll);
        for (i, (click, cells, head)) in rows.into_iter().skip(scroll).take(fits).enumerate() {
            let r = (area.0, area.1 + i as i32 * row_h, area.2, row_h);
            if head {
                sheet.items.push(Item::Fill {
                    r: (r.0, r.1 + r.3 - l.ui as i32, r.2, l.ui as i32),
                    color: shade(DIM, 0.5),
                });
            }
            sheet.items.push(Item::Row {
                r,
                click,
                cells,
                selected: false,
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
