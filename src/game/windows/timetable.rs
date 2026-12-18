//! The Timetable window (T): make and edit routes, and buy vehicles for them.

use super::*;
use crate::sim::economy::Price;
use crate::sim::rail::train::{MAX_CARS, monorail_preset};
use crate::sim::rail::{CarKind, Train};
use crate::sim::routes::{Route, RouteSpec};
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
    /// Building a train for the route: the cars behind the locomotive so far.
    pub(super) consist: Option<Vec<CarKind>>,
}

impl Timetable {
    pub(in crate::game) fn new_route(first: Option<StationId>) -> Self {
        Self {
            route: None,
            draft: first.into_iter().collect(),
            scroll: 0,
            consist: None,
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
            consist: None,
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

/// A car's name for the consist list: "COACH" or "ORE WAGON".
fn car_name(c: CarKind) -> String {
    match c {
        CarKind::Coach => "COACH".to_string(),
        CarKind::Wagon(cargo) => format!("{} WAGON", cargo.name()),
        CarKind::Monorail => "MONORAIL CAR".to_string(),
        CarKind::Tram => "TRAM".to_string(),
    }
}

impl Session {
    /// The right-hand side while building a train: the consist, buttons to
    /// add cars, its size and price, and what `Sim::quote` says of buying it.
    fn consist_pane(
        &self,
        sheet: &mut Sheet,
        l: &Layout,
        area: Rect,
        route: &Route,
        cars: &[CarKind],
    ) {
        let (rx, top, rw, bottom) = area;
        let sim = &self.sim;
        let row_h = l.t(13);
        // A monorail is a fixed set: no adding or removing cars.
        let mono = cars.first().is_some_and(|c| c.track().elevated());
        sheet.text(
            rx,
            top,
            format!(
                "BUY A {} FOR {}",
                if mono { "MONORAIL" } else { "TRAIN" },
                route.name()
            ),
            l.text,
            ACCENT,
        );
        let mut y = top + l.t(14);
        let row = |sheet: &mut Sheet, y: i32, cells: Vec<Cell>| {
            sheet.items.push(Item::Row {
                r: (rx, y, rw, row_h),
                click: None,
                cells,
                selected: false,
            });
        };
        let bw = l.t(18);
        let price_x = rw - bw - l.t(6);
        row(
            sheet,
            y,
            vec![
                cell(
                    l.t(3),
                    if mono { "DRIVING CAR" } else { "LOCOMOTIVE" },
                    TEXT,
                ),
                cell(
                    l.t(120),
                    format!("{:.0} M", Train::new(cars).loco_len_m()),
                    DIM,
                ),
                cell_r(
                    price_x,
                    fmt_money(if mono {
                        sim.price(Price::MonoPower)
                    } else {
                        sim.model_price(
                            VehicleKind::Train,
                            sim.company(PLAYER).model(VehicleKind::Train),
                        )
                    }),
                    DIM,
                ),
            ],
        );
        y += row_h;
        // Room: the bar, status, summary (two lines) and the add buttons.
        let list_end = bottom - l.t(16 + 14 + 28 + 22);
        for (i, &c) in cars.iter().enumerate() {
            if y + row_h > list_end {
                row(
                    sheet,
                    y,
                    vec![cell(l.t(3), format!("+{} MORE", cars.len() - i), DIM)],
                );
                break;
            }
            let what = match c {
                CarKind::Coach => format!("{} PASSENGERS", c.capacity()),
                CarKind::Wagon(_) => format!("{} T", c.capacity()),
                CarKind::Monorail => format!("{} PASSENGERS", c.capacity()),
                CarKind::Tram => format!("{} PASSENGERS", c.capacity()),
            };
            row(
                sheet,
                y,
                vec![
                    cell(l.t(3), format!("{} {}", i + 1, car_name(c)), TEXT),
                    cell(l.t(120), what, DIM),
                    cell_r(price_x, fmt_money(sim.price(Price::Car(c.class()))), DIM),
                ],
            );
            let by = y + l.t(1);
            if !mono {
                sheet.button(
                    (rx + rw - bw, by, bw, row_h - l.t(2)),
                    "X",
                    Click::RemoveCar(i),
                    Tone::Danger,
                );
            }
            y += row_h;
        }

        // Cars to add: a coach, and a wagon for each cargo the route moves.
        let adds_y = bottom - l.t(16 + 14 + 28 + 18);
        let cargoes = sim.route_cargoes(&route.stops);
        let full = cars.len() >= MAX_CARS;
        let mut kinds = vec![CarKind::Coach];
        kinds.extend(cargoes.iter().map(|&c| CarKind::Wagon(c)));
        if mono {
            kinds.clear();
        }
        let gap = l.t(3);
        let n = kinds.len() as i32 + 1;
        let w1 = (rw - gap * (n - 1)) / n;
        if !mono {
            sheet.text(rx, adds_y - l.t(11), "ADD A CAR", l.text * 0.85, DIM);
        }
        for (k, &c) in kinds.iter().enumerate() {
            let label = match c {
                CarKind::Coach => "+ COACH".to_string(),
                CarKind::Wagon(cargo) => format!("+ {}", cargo.name()),
                CarKind::Monorail => "+ CAR".to_string(),
                CarKind::Tram => "+ TRAM".to_string(),
            };
            sheet.button(
                (rx + k as i32 * (w1 + gap), adds_y, w1, l.t(16)),
                label,
                Click::AddCar(c),
                if full { Tone::Off } else { Tone::Normal },
            );
        }
        if mono {
            sheet.text(
                rx,
                adds_y + l.t(4),
                "A MONORAIL IS A FIXED SET OF CARS, PASSENGERS ONLY",
                l.text * 0.85,
                DIM,
            );
        } else if cargoes.is_empty() {
            let x = rx + kinds.len() as i32 * (w1 + gap);
            sheet.text(
                x,
                adds_y + l.t(4),
                "NO CARGO BETWEEN THESE STOPS",
                l.text * 0.85,
                DIM,
            );
        }

        // Size, speed, capacity and running cost.
        let t = Train::new(cars);
        let passengers: u32 = cars
            .iter()
            .filter(|c| matches!(c, CarKind::Coach | CarKind::Monorail))
            .map(|c| c.capacity())
            .sum();
        let mut load = vec![];
        if passengers > 0 {
            load.push(format!("{passengers} PASSENGERS"));
        }
        for &cargo in &cargoes {
            let tonnes: u32 = cars
                .iter()
                .filter(|&&c| c == CarKind::Wagon(cargo))
                .map(|c| c.capacity())
                .sum();
            if tonnes > 0 {
                load.push(format!("{tonnes} T {}", cargo.name()));
            }
        }
        let size = format!(
            "{} CARS, {:.0} M LONG (PLATFORMS OF {:.0} M OR MORE)   TOP SPEED {:.0} KM/H",
            cars.len(),
            t.length_m(),
            t.length_m() + sim.scale.metres(1.0),
            {
                let mut t = Train::new(cars);
                t.model = sim.company(PLAYER).model(VehicleKind::Train);
                t.top_speed() * 3.6
            }
        );
        let running = if mono {
            sim.price(Price::MonoPowerRunning)
        } else {
            sim.model_running(
                VehicleKind::Train,
                sim.company(PLAYER).model(VehicleKind::Train),
            )
        } + cars
            .iter()
            .map(|c| sim.price(Price::CarRunning(c.class())))
            .sum::<i64>();
        let sum_y = bottom - l.t(16 + 14 + 28);
        sheet.text(rx, sum_y, fit(&size, rw, l.text), l.text, TEXT);
        let carry = if load.is_empty() {
            "CARRIES NOTHING YET".to_string()
        } else {
            format!(
                "CARRIES {}   RUNS {} A YEAR",
                load.join(", "),
                fmt_money(running)
            )
        };
        sheet.text(rx, sum_y + l.t(13), fit(&carry, rw, l.text), l.text, DIM);

        // The bar: the price or the refusal, and buttons.
        let bar_y = bottom - l.t(16);
        let status_y = bar_y - l.t(14);
        let cmd = SimCommand::BuyTrain {
            route: RouteSpec::Id(route.id),
            cars: cars.to_vec(),
        };
        let (status, color, can_buy) = match sim.quote(&self.world, PLAYER, &cmd) {
            Ok(cost) => {
                let (line, ok) = super::super::tools::price_line(cost, sim.company(PLAYER).money);
                (line, if ok { POSITIVE } else { NEGATIVE }, ok)
            }
            Err(r) => (r.to_string(), NEGATIVE, false),
        };
        let kinds = if mono {
            vec![]
        } else {
            vec![VehicleKind::Train]
        };
        let used = self.model_buttons(sheet, l, (rx, rw, status_y), &kinds);
        sheet.text(rx, status_y, fit(&status, rw - used, l.text), l.text, color);
        let gap = l.t(4);
        let b2 = (rw - gap) / 2;
        sheet.button(
            (rx, bar_y, b2, l.t(16)),
            "BUY THIS TRAIN",
            Click::BuyTrain,
            if can_buy { Tone::Active } else { Tone::Off },
        );
        sheet.button(
            (rx + b2 + gap, bar_y, b2, l.t(16)),
            "BACK TO STOPS",
            Click::CloseTrain,
            Tone::Normal,
        );
    }

    /// Buttons along the right of the status line that cycle the make of
    /// each of `kinds` bought next. Returns the width they take (0 if none).
    fn model_buttons(
        &self,
        sheet: &mut Sheet,
        l: &Layout,
        (rx, rw, y): (i32, i32, i32),
        kinds: &[VehicleKind],
    ) -> i32 {
        if kinds.is_empty() {
            return 0;
        }
        let gap = l.t(4);
        let each = l.t(112);
        let total = each * kinds.len() as i32 + gap * (kinds.len() as i32 - 1);
        for (k, &kind) in kinds.iter().enumerate() {
            let make = kind.model(self.sim.company(PLAYER).model(kind));
            sheet.button(
                (
                    rx + rw - total + k as i32 * (each + gap),
                    y - l.t(1),
                    each,
                    l.t(13),
                ),
                format!("{}: {}", kind.spec().name, make.name),
                Click::NextModel(kind),
                Tone::Normal,
            );
        }
        total + gap
    }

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
        if let (Some(cars), Some(r)) = (&t.consist, route) {
            self.consist_pane(&mut sheet, l, (rx, top, rw, bottom), r, cars);
            return sheet;
        }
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
        let mut kinds = Vec::new();
        if route.is_some() {
            let k = route_vehicle(sim, &t.draft);
            if k != VehicleKind::Train || !sim.tram_route(&t.draft).is_ok() {
                kinds.push(k);
            }
            if k.spec().stop.gathers_passengers() && sim.tram_route(&t.draft).is_ok() {
                kinds.push(VehicleKind::Tram);
            }
        }
        let used = self.model_buttons(&mut sheet, l, (rx, rw, status_y), &kinds);
        sheet.text(rx, status_y, fit(&status, rw - used, l.text), l.text, color);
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
        let (what, price) = (
            kind.spec().name,
            sim.model_price(kind, sim.company(PLAYER).model(kind)),
        );
        if kind == VehicleKind::Train {
            sheet.button(
                mid,
                "BUY A TRAIN...",
                Click::BuildTrain,
                if can_buy { Tone::Normal } else { Tone::Off },
            );
        } else if kind.spec().stop.gathers_passengers() {
            // Stops on connected tram track also take a tram.
            let tram = sim.tram_route(&t.draft).is_ok();
            let tone = if can_buy { Tone::Normal } else { Tone::Off };
            if tram {
                let half = (mid.2 - gap) / 2;
                let tram_price = sim.train_price_of(
                    &[CarKind::Tram],
                    sim.company(PLAYER).model(VehicleKind::Tram),
                );
                sheet.button(
                    (mid.0, mid.1, half, mid.3),
                    format!("BUY {what} {}", fmt_money(price)),
                    Click::BuyBus,
                    tone,
                );
                sheet.button(
                    (mid.0 + half + gap, mid.1, half, mid.3),
                    format!("BUY TRAM {}", fmt_money(tram_price)),
                    Click::BuyTram,
                    tone,
                );
            } else {
                sheet.button(
                    mid,
                    format!("BUY {what} {}", fmt_money(price)),
                    Click::BuyBus,
                    tone,
                );
            }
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
                "YOU HAVE NO STOPS YET: BUILD SOME WITH THE ROAD [2] OR RAIL [3] MENU",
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
                        if st.is_rail() {
                            format!(
                                "{} WAITING +{}T",
                                st.waiting,
                                st.waiting_total() - st.waiting
                            )
                        } else if st.kind.gathers_passengers() {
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
        Click::NextModel(kind) => {
            let next = (s.sim.company(PLAYER).model(kind) as usize + 1) % kind.models().len();
            let m = kind.model(next as u8);
            return match s.act_player(
                SimCommand::ChooseModel {
                    kind,
                    model: next as u8,
                },
                None,
            ) {
                Ok(_) => Some(format!(
                    "{}: PRICE {}% RUNNING {}% SIZE {}% SPEED {}% RELIABILITY {}",
                    m.name, m.price_pct, m.running_pct, m.capacity_pct, m.speed_pct, m.reliability
                )),
                Err(r) => Some(r.to_string()),
            };
        }
        Click::BuyBus | Click::BuyTruck(_) | Click::BuyTram => {
            let id = tt?.route?;
            // New vehicles start at the route's first stop.
            let first = s.sim.route(id).and_then(|r| r.stops.first().copied());
            let at = first.and_then(|id| s.sim.station(id)).map(|st| st.tile);
            let route = RouteSpec::Id(id);
            let cmd = match c {
                Click::BuyTruck(cargo) => SimCommand::BuyTruck { route, cargo },
                Click::BuyTram => SimCommand::BuyTram { route },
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
        Click::BuildTrain => {
            // A route of monorail stations gets the monorail's fixed set.
            let mono = tt.as_ref().and_then(|t| t.route).is_some_and(|id| {
                s.sim
                    .route(id)
                    .and_then(|r| r.stops.first().copied())
                    .and_then(|st| s.sim.station_track(st))
                    .is_some_and(|k| k.elevated())
            });
            let tt = tt?;
            tt.consist.get_or_insert_with(|| {
                if mono {
                    monorail_preset()
                } else {
                    vec![CarKind::Coach; 2]
                }
            });
        }
        Click::CloseTrain => {
            tt?.consist = None;
        }
        Click::AddCar(kind) => {
            let cars = tt?.consist.as_mut()?;
            if cars.len() < MAX_CARS && cars.first().is_none_or(|c| kind.track() == c.track()) {
                cars.push(kind);
            }
        }
        Click::RemoveCar(i) => {
            let cars = tt?.consist.as_mut()?;
            if i < cars.len() && !cars[i].track().elevated() {
                cars.remove(i);
            }
        }
        Click::BuyTrain => {
            let t = tt?;
            let (id, cars) = (t.route?, t.consist.clone()?);
            let first = s.sim.route(id).and_then(|r| r.stops.first().copied());
            let at = first.and_then(|id| s.sim.station(id)).map(|st| st.tile);
            let cmd = SimCommand::BuyTrain {
                route: RouteSpec::Id(id),
                cars,
            };
            return match s.act_player(cmd, at) {
                Ok(_) => Some(format!("{} BOUGHT", s.sim.vehicles.last()?.name)),
                Err(r) => Some(r.to_string()),
            };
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
