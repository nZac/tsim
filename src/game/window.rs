//! Windows over the middle of the screen: Assets (everything the company owns)
//! and the Timetable (make and edit routes, buy vehicles for them).
//!
//! Each window is built as a `Sheet`, a flat list of things to draw, some of
//! them clickable. Drawing and hit-testing both build the same sheet, so they
//! always agree.

use super::input::inside;
use super::*;
use crate::sim::command::Command as SimCommand;
use crate::sim::economy::{BUS_PRICE, TRUCK_PRICE};
use crate::sim::industry::Cargo;
use crate::sim::routes::{RouteId, RouteSpec};
use crate::sim::stations::StationId;
use crate::sim::stations::StationKind;
use crate::sim::vehicles::VehicleId;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum WindowKind {
    Timetable,
    Assets,
}

impl WindowKind {
    pub(super) const ALL: [WindowKind; 2] = [WindowKind::Timetable, WindowKind::Assets];

    pub(super) fn name(self) -> &'static str {
        match self {
            WindowKind::Timetable => "TIMETABLE",
            WindowKind::Assets => "ASSETS",
        }
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            WindowKind::Timetable => "T",
            WindowKind::Assets => "V",
        }
    }

    pub(super) fn hint(self) -> &'static str {
        match self {
            WindowKind::Timetable => "MAKE AND EDIT ROUTES, AND BUY VEHICLES FOR THEM",
            WindowKind::Assets => "EVERY ROUTE, VEHICLE AND STOP YOU OWN",
        }
    }

    pub(super) fn icon(self) -> Icon {
        match self {
            WindowKind::Timetable => Icon::Clock,
            WindowKind::Assets => Icon::List,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub(super) enum Window {
    Assets { scroll: usize },
    Timetable(Timetable),
}

impl Window {
    pub(super) fn kind(&self) -> WindowKind {
        match self {
            Window::Assets { .. } => WindowKind::Assets,
            Window::Timetable(_) => WindowKind::Timetable,
        }
    }

    fn scroll_mut(&mut self) -> &mut usize {
        match self {
            Window::Assets { scroll } => scroll,
            Window::Timetable(t) => &mut t.scroll,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub(super) struct Timetable {
    /// The route being edited; `None` while making a new one.
    pub(super) route: Option<RouteId>,
    /// Its stops as edited, not yet saved.
    pub(super) draft: Vec<StationId>,
    /// How far down the list of stops to add.
    pub(super) scroll: usize,
}

impl Timetable {
    pub(super) fn new_route(first: Option<StationId>) -> Self {
        Self {
            route: None,
            draft: first.into_iter().collect(),
            scroll: 0,
        }
    }

    pub(super) fn open(sim: &crate::sim::Sim, route: RouteId) -> Self {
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

/// Something clickable in a window.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Click {
    Close,
    /// Open a route in the timetable.
    OpenRoute(RouteId),
    NewRoute,
    /// Select a vehicle or stop and go to it.
    Vehicle(VehicleId),
    Stop(StationId),
    AddStop(StationId),
    RemoveStop(usize),
    MoveUp(usize),
    MoveDown(usize),
    Save,
    BuyBus,
    BuyTruck(Cargo),
    DeleteRoute,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tone {
    Normal,
    /// Selected or recommended.
    Active,
    Danger,
    /// Shown but does nothing.
    Off,
}

/// One cell of a row: text at an x offset, right-aligned to it if `right`.
struct Cell {
    x: i32,
    text: String,
    color: u32,
    right: bool,
}

enum Item {
    Text {
        x: i32,
        y: i32,
        text: String,
        scale: f32,
        color: u32,
    },
    Fill {
        r: Rect,
        color: u32,
    },
    Button {
        r: Rect,
        label: String,
        click: Click,
        tone: Tone,
    },
    /// A full-width list row, clickable when it has a click.
    Row {
        r: Rect,
        click: Option<Click>,
        cells: Vec<Cell>,
        selected: bool,
    },
}

pub(super) struct Sheet {
    pub(super) rect: Rect,
    items: Vec<Item>,
    /// Where the mouse wheel scrolls, and how far it can.
    pub(super) scroll_area: Option<Rect>,
    pub(super) max_scroll: usize,
}

/// `text` cut to fit `w` pixels, with ".." if cut.
fn fit(text: &str, w: i32, scale: f32) -> String {
    if font::text_width(text, scale) as i32 <= w {
        return text.to_string();
    }
    let mut t: String = text.to_string();
    while !t.is_empty() && font::text_width(&format!("{t}.."), scale) as i32 > w {
        t.pop();
    }
    format!("{}..", t.trim_end())
}

impl Sheet {
    fn new(rect: Rect) -> Self {
        Self {
            rect,
            items: Vec::new(),
            scroll_area: None,
            max_scroll: 0,
        }
    }

    fn text(&mut self, x: i32, y: i32, text: impl Into<String>, scale: f32, color: u32) {
        self.items.push(Item::Text {
            x,
            y,
            text: text.into(),
            scale,
            color,
        });
    }

    fn button(&mut self, r: Rect, label: impl Into<String>, click: Click, tone: Tone) {
        self.items.push(Item::Button {
            r,
            label: label.into(),
            click,
            tone,
        });
    }

    /// The clickable thing under a point.
    pub(super) fn click_at(&self, x: f32, y: f32) -> Option<Click> {
        self.items.iter().rev().find_map(|i| match i {
            Item::Button { r, click, tone, .. } if *tone != Tone::Off && inside(*r, x, y) => {
                Some(*click)
            }
            Item::Row {
                r, click: Some(c), ..
            } if inside(*r, x, y) => Some(*c),
            _ => None,
        })
    }

    fn draw(&self, canvas: &mut Canvas, l: &Layout, alpha: u8, hovered: Option<Click>) {
        panel(canvas, l, self.rect, alpha.max(245));
        for item in &self.items {
            match item {
                Item::Text {
                    x,
                    y,
                    text,
                    scale,
                    color,
                } => canvas.text_f(*x, *y, text, *scale, *color),
                Item::Fill { r, color } => canvas.fill_rect(r.0, r.1, r.2, r.3, *color),
                Item::Button {
                    r,
                    label,
                    click,
                    tone,
                } => {
                    let hot = hovered == Some(*click) && *tone != Tone::Off;
                    let bg = match tone {
                        Tone::Active => shade(ACCENT, if hot { 0.6 } else { 0.45 }),
                        _ if hot => shade(BACKGROUND, 2.8),
                        _ => shade(BACKGROUND, 1.9),
                    };
                    canvas.fill_rect(r.0, r.1, r.2, r.3, bg);
                    let ink = match tone {
                        Tone::Normal => TEXT,
                        Tone::Active => ACCENT,
                        Tone::Danger => NEGATIVE,
                        Tone::Off => shade(DIM, 0.7),
                    };
                    let s = l.text * 0.9;
                    let label = fit(label, r.2 - l.t(4), s);
                    let tw = font::text_width(&label, s) as i32;
                    let ty = r.1 + (r.3 - font::cap_height(s)) / 2;
                    canvas.text_f(r.0 + (r.2 - tw) / 2, ty, &label, s, ink);
                }
                Item::Row {
                    r,
                    click,
                    cells,
                    selected,
                } => {
                    if *selected {
                        canvas.fill_rect(r.0, r.1, r.2, r.3, shade(ACCENT, 0.3));
                    } else if click.is_some() && hovered == *click {
                        canvas.fill_rect(r.0, r.1, r.2, r.3, shade(BACKGROUND, 2.4));
                    }
                    let ty = r.1 + (r.3 - font::cap_height(l.text)) / 2;
                    for c in cells {
                        let x = if c.right {
                            r.0 + c.x - font::text_width(&c.text, l.text) as i32
                        } else {
                            r.0 + c.x
                        };
                        canvas.text_f(x, ty, &c.text, l.text, c.color);
                    }
                }
            }
        }
    }
}

fn cell(x: i32, text: impl Into<String>, color: u32) -> Cell {
    Cell {
        x,
        text: text.into(),
        color,
        right: false,
    }
}

fn cell_r(x: i32, text: impl Into<String>, color: u32) -> Cell {
    Cell {
        x,
        text: text.into(),
        color,
        right: true,
    }
}

fn money_color(v: i64) -> u32 {
    match v {
        0 => DIM,
        v if v < 0 => NEGATIVE,
        _ => POSITIVE,
    }
}

impl Layout {
    /// A window's rectangle: most of the screen between the top bar and toolbar.
    pub(super) fn window_rect(&self) -> Rect {
        let top = self.top_h() + self.margin * 2;
        let bottom = self.toolbar_rect().1 - self.margin * 2 - self.t(40);
        let w = self.t(600).min(self.w as i32 - self.margin * 4);
        let h = self.t(380).min(bottom - top);
        ((self.w as i32 - w) / 2, top, w, h)
    }
}

impl Session {
    /// The open window, built for drawing or clicking.
    pub(super) fn sheet(&self, l: &Layout) -> Option<Sheet> {
        match self.window.as_ref()? {
            Window::Assets { scroll } => Some(self.assets_sheet(l, *scroll)),
            Window::Timetable(t) => Some(self.timetable_sheet(l, t)),
        }
    }

    /// A window's title bar: the name, and a close button with its key.
    fn title(&self, sheet: &mut Sheet, l: &Layout, kind: WindowKind) {
        let (x, y, w, _) = sheet.rect;
        let pad = l.t(8);
        sheet.text(x + pad, y + l.t(9), kind.name(), l.text * 1.1, ACCENT);
        let bw = l.t(80);
        sheet.button(
            (x + w - pad - bw, y + l.t(6), bw, l.t(14)),
            format!("CLOSE [{}]", kind.key()),
            Click::Close,
            Tone::Normal,
        );
    }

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
        for (i, &sid) in t.draft.iter().enumerate().take(max_stops) {
            let name = sim.station(sid).map_or("?".to_string(), |s| s.name.clone());
            sheet.items.push(Item::Row {
                r: (rx, sy, rw - 3 * (bw + l.t(2)), row_h),
                click: None,
                cells: vec![
                    cell(0, format!("{}", i + 1), DIM),
                    cell(l.t(14), fit(&name, rw - l.t(90), l.text), TEXT),
                ],
                selected: false,
            });
            let bx = rx + rw - 3 * (bw + l.t(2));
            let by = sy + l.t(1);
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
        if sim.stops_kind(&t.draft) != Some(StationKind::Truck) {
            sheet.button(
                mid,
                format!("BUY BUS {}", fmt_money(BUS_PRICE)),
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
                    format!("BUY {} TRUCK {}", c.name(), fmt_money(TRUCK_PRICE))
                } else {
                    format!("+{} TRUCK", c.name())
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
                        match st.kind {
                            StationKind::Bus => format!("{} WAITING", st.waiting),
                            StationKind::Truck => format!("TRUCK STOP {}T", st.waiting_total()),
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

    /// Carries out a click in a window; returns a message for the status line.
    pub(super) fn window_click(&mut self, c: Click) -> Option<String> {
        let tt = match &mut self.window {
            Some(Window::Timetable(t)) => Some(t),
            _ => None,
        };
        match c {
            Click::Close => self.window = None,
            Click::OpenRoute(id) => {
                self.window = Some(Window::Timetable(Timetable::open(&self.sim, id)));
            }
            Click::NewRoute => self.window = Some(Window::Timetable(Timetable::new_route(None))),
            Click::Vehicle(id) => {
                let tile = self.sim.vehicle(id).map(|v| self.sim.vehicle_tile(v));
                self.selected = Some(Selection::Vehicle(id));
                self.window = None;
                if let Some(t) = tile {
                    self.jump_to(t);
                }
            }
            Click::Stop(id) => {
                let tile = self.sim.station(id).map(|s| s.tile);
                self.selected = Some(Selection::Station(id));
                self.window = None;
                if let Some(t) = tile {
                    self.jump_to(t);
                }
            }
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
                if let Err(r) = self.act_player(cmd, None) {
                    return Some(r.to_string());
                }
                if new {
                    let id = self.sim.routes.last().map(|r| r.id);
                    if let Some(Window::Timetable(t)) = &mut self.window {
                        t.route = id;
                    }
                }
                return Some("ROUTE SAVED".into());
            }
            Click::BuyBus | Click::BuyTruck(_) => {
                let id = tt?.route?;
                // New vehicles start at the route's first stop.
                let first = self.sim.route(id).and_then(|r| r.stops.first().copied());
                let at = first.and_then(|s| self.sim.station(s)).map(|s| s.tile);
                let route = RouteSpec::Id(id);
                let cmd = match c {
                    Click::BuyTruck(cargo) => SimCommand::BuyTruck { route, cargo },
                    _ => SimCommand::BuyBus { route },
                };
                match self.act_player(cmd, at) {
                    Ok(_) => {
                        let name = self.sim.vehicles.last()?.name.clone();
                        return Some(format!("{name} BOUGHT"));
                    }
                    Err(r) => return Some(r.to_string()),
                }
            }
            Click::DeleteRoute => {
                let route = tt?.route?;
                let cmd = SimCommand::DeleteRoute { route };
                if let Err(r) = self.act_player(cmd, None) {
                    return Some(r.to_string());
                }
                self.window = Some(Window::Timetable(Timetable::new_route(None)));
            }
        }
        None
    }

    /// Opens a window, or closes it if it is the one open.
    pub(super) fn toggle_window(&mut self, kind: WindowKind) {
        if self.window.as_ref().map(Window::kind) == Some(kind) {
            self.window = None;
            return;
        }
        self.window = Some(match kind {
            WindowKind::Assets => Window::Assets { scroll: 0 },
            WindowKind::Timetable => {
                // Open on the selected bus's route, or the first route.
                let route = match self.selected {
                    Some(Selection::Vehicle(id)) => self.sim.vehicle(id).map(|v| v.line),
                    _ => None,
                }
                .or_else(|| {
                    self.sim
                        .routes
                        .iter()
                        .find(|r| r.owner == PLAYER)
                        .map(|r| r.id)
                });
                match route {
                    Some(id) => Window::Timetable(Timetable::open(&self.sim, id)),
                    None => Window::Timetable(Timetable::new_route(None)),
                }
            }
        });
    }

    /// The mouse wheel over a window's list; true if it scrolled it.
    pub(super) fn scroll_window(&mut self, l: &Layout, x: f32, y: f32, lines: f32) -> bool {
        let Some(sheet) = self.sheet(l) else {
            return false;
        };
        if !inside(sheet.rect, x, y) {
            return false;
        }
        let w = self.window.as_mut().expect("a sheet means a window");
        let s = w.scroll_mut();
        let steps = lines.abs().ceil() as usize * 3;
        *s = if lines > 0.0 {
            (*s).min(sheet.max_scroll).saturating_sub(steps)
        } else {
            (*s + steps).min(sheet.max_scroll)
        };
        true
    }
}

impl Game {
    pub(super) fn draw_window(&self, canvas: &mut Canvas, s: &Session, l: &Layout, alpha: u8) {
        let Some(sheet) = s.sheet(l) else { return };
        let hovered = match self.button_at(self.mouse.0, self.mouse.1) {
            Some(UiButton::Click(c)) => Some(c),
            _ => None,
        };
        sheet.draw(canvas, l, alpha, hovered);
    }
}

/// "3 BUSES" or "1 TRUCK", by the kind of stops.
fn vehicle_count(sim: &crate::sim::Sim, stops: &[StationId], n: usize) -> String {
    let truck = sim.stops_kind(stops) == Some(StationKind::Truck);
    let what = if truck { "TRUCK" } else { "BUS" };
    let plural = match (n, truck) {
        (1, _) => "",
        (_, false) => "ES",
        (_, true) => "S",
    };
    format!("{n} {what}{plural}")
}

/// What a vehicle is doing, in a few words.
pub(super) fn vehicle_status(sim: &crate::sim::Sim, v: &crate::sim::vehicles::Vehicle) -> String {
    use crate::sim::vehicles::State;
    let stop = sim
        .station(v.target())
        .map_or("?".to_string(), |s| s.name.clone());
    match v.state {
        State::Driving => format!("TO {stop}"),
        State::Loading(_) => format!("AT {stop}"),
        State::Lost(_) => format!("NO ROAD TO {stop}"),
    }
}

/// The window open over the middle of the screen.
pub(super) const WINDOW: PanelDef = PanelDef {
    draw: |g, c, s, l, x| {
        if !x.preview {
            g.draw_window(c, s, l, x.alpha);
        }
    },
    redraw_key: |_, s, h| {
        s.window.hash(h);
        if s.window.is_some() {
            (s.sim.version, s.sim.day(), s.sim.company(PLAYER).money).hash(h);
        }
    },
    covers: |_, s, l, x, y| s.window.is_some() && inside(l.window_rect(), x, y),
};
