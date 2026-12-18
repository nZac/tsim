//! A vehicle in the inspector: its load, profit and route (with each stop's
//! orders), and buttons to follow, open its route, move it to another route,
//! add another like it, or sell it.

use super::*;
use crate::sim::command::Command as SimCommand;
use crate::sim::rail::CarKind;
use crate::sim::routes::RouteSpec;
use crate::sim::vehicles::{Carries, VehicleId};

pub(super) fn rows(s: &Session, id: VehicleId) -> Option<Inspector> {
    let sim = &s.sim;
    let v = sim.vehicle(id)?;
    let stop_name = |sid| {
        sim.station(sid)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "?".into())
    };
    let view = sim.train_view(v);
    let mut rows = vec![
        ("OWNER".into(), sim.company(v.owner).name.clone()),
        ("STATUS".into(), vehicle_status(sim, v)),
        (
            "MODEL".into(),
            format!("{} (RELIABILITY {})", v.make().name, v.make().reliability),
        ),
    ];
    match &view {
        // A train: speed, size and each car's load.
        Some(t) => {
            rows.push((
                "SPEED".into(),
                format!("{:.0} / {:.0} KM/H", t.speed_kmh, t.top_speed_kmh),
            ));
            rows.push((
                "LENGTH".into(),
                format!("{:.0} M, {} CARS", t.length_m, t.cars.len()),
            ));
            for (i, c) in t.cars.iter().enumerate() {
                let (what, unit) = match c.kind {
                    CarKind::Coach => ("COACH".to_string(), ""),
                    CarKind::Wagon(cargo) => (format!("{} WAGON", cargo.name()), " T"),
                    CarKind::Monorail => ("MONORAIL CAR".to_string(), ""),
                    CarKind::Tram => ("TRAM".to_string(), ""),
                };
                rows.push((
                    format!("  {} {what}", i + 1),
                    format!("{} / {}{unit}", c.carried, c.capacity),
                ));
            }
        }
        None => rows.push(match v.carries() {
            Carries::Cargo(c) => (
                c.name().to_string(),
                format!("{} / {} T", v.passengers(), v.capacity),
            ),
            Carries::Passengers => (
                "PASSENGERS".into(),
                format!("{} / {}", v.passengers(), v.capacity),
            ),
        }),
    }
    rows.extend([
        ("PROFIT THIS YEAR".into(), fmt_money(v.profit_this_year)),
        ("PROFIT LAST YEAR".into(), fmt_money(v.profit_last_year)),
        ("BOUGHT".into(), days_ago(sim.day(), v.bought_day)),
    ]);
    let route = sim.route(v.line);
    let route_name = route.map(|r| r.name()).unwrap_or_default();
    for (i, &sid) in v.route.iter().enumerate() {
        let mark = if i == v.next % v.route.len() { ">" } else { "" };
        // "Load until full" at this stop (if the route still matches).
        let full = route
            .filter(|r| r.stops.get(i) == Some(&sid))
            .is_some_and(|r| r.order(i).wait_full);
        rows.push((
            if i == 0 {
                route_name.clone()
            } else {
                String::new()
            },
            format!(
                "{mark} {}{}",
                stop_name(sid),
                if full { " (FULL LOAD)" } else { "" }
            ),
        ));
    }
    Some(Inspector {
        title: format!("{} ({})", v.name, sim.company(v.owner).name),
        rows,
        actions: if v.owner == PLAYER {
            vec![
                Action::Follow,
                Action::Timetable,
                Action::CloneBus,
                Action::MoveRoute,
                Action::SellBus,
            ]
        } else {
            vec![Action::Follow]
        },
    })
}

pub(super) fn act(s: &mut Session, id: VehicleId, a: Action) -> Option<String> {
    match a {
        Action::Follow => {
            s.follow = if s.follow == Some(id) { None } else { Some(id) };
            None
        }
        Action::CloneBus => {
            let v = s.sim.vehicle(id)?;
            let route = RouteSpec::Id(v.line);
            let at = s.sim.station(v.route[0]).map(|s| s.tile);
            let cmd = match &v.train {
                Some(t) if t.is_tram() => SimCommand::BuyTram { route },
                Some(t) => SimCommand::BuyTrain {
                    route,
                    cars: t.cars.iter().map(|c| c.kind).collect(),
                },
                None => match v.carries() {
                    Carries::Cargo(cargo) => SimCommand::BuyTruck { route, cargo },
                    Carries::Passengers => SimCommand::BuyBus { route },
                },
            };
            match s.act_player(cmd, at) {
                Ok(_) => {
                    let new = s.sim.vehicles.last().map(|v| v.id);
                    s.selected = new.map(Selection::Vehicle);
                    None
                }
                Err(r) => Some(r.to_string()),
            }
        }
        Action::SellBus => {
            let at = s.sim.vehicle(id).map(|v| s.sim.vehicle_tile(v));
            match s.act_player(SimCommand::SellBus { vehicle: id }, at) {
                Ok(_) => {
                    s.selected = None;
                    None
                }
                Err(r) => Some(r.to_string()),
            }
        }
        Action::MoveRoute => {
            s.window = Some(pick_route(id));
            None
        }
        Action::Timetable => {
            let line = s.sim.vehicle(id)?.line;
            s.window = Some(Window::Timetable(Timetable::open(&s.sim, line)));
            None
        }
        _ => None,
    }
}
