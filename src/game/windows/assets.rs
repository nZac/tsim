//! The Assets window (V): every route, vehicle and stop the company owns.
//! Clicking a vehicle's route picks a new route for it (also opened from the
//! vehicle inspector's MOVE button).

use super::*;
use crate::sim::routes::RouteSpec;
use crate::sim::vehicles::Carries;

pub(super) const WINDOW: WindowDef = WindowDef {
    kind: WindowKind::Assets,
    name: "ASSETS",
    key: Key::V,
    key_label: "V",
    hint: "EVERY ROUTE, VEHICLE AND STOP YOU OWN",
    icon: Icon::List,
    open: |_| Window::Assets {
        scroll: 0,
        moving: None,
    },
    sheet: |s, l, w| match w {
        Window::Assets {
            moving: Some(id), ..
        } if s.sim.vehicle(*id).is_some_and(|v| v.owner == PLAYER) => s.route_picker(l, *id),
        Window::Assets { scroll, .. } => s.assets_sheet(l, *scroll),
        _ => unreachable!("the assets sheet is built for the assets window"),
    },
    click,
};

/// The Assets window open on the route picker for a vehicle.
pub(in crate::game) fn pick_route(id: VehicleId) -> Window {
    Window::Assets {
        scroll: 0,
        moving: Some(id),
    }
}

/// Its own clicks: picking a vehicle's route (rows only select and jump,
/// which every window shares).
fn click(s: &mut Session, c: Click) -> Option<String> {
    let Some(Window::Assets { moving, scroll }) = &mut s.window else {
        return None;
    };
    match c {
        Click::PickRoute(id) => {
            *moving = Some(id);
            *scroll = 0;
            None
        }
        Click::CancelMove => {
            *moving = None;
            None
        }
        Click::MoveTo(route) => {
            let vehicle = (*moving)?;
            let cmd = SimCommand::SetRoute {
                vehicle,
                route: RouteSpec::Id(route),
            };
            if let Err(r) = s.act_player(cmd, None) {
                return Some(r.to_string());
            }
            if let Some(Window::Assets { moving, .. }) = &mut s.window {
                *moving = None;
            }
            let v = s.sim.vehicle(vehicle)?;
            let r = s.sim.route(route)?;
            Some(format!("{} MOVED TO {}", v.name, r.name()))
        }
        _ => None,
    }
}

