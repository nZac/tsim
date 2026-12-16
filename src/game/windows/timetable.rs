//! The Timetable window (T): make and edit routes, and buy vehicles for them.

use super::*;
use crate::sim::economy::Price;
use crate::sim::routes::RouteSpec;
use crate::sim::vehicles::VehicleKind;

pub(super) const WINDOW: WindowDef = WindowDef {
    kind: WindowKind::Timetable,
    name: "TIMETABLE",
    key: Key::T,
    key_label: "T",
    hint: "MAKE AND EDIT ROUTES, AND BUY VEHICLES FOR THEM",
    icon: Icon::Clock,
    open,
    sheet: |s, l, w| match w {
        Window::Timetable(t) => s.timetable_sheet(l, t),
        _ => unreachable!("the timetable sheet is built for the timetable window"),
    },
    click,
};

/// Opens on the selected vehicle's route, or the first route, or a new one.
fn open(s: &Session) -> Window {
    let route = match s.selected {
        Some(Selection::Vehicle(id)) => s.sim.vehicle(id).map(|v| v.line),
        _ => None,
    }
    .or_else(|| {
        s.sim
            .routes
            .iter()
            .find(|r| r.owner == PLAYER)
            .map(|r| r.id)
    });
    match route {
        Some(id) => Window::Timetable(Timetable::open(&s.sim, id)),
        None => Window::Timetable(Timetable::new_route(None)),
    }
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub(in crate::game) struct Timetable {
    /// The route being edited; `None` while making a new one.
    pub(super) route: Option<RouteId>,
    /// Its stops as edited, not yet saved.
    pub(super) draft: Vec<StationId>,
    /// How far down the list of stops to add.
    pub(super) scroll: usize,
}

impl Timetable {
    pub(in crate::game) fn new_route(first: Option<StationId>) -> Self {
        Self {
            route: None,
            draft: first.into_iter().collect(),
            scroll: 0,
        }
    }

    pub(in crate::game) fn open(sim: &crate::sim::Sim, route: RouteId) -> Self {
        Self {
            route: Some(route),
            draft: sim
                .route(route)
                .map(|r| r.stops.clone())
                .unwrap_or_default(),
            scroll: 0,
        }
    }

    /// The draft differs from the saved route.
    fn dirty(&self, sim: &crate::sim::Sim) -> bool {
        match self.route.and_then(|id| sim.route(id)) {
            Some(r) => r.stops != self.draft,
            None => !self.draft.is_empty(),
        }
    }

    /// The command that saves the draft.
    fn save_command(&self) -> SimCommand {
        match self.route {
            Some(route) => SimCommand::EditRoute {
                route,
                stops: self.draft.clone(),
            },
            None => SimCommand::CreateRoute {
                stops: self.draft.clone(),
            },
        }
    }
}

impl Session {
    fn timetable_sheet(&self, l: &Layout, t: &Timetable) -> Sheet {
        let mut sheet = Sheet::new(l.window_rect());
        self.title(&mut sheet, l, WindowKind::Timetable);
        let (x, y, w, h) = sheet.rect;
        let pad = l.t(8);
        let sim = &self.sim;
        let row_h = l.t(13);
        let top = y + l.t(28);
        let bottom = y + h - pad;

        // Left: the company's routes, and a button for a new one.
        let lw = (w as f32 * 0.3) as i32;
        let lx = x + pad;
        sheet.text(lx, top, "YOUR ROUTES", l.text, DIM);
        let mut ry = top + l.t(14);
        let new_r = (lx, bottom - l.t(16), lw, l.t(16));
        for r in sim.routes.iter().filter(|r| r.owner == PLAYER) {
            if ry + row_h > new_r.1 - l.t(4) {
                break;
            }
            let n = sim.vehicles_on(r.id).count();
            sheet.items.push(Item::Row {
                r: (lx, ry, lw, row_h),
                click: Some(Click::OpenRoute(r.id)),
                cells: vec![
                    cell(l.t(3), r.name(), TEXT),
                    cell_r(lw - l.t(3), vehicle_count(sim, &r.stops, n), DIM),
                ],
                selected: t.route == Some(r.id),
            });
            ry += row_h;
        }
        sheet.button(
            new_r,
            "+ NEW ROUTE",
            Click::NewRoute,
            if t.route.is_none() {
                Tone::Active
            } else {
                Tone::Normal
            },
        );
        sheet.items.push(Item::Fill {
            r: (lx + lw + pad, top, l.ui as i32, bottom - top),
            color: shade(DIM, 0.5),
        });

        // Right: the route's stops in order, then stops to add.
        let rx = lx + lw + pad * 2;
        let rw = x + w - pad - rx;
        let route = t.route.and_then(|id| sim.route(id));
        let heading = match route {
            Some(r) => r.name(),
            None => "NEW ROUTE".to_string(),
        };
        sheet.text(rx, top, heading, l.text, ACCENT);
        sheet.text(
            rx + l.t(70),
            top,
            "STOPS IN ORDER; THE LAST LEADS BACK TO THE FIRST",
            l.text * 0.85,
            DIM,
        );
        let mut sy = top + l.t(14);
        let bw = l.t(18);
        if t.draft.is_empty() {
            sheet.text(
                rx,
                sy + l.t(2),
                "PICK STOPS FROM THE LIST BELOW",
                l.text,
                DIM,
            );
            sy += row_h;
        }
        let max_stops = 8;
        // Orders can be changed on a saved route with no unsaved edits, so
        // each toggle means the stop it is next to.
        let clean = !t.dirty(sim);
        let fw = l.t(56);
        let buttons_w = 3 * (bw + l.t(2)) + fw + l.t(2);
        for (i, &sid) in t.draft.iter().enumerate().take(max_stops) {
            let name = sim.station(sid).map_or("?".to_string(), |s| s.name.clone());
            sheet.items.push(Item::Row {
                r: (rx, sy, rw - buttons_w, row_h),
                click: None,
                cells: vec![
                    cell(0, format!("{}", i + 1), DIM),
                    cell(l.t(14), fit(&name, rw - buttons_w - l.t(16), l.text), TEXT),
                ],
                selected: false,
            });
            let by = sy + l.t(1);
            let wait = route.filter(|_| clean).map(|r| r.order(i).wait_full);
            let tone = match wait {
                Some(true) => Tone::Active,
                Some(false) => Tone::Normal,
                None => Tone::Off,
            };
            sheet.button(
                (rx + rw - buttons_w, by, fw, row_h - l.t(2)),
                // Lit when on.
                "FULL LOAD",
                Click::WaitFull(i),
                tone,
            );
            let bx = rx + rw - 3 * (bw + l.t(2));
            let small = |k: i32| (bx + k * (bw + l.t(2)), by, bw, row_h - l.t(2));
            let up = if i > 0 { Tone::Normal } else { Tone::Off };
            let down = if i + 1 < t.draft.len() {
                Tone::Normal
            } else {
                Tone::Off
            };
            sheet.button(small(0), "UP", Click::MoveUp(i), up);
            sheet.button(small(1), "DN", Click::MoveDown(i), down);
            sheet.button(small(2), "X", Click::RemoveStop(i), Tone::Danger);
            sy += row_h;
        }
        if t.draft.len() > max_stops {
            let more = format!("+{} MORE", t.draft.len() - max_stops);
            sheet.text(rx + l.t(14), sy + l.t(2), more, l.text, DIM);
            sy += row_h;
        }

        // The bar along the bottom: what is wrong or what to do, and buttons.
        let bar_y = bottom - l.t(16);
        let status_y = bar_y - l.t(14);
        let dirty = t.dirty(sim);
        let (status, color, can_save) = if !dirty {
            match route {
                Some(r) => {
                    let on: Vec<_> = sim.vehicles_on(r.id).collect();
                    let p: i64 = on.iter().map(|v| v.profit_this_year).sum();
                    (
                        format!(
                            "{} ON THIS ROUTE. PROFIT THIS YEAR {}",
                            vehicle_count(sim, &r.stops, on.len()),
                            fmt_money(p)
                        ),
                        TEXT,
                        false,
                    )
                }
                None => ("ADD AT LEAST TWO OF YOUR STOPS".to_string(), DIM, false),
            }
        } else {
            match sim.quote(&self.world, PLAYER, &t.save_command()) {
                Ok(_) => ("UNSAVED CHANGES. ENTER SAVES".to_string(), ACCENT, true),
                Err(r) => (r.to_string(), NEGATIVE, false),
            }
        };
        sheet.text(rx, status_y, fit(&status, rw, l.text), l.text, color);
        let gap = l.t(4);
        let b3 = (rw - gap * 2) / 3;
        let save_tone = if can_save { Tone::Active } else { Tone::Off };
        sheet.button(
            (rx, bar_y, b3, l.t(16)),
            "SAVE [ENTER]",
            Click::Save,
            save_tone,
        );
        let can_buy = route.is_some() && !dirty;
        let mid = (rx + b3 + gap, bar_y, b3, l.t(16));
        let kind = route_vehicle(sim, &t.draft);
        let (what, price) = (kind.spec().name, sim.price(Price::Vehicle(kind)));
        if kind.spec().stop.gathers_passengers() {
            sheet.button(
                mid,
                format!("BUY {what} {}", fmt_money(price)),
                Click::BuyBus,
                if can_buy { Tone::Normal } else { Tone::Off },
            );
        } else {
            // One button per cargo the route can carry.
            let cargoes = sim.route_cargoes(&t.draft);
            if cargoes.is_empty() {
                sheet.button(mid, "NO CARGO TO CARRY", Click::BuyBus, Tone::Off);
            }
            let n = cargoes.len().max(1) as i32;
            let w1 = (mid.2 - gap * (n - 1)) / n;
            for (k, &c) in cargoes.iter().enumerate() {
                let label = if n == 1 {
                    format!("BUY {} {what} {}", c.name(), fmt_money(price))
                } else {
                    format!("+{} {what}", c.name())
                };
                sheet.button(
                    (mid.0 + k as i32 * (w1 + gap), mid.1, w1, mid.3),
                    label,
                    Click::BuyTruck(c),
                    if can_buy { Tone::Normal } else { Tone::Off },
                );
            }
        }
        let can_delete = route.is_some_and(|r| sim.vehicles_on(r.id).next().is_none());
        sheet.button(
            (rx + 2 * (b3 + gap), bar_y, b3, l.t(16)),
            "DELETE ROUTE",
            Click::DeleteRoute,
            if can_delete { Tone::Danger } else { Tone::Off },
        );

        // Stops to add: all the company's, scrolling.
        let list_top = sy + l.t(6);
        sheet.text(rx, list_top, "ADD A STOP (CLICK)", l.text, DIM);
        let area = (
            rx,
            list_top + l.t(13),
            rw,
            status_y - l.t(4) - (list_top + l.t(13)),
        );
        let kind = sim.stops_kind(&t.draft);
        let mine: Vec<_> = sim
            .stations
            .iter()
            .filter(|s| s.owner == PLAYER && kind.is_none_or(|k| s.kind == k))
            .collect();
        let fits = (area.3 / row_h).max(0) as usize;
        sheet.max_scroll = mine.len().saturating_sub(fits);
        sheet.scroll_area = Some(area);
        if mine.is_empty() {
            sheet.text(
                rx,
                area.1 + l.t(2),
                "YOU HAVE NO STOPS YET: BUILD SOME WITH THE ROAD MENU [2]",
                l.text,
                DIM,
            );
        }
        let last = t.draft.last().copied();
        for (i, st) in mine
            .iter()
            .skip(t.scroll.min(sheet.max_scroll))
            .take(fits)
            .enumerate()
        {
            let same = last == Some(st.id);
            sheet.items.push(Item::Row {
                r: (area.0, area.1 + i as i32 * row_h, area.2, row_h),
                click: (!same).then_some(Click::AddStop(st.id)),
                cells: vec![
                    cell(
                        l.t(3),
                        fit(&st.name, rw - l.t(120), l.text),
                        if same { DIM } else { TEXT },
                    ),
                    cell_r(
                        rw - l.t(60),
                        if st.kind.gathers_passengers() {
                            format!("{} WAITING", st.waiting)
                        } else {
                            let what = calls_at(st.kind).spec().name;
                            format!("{what} STOP {}T", st.waiting_total())
                        },
                        DIM,
                    ),
                    cell_r(rw - l.t(3), format!("{}%", st.rating), DIM),
                ],
                selected: false,
            });
        }
        sheet
    }
}

/// The timetable's own clicks: editing the draft, saving, buying, deleting.
fn click(s: &mut Session, c: Click) -> Option<String> {
    let tt = match &mut s.window {
        Some(Window::Timetable(t)) => Some(t),
        _ => None,
    };
    match c {
        Click::AddStop(id) => {
            let t = tt?;
            if t.draft.last() != Some(&id) {
                t.draft.push(id);
            }
        }
        Click::RemoveStop(i) => {
            let t = tt?;
            if i < t.draft.len() {
                t.draft.remove(i);
            }
        }
        Click::MoveUp(i) => {
            let t = tt?;
            if i > 0 && i < t.draft.len() {
                t.draft.swap(i - 1, i);
            }
        }
        Click::MoveDown(i) => {
            let t = tt?;
            if i + 1 < t.draft.len() {
                t.draft.swap(i, i + 1);
            }
        }
        Click::Save => {
            let t = tt?;
            let cmd = t.save_command();
            let new = t.route.is_none();
            if let Err(r) = s.act_player(cmd, None) {
                return Some(r.to_string());
            }
            if new {
                let id = s.sim.routes.last().map(|r| r.id);
                if let Some(Window::Timetable(t)) = &mut s.window {
                    t.route = id;
                }
            }
            return Some("ROUTE SAVED".into());
        }
        Click::BuyBus | Click::BuyTruck(_) => {
            let id = tt?.route?;
            // New vehicles start at the route's first stop.
            let first = s.sim.route(id).and_then(|r| r.stops.first().copied());
            let at = first.and_then(|id| s.sim.station(id)).map(|st| st.tile);
            let route = RouteSpec::Id(id);
            let cmd = match c {
                Click::BuyTruck(cargo) => SimCommand::BuyTruck { route, cargo },
                _ => SimCommand::BuyBus { route },
            };
            match s.act_player(cmd, at) {
                Ok(_) => {
                    let name = s.sim.vehicles.last()?.name.clone();
                    return Some(format!("{name} BOUGHT"));
                }
                Err(r) => return Some(r.to_string()),
            }
        }
        Click::WaitFull(i) => {
            let t = tt?;
            let route = t.route?;
            if t.dirty(&s.sim) {
                return Some("SAVE THE ROUTE FIRST".into());
            }
            let on = !s.sim.route(route)?.order(i).wait_full;
            let cmd = SimCommand::SetWaitFull { route, stop: i, on };
            if let Err(r) = s.act_player(cmd, None) {
                return Some(r.to_string());
            }
            let name = s
                .sim
                .route(route)?
                .stops
                .get(i)
                .and_then(|&id| s.sim.station(id));
            let name = name.map_or("?".to_string(), |st| st.name.clone());
            return Some(if on {
                format!("VEHICLES WAIT TO FILL UP AT {name}")
            } else {
                format!("VEHICLES NO LONGER WAIT AT {name}")
            });
        }
        Click::DeleteRoute => {
            let route = tt?.route?;
            let cmd = SimCommand::DeleteRoute { route };
            if let Err(r) = s.act_player(cmd, None) {
                return Some(r.to_string());
            }
            s.window = Some(Window::Timetable(Timetable::new_route(None)));
        }
        _ => {}
    }
    None
}

/// The kind of vehicle that runs between these stops (a bus if none yet).
fn route_vehicle(sim: &crate::sim::Sim, stops: &[StationId]) -> VehicleKind {
    sim.stops_kind(stops).map_or(VehicleKind::Bus, calls_at)
}

/// "3 BUSES" or "1 TRUCK", by the kind of stops.
fn vehicle_count(sim: &crate::sim::Sim, stops: &[StationId], n: usize) -> String {
    let spec = route_vehicle(sim, stops).spec();
    let what = if n == 1 { spec.name } else { spec.plural };
    format!("{n} {what}")
}
