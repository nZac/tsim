//! The inspector: details of the selected town, stop or bus, and buttons to act
//! on it.

use super::input::inside;
use super::*;
use crate::sim::command::Command as SimCommand;
use crate::sim::industry::Cargo;
use crate::sim::routes::RouteSpec;
use crate::sim::stations::StationKind;

/// A button in the inspector.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Action {
    /// Keep the camera on this bus.
    Follow,
    /// Another bus on the same route.
    CloneBus,
    SellBus,
    /// Start a new route from this stop in the timetable.
    StartRoute,
    /// Open the bus's route in the timetable.
    Timetable,
    RemoveStop,
}

impl Action {
    fn label(self, following: bool) -> &'static str {
        match self {
            Action::Follow if following => "UNFOLLOW",
            Action::Follow => "FOLLOW",
            Action::CloneBus => "ADD ONE [N]",
            Action::SellBus => "SELL [DEL]",
            Action::StartRoute => "NEW ROUTE",
            Action::Timetable => "ROUTE [T]",
            Action::RemoveStop => "REMOVE [DEL]",
        }
    }
}

pub(super) struct Inspector {
    pub(super) title: String,
    pub(super) rows: Vec<(String, String)>,
    pub(super) actions: Vec<Action>,
}

fn days_ago(today: u64, day: u64) -> String {
    match today.saturating_sub(day) {
        0 => "TODAY".into(),
        1 => "YESTERDAY".into(),
        n => format!("{n} DAYS AGO"),
    }
}