/// The company's routes a vehicle of this kind can run on.
fn routes_for<'a>(
    sim: &'a crate::sim::Sim,
    v: &crate::sim::vehicles::Vehicle,
) -> impl Iterator<Item = &'a crate::sim::routes::Route> {
    let stop = v.kind().spec().stop;
    let owner = v.owner;
    let tram = v.train.as_ref().is_some_and(|t| t.is_tram());
    sim.routes.iter().filter(move |r| {
        r.owner == owner
            && sim.stops_kind(&r.stops) == Some(stop)
            // A tram runs only where tram track joins every stop.
            && (!tram || sim.tram_route(&r.stops).is_ok())
    })
}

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
            "{} ROUTES   {} VEHICLES   {} STOPS   {} ROAD TILES   {} TRACK TILES   VEHICLE PROFIT THIS YEAR {}",
            routes.len(),
            vehicles.len(),
            stops.len(),
            sim.roads.count_owned(PLAYER),
            sim.rail.count_owned(PLAYER),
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
        // (click, cells, header?, a button over the second column)
        type Line = (Option<Click>, Vec<Cell>, bool, Option<(String, Click)>);
        let mut rows: Vec<Line> = Vec::new();
        let header = |cells: Vec<Cell>| (None, cells, true, None);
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
                None,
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
                None,
            ));
        }
        rows.push((None, vec![], false, None));
        rows.push(header(vec![
            cell(0, "VEHICLE", ACCENT),
            cell(col(0.14), "ROUTE (CLICK TO MOVE)", DIM),
            cell(col(0.36), "STATUS", DIM),
            cell_r(col(0.80), "LOAD", DIM),
            cell_r(iw, "PROFIT THIS YEAR", DIM),
        ]));
        for v in &vehicles {
            let route = sim.route(v.line).map(|r| r.name()).unwrap_or_default();
            let status = fit(&vehicle_status(sim, v), col(0.34), l.text);
            rows.push((
                Some(Click::Vehicle(v.id)),
                vec![
                    cell(0, v.name.clone(), TEXT),
                    cell(col(0.36), status, TEXT),
                    cell_r(
                        col(0.80),
                        match v.carries() {
                            Carries::Cargo(c) => {
                                format!("{}/{}T {}", v.passengers(), v.capacity, c.name())
                            }
                            Carries::Passengers => format!("{}/{}", v.passengers(), v.capacity),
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
                Some((route, Click::PickRoute(v.id))),
            ));
        }
        rows.push((None, vec![], false, None));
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
                    cell_r(col(0.58), waiting_label(st), ACCENT),
                    cell_r(col(0.72), format!("{}%", st.rating), TEXT),
                    cell_r(col(0.86), on_routes.to_string(), TEXT),
                    cell_r(iw, sim.vehicles_calling_at(st.id).to_string(), TEXT),
                ],
                false,
                None,
            ));
        }

        let area = (x + pad, y + l.t(40), iw, h - l.t(40) - pad);
        let row_h = l.t(13);
        let fits = (area.3 / row_h).max(1) as usize;
        sheet.max_scroll = rows.len().saturating_sub(fits);
        sheet.scroll_area = Some(area);
        let scroll = scroll.min(sheet.max_scroll);
        for (i, (click, cells, head, button)) in
            rows.into_iter().skip(scroll).take(fits).enumerate()
        {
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
            if let Some((label, c)) = button {
                let b = (r.0 + col(0.14), r.1 + l.t(1), col(0.2), r.3 - l.t(2));
                sheet.button(b, format!("{label} >"), c, Tone::Normal);
            }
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

    /// Picking a new route for a vehicle: the company's routes it can run on.
    fn route_picker(&self, l: &Layout, id: VehicleId) -> Sheet {
        let mut sheet = Sheet::new(l.window_rect());
        self.title(&mut sheet, l, WindowKind::Assets);
        let (x, y, w, h) = sheet.rect;
        let pad = l.t(8);
        let sim = &self.sim;
        let v = sim.vehicle(id).expect("checked by the caller");
        let spec = v.kind().spec();
        let iw = w - pad * 2;
        let col = |f: f32| (iw as f32 * f) as i32;
        sheet.text(
            x + pad,
            y + l.t(26),
            fit(
                &format!(
                    "MOVE {} TO ANOTHER ROUTE. IT HEADS FOR THE NEW ROUTE'S FIRST STOP",
                    v.name
                ),
                iw,
                l.text,
            ),
            l.text,
            ACCENT,
        );
        let row_h = l.t(13);
        let mut ry = y + l.t(40);
        sheet.items.push(Item::Row {
            r: (x + pad, ry, iw, row_h),
            click: None,
            cells: vec![
                cell(0, "ROUTE", DIM),
                cell(col(0.14), "STOPS", DIM),
                cell_r(col(0.66), spec.plural, DIM),
            ],
            selected: false,
        });
        sheet.items.push(Item::Fill {
            r: (x + pad, ry + row_h - l.ui as i32, iw, l.ui as i32),
            color: shade(DIM, 0.5),
        });
        ry += row_h;
        let cancel = (
            x + w - pad - l.t(100),
            y + h - pad - l.t(16),
            l.t(100),
            l.t(16),
        );
        let routes: Vec<_> = routes_for(sim, v).collect();
        if routes.len() < 2 {
            sheet.text(
                x + pad,
                ry + l.t(2),
                format!(
                    "NO OTHER ROUTE FOR {}: MAKE ONE IN THE TIMETABLE [T]",
                    spec.plural
                ),
                l.text,
                DIM,
            );
        }
        let area_h = cancel.1 - l.t(4) - ry;
        let fits = (area_h / row_h).max(0) as usize;
        for r in routes.iter().take(fits) {
            let here = r.id == v.line;
            let cmd = SimCommand::SetRoute {
                vehicle: id,
                route: RouteSpec::Id(r.id),
            };
            let (note, color) = if here {
                ("ON IT NOW".to_string(), ACCENT)
            } else {
                match sim.quote(&self.world, PLAYER, &cmd) {
                    Ok(_) => ("MOVE HERE".to_string(), POSITIVE),
                    Err(e) => (e.to_string(), NEGATIVE),
                }
            };
            sheet.items.push(Item::Row {
                r: (x + pad, ry, iw, row_h),
                click: (!here).then_some(Click::MoveTo(r.id)),
                cells: vec![
                    cell(0, r.name(), TEXT),
                    cell(
                        col(0.14),
                        fit(&sim.route_summary(&r.stops), col(0.44), l.text),
                        TEXT,
                    ),
                    cell_r(col(0.66), sim.vehicles_on(r.id).count().to_string(), TEXT),
                    cell_r(iw, fit(&note, col(0.3), l.text), color),
                ],
                selected: here,
            });
            ry += row_h;
        }
        if routes.len() > fits {
            let more = format!("+{} MORE", routes.len() - fits);
            sheet.text(x + pad, cancel.1 + l.t(4), more, l.text, DIM);
        }
        sheet.button(cancel, "BACK", Click::CancelMove, Tone::Normal);
        sheet
    }
}