impl Session {
    /// What the inspector shows for the selection, if it still exists.
    pub(super) fn inspector(&self) -> Option<Inspector> {
        let sim = &self.sim;
        Some(match self.selected? {
            Selection::Town(id) => {
                let t = sim.towns.get(id as usize)?;
                let houses = sim.houses.iter().filter(|h| h.town == id).count();
                let stops = sim.stations.iter().filter(|s| s.town == Some(id)).count();
                Inspector {
                    title: t.name.clone(),
                    rows: vec![
                        ("TOWN".into(), String::new()),
                        ("POPULATION".into(), t.population.to_string()),
                        ("HOUSES".into(), houses.to_string()),
                        ("BUS STOPS".into(), stops.to_string()),
                        ("BOARDED THIS MONTH".into(), t.boarded_month.to_string()),
                        (
                            "BOARDED LAST MONTH".into(),
                            t.boarded_last_month.to_string(),
                        ),
                    ],
                    actions: vec![],
                }
            }
            Selection::Industry(id) => {
                let ind = sim.industry(id)?;
                let mut rows = vec![(ind.kind.name().to_string(), String::new())];
                if let Some(c) = ind.kind.produces() {
                    rows.push(("PRODUCES".into(), c.name().into()));
                    rows.push((
                        "LAST MONTH".into(),
                        format!("{} T", ind.produced_last_month),
                    ));
                    let pct = (ind.transported_last_month * 100)
                        .checked_div(ind.produced_last_month)
                        .unwrap_or(0);
                    rows.push(("TRANSPORTED".into(), format!("{pct}%")));
                }
                let accepts = ind.kind.accepts();
                if !accepts.is_empty() {
                    let names: Vec<_> = accepts.iter().map(|c| c.name()).collect();
                    rows.push(("ACCEPTS".into(), names.join(", ")));
                    rows.push((
                        "RECEIVED LAST MONTH".into(),
                        format!("{} T", ind.received_last_month),
                    ));
                }
                if ind.stock > 0 {
                    rows.push(("WAITING TO PROCESS".into(), format!("{} T", ind.stock)));
                }
                rows.push(("HINT".into(), "A TRUCK STOP WITHIN 3 TILES".into()));
                Inspector {
                    title: ind.name.clone(),
                    rows,
                    actions: vec![],
                }
            }
            Selection::Station(id) => {
                let st = sim.station(id)?;
                let mine = st.owner == PLAYER;
                let last = st
                    .last_pickup
                    .map(|d| days_ago(sim.day(), d))
                    .unwrap_or_else(|| "NEVER".into());
                if st.kind == StationKind::Truck {
                    let list = |f: &dyn Fn(Cargo) -> bool| {
                        let v: Vec<_> = Cargo::ALL
                            .into_iter()
                            .filter(|&c| f(c))
                            .map(|c| c.name())
                            .collect();
                        if v.is_empty() {
                            "NOTHING".to_string()
                        } else {
                            v.join(", ")
                        }
                    };
                    let mut rows = vec![
                        ("TRUCK STOP".into(), sim.company(st.owner).name.clone()),
                        ("GETS".into(), list(&|c| sim.supplies_cargo(st.tile, c))),
                        ("TAKES".into(), list(&|c| sim.accepts_cargo(st.tile, c))),
                        ("RATING".into(), format!("{}%", st.rating)),
                    ];
                    for c in Cargo::ALL {
                        let n = st.cargo[c.index()];
                        if n > 0 {
                            rows.push((format!("{} WAITING", c.name()), format!("{n} T")));
                        }
                    }
                    rows.push((
                        "TRUCKS CALLING".into(),
                        sim.vehicles_calling_at(id).to_string(),
                    ));
                    rows.push(("LAST TRUCK".into(), last));
                    rows.push((
                        "LOADED LAST MONTH".into(),
                        format!("{} T", st.boarded_last_month),
                    ));
                    rows.push((
                        "DELIVERED LAST MONTH".into(),
                        format!("{} T", st.delivered_last_month),
                    ));
                    return Some(Inspector {
                        title: st.name.clone(),
                        rows,
                        actions: if mine {
                            vec![Action::StartRoute, Action::RemoveStop]
                        } else {
                            vec![]
                        },
                    });
                }
                Inspector {
                    title: st.name.clone(),
                    rows: vec![
                        ("OWNER".into(), sim.company(st.owner).name.clone()),
                        ("WAITING".into(), st.waiting.to_string()),
                        ("RATING".into(), format!("{}%", st.rating)),
                        (
                            "COVERS".into(),
                            format!("{} PEOPLE", sim.catchment_population(st.tile)),
                        ),
                        (
                            "BUSES CALLING".into(),
                            sim.vehicles_calling_at(id).to_string(),
                        ),
                        ("LAST BUS".into(), last),
                        (
                            "BOARDED LAST MONTH".into(),
                            st.boarded_last_month.to_string(),
                        ),
                        (
                            "ARRIVED LAST MONTH".into(),
                            st.delivered_last_month.to_string(),
                        ),
                    ],
                    actions: if mine {
                        vec![Action::StartRoute, Action::RemoveStop]
                    } else {
                        vec![]
                    },
                }
            }
            Selection::Vehicle(id) => {
                let v = sim.vehicle(id)?;
                let mine = v.owner == PLAYER;
                let stop_name = |sid| {
                    sim.station(sid)
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| "?".into())
                };
                let status = vehicle_status(sim, v);
                let mut rows = vec![
                    ("OWNER".into(), sim.company(v.owner).name.clone()),
                    ("STATUS".into(), status),
                    match v.freight {
                        Some(c) => (
                            c.name().to_string(),
                            format!("{} / {} T", v.passengers(), v.capacity),
                        ),
                        None => (
                            "PASSENGERS".into(),
                            format!("{} / {}", v.passengers(), v.capacity),
                        ),
                    },
                    ("PROFIT THIS YEAR".into(), fmt_money(v.profit_this_year)),
                    ("PROFIT LAST YEAR".into(), fmt_money(v.profit_last_year)),
                    ("BOUGHT".into(), days_ago(sim.day(), v.bought_day)),
                ];
                let route_name = sim.route(v.line).map(|r| r.name()).unwrap_or_default();
                for (i, &sid) in v.route.iter().enumerate() {
                    let mark = if i == v.next % v.route.len() { ">" } else { "" };
                    rows.push((
                        if i == 0 {
                            route_name.clone()
                        } else {
                            String::new()
                        },
                        format!("{mark} {}", stop_name(sid)),
                    ));
                }
                Inspector {
                    title: format!("{} ({})", v.name, sim.company(v.owner).name),
                    rows,
                    actions: if mine {
                        vec![
                            Action::Follow,
                            Action::Timetable,
                            Action::CloneBus,
                            Action::SellBus,
                        ]
                    } else {
                        vec![Action::Follow]
                    },
                }
            }
        })
    }

    /// Carries out an inspector button; returns a message for the status line.
    pub(super) fn do_action(&mut self, a: Action) -> Option<String> {
        match (a, self.selected?) {
            (Action::Follow, Selection::Vehicle(id)) => {
                self.follow = if self.follow == Some(id) {
                    None
                } else {
                    Some(id)
                };
                None
            }
            (Action::CloneBus, Selection::Vehicle(id)) => {
                let v = self.sim.vehicle(id)?;
                let route = v.line;
                let at = self.sim.station(v.route[0]).map(|s| s.tile);
                let cmd = match v.freight {
                    Some(cargo) => SimCommand::BuyTruck {
                        route: RouteSpec::Id(route),
                        cargo,
                    },
                    None => SimCommand::BuyBus {
                        route: RouteSpec::Id(route),
                    },
                };
                match self.act_player(cmd, at) {
                    Ok(_) => {
                        let new = self.sim.vehicles.last().map(|v| v.id);
                        self.selected = new.map(Selection::Vehicle);
                        None
                    }
                    Err(r) => Some(r.to_string()),
                }
            }
            (Action::SellBus, Selection::Vehicle(id)) => {
                let at = self.sim.vehicle(id).map(|v| self.sim.vehicle_tile(v));
                match self.act_player(SimCommand::SellBus { vehicle: id }, at) {
                    Ok(_) => {
                        self.selected = None;
                        None
                    }
                    Err(r) => Some(r.to_string()),
                }
            }
            (Action::StartRoute, Selection::Station(id)) => {
                self.window = Some(Window::Timetable(Timetable::new_route(Some(id))));
                None
            }
            (Action::Timetable, Selection::Vehicle(id)) => {
                let line = self.sim.vehicle(id)?.line;
                self.window = Some(Window::Timetable(Timetable::open(&self.sim, line)));
                None
            }
            (Action::RemoveStop, Selection::Station(id)) => {
                let cmd = SimCommand::RemoveStation { station: id };
                match self.act_player(cmd, None) {
                    Ok(_) => {
                        self.selected = None;
                        None
                    }
                    Err(r) => Some(r.to_string()),
                }
            }
            _ => None,
        }
    }
}

impl Game {
    /// The inspector's rectangle, if it is showing.
    pub(super) fn inspector_panel(&self, s: &Session, l: &Layout) -> Option<Rect> {
        let i = s.inspector()?;
        Some(l.inspector_rect(s.panels.debug, i.rows.len(), !i.actions.is_empty()))
    }

    /// The inspector button under a point.
    pub(super) fn action_at(&self, s: &Session, l: &Layout, x: f32, y: f32) -> Option<Action> {
        let i = s.inspector()?;
        let panel = l.inspector_rect(s.panels.debug, i.rows.len(), !i.actions.is_empty());
        let n = i.actions.len();
        i.actions
            .iter()
            .enumerate()
            .find(|&(k, _)| inside(l.action_rect(panel, k, n), x, y))
            .map(|(_, &a)| a)
    }

    pub(super) fn draw_inspector(&self, canvas: &mut Canvas, s: &Session, l: &Layout, alpha: u8) {
        let Some(i) = s.inspector() else { return };
        let panel_r = l.inspector_rect(s.panels.debug, i.rows.len(), !i.actions.is_empty());
        let (x, y, w, h) = panel_r;
        panel(canvas, l, panel_r, alpha);
        let pad = l.t(8);
        canvas.text_f(x + pad, y + l.t(9), &i.title, l.text * 1.1, ACCENT);
        let hint = "ESC";
        let hw = font::text_width(hint, l.text * 0.8) as i32;
        canvas.text_f(x + w - pad - hw, y + l.t(10), hint, l.text * 0.8, DIM);
        let mut ry = y + l.t(28);
        for (label, value) in &i.rows {
            canvas.text_f(x + pad, ry, label, l.text, DIM);
            let vw = font::text_width(value, l.text) as i32;
            let color = if value.starts_with('-') || value.starts_with("NO ROAD") {
                NEGATIVE
            } else if value.starts_with('>') {
                ACCENT
            } else {
                TEXT
            };
            canvas.text_f(x + w - pad - vw, ry, value, l.text, color);
            ry += l.t(13);
        }
        let hovered = self.action_at(s, l, self.mouse.0, self.mouse.1);
        let n = i.actions.len();
        for (k, &a) in i.actions.iter().enumerate() {
            let (bx, by, bw, bh) = l.action_rect(panel_r, k, n);
            let on = a == Action::Follow
                && s.selected.is_some_and(|sel| match sel {
                    Selection::Vehicle(id) => s.follow == Some(id),
                    _ => false,
                });
            let bg = if on {
                shade(ACCENT, 0.45)
            } else if hovered == Some(a) {
                shade(BACKGROUND, 2.8)
            } else {
                shade(BACKGROUND, 1.9)
            };
            canvas.fill_rect(bx, by, bw, bh, bg);
            let label = a.label(on);
            let tw = font::text_width(label, l.text * 0.9) as i32;
            let ty = by + (bh - font::cap_height(l.text * 0.9)) / 2;
            let ink = if a == Action::SellBus || a == Action::RemoveStop {
                NEGATIVE
            } else {
                TEXT
            };
            canvas.text_f(bx + (bw - tw) / 2, ty, label, l.text * 0.9, ink);
            let _ = h;
        }
    }
}

/// Details of the selection, and buttons to act on it.
pub(super) const INSPECTOR: PanelDef = PanelDef {
    draw: |g, c, s, l, x| {
        if !x.preview {
            g.draw_inspector(c, s, l, x.alpha);
        }
    },
    redraw_key: |_, s, h| {
        (s.selected, s.follow, s.panels.debug).hash(h);
        if s.selected.is_some() {
            (s.sim.version, s.sim.day()).hash(h);
        }
        if let Some(Selection::Vehicle(id)) = s.selected
            && let Some(v) = s.sim.vehicle(id)
        {
            (
                v.passengers(),
                v.next,
                format!("{:?}", v.state).len(),
                v.profit_this_year,
            )
                .hash(h);
        }
    },
    covers: |g, s, l, x, y| g.inspector_panel(s, l).is_some_and(|r| inside(r, x, y)),
};
