//! A stop in the inspector: who it serves, what waits there, and buttons to
//! start a route from it or remove it.

use super::*;
use crate::sim::command::Command as SimCommand;
use crate::sim::industry::Cargo;
use crate::sim::stations::StationId;

pub(super) fn rows(s: &Session, id: StationId) -> Option<Inspector> {
    let sim = &s.sim;
    let st = sim.station(id)?;
    let spec = calls_at(st.kind).spec();
    let last = st
        .last_pickup
        .map(|d| days_ago(sim.day(), d))
        .unwrap_or_else(|| "NEVER".into());
    let calling = (
        format!("{} CALLING", spec.plural),
        sim.vehicles_calling_at(id).to_string(),
    );
    let last = (format!("LAST {}", spec.name), last);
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
    let rows = if st.is_rail() {
        // Passengers and cargo both; the platforms say how long a train fits.
        let mut rows = vec![
            ("OWNER".into(), sim.company(st.owner).name.clone()),
            ("PLATFORMS".into(), st.platforms.len().to_string()),
        ];
        for (i, p) in st.platforms.iter().enumerate() {
            rows.push((
                format!("  PLATFORM {}", i + 1),
                format!(
                    "{} TILES, {} M",
                    p.len,
                    sim.scale.metres(p.len as f32).round()
                ),
            ));
        }
        rows.extend([
            ("GETS".into(), list(&|c| sim.supplies_cargo(st.tile, c))),
            ("TAKES".into(), list(&|c| sim.accepts_cargo(st.tile, c))),
            ("RATING".into(), format!("{}%", st.rating)),
            (
                "COVERS".into(),
                format!("{} PEOPLE", sim.station_population(st)),
            ),
            ("WAITING".into(), st.waiting.to_string()),
        ]);
        for c in Cargo::ALL {
            let n = st.cargo[c.index()];
            if n > 0 {
                rows.push((format!("{} WAITING", c.name()), format!("{n} T")));
            }
        }
        rows.extend([
            calling,
            last,
            (
                "BOARDED LAST MONTH".into(),
                st.boarded_last_month.to_string(),
            ),
            (
                "ARRIVED LAST MONTH".into(),
                st.delivered_last_month.to_string(),
            ),
        ]);
        rows
    } else if st.kind.gathers_cargo() {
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
        rows.extend([
            calling,
            last,
            (
                "LOADED LAST MONTH".into(),
                format!("{} T", st.boarded_last_month),
            ),
            (
                "DELIVERED LAST MONTH".into(),
                format!("{} T", st.delivered_last_month),
            ),
        ]);
        rows
    } else {
        vec![
            ("OWNER".into(), sim.company(st.owner).name.clone()),
            ("WAITING".into(), st.waiting.to_string()),
            ("RATING".into(), format!("{}%", st.rating)),
            (
                "COVERS".into(),
                format!("{} PEOPLE", sim.catchment_population(st.tile)),
            ),
            calling,
            last,
            (
                "BOARDED LAST MONTH".into(),
                st.boarded_last_month.to_string(),
            ),
            (
                "ARRIVED LAST MONTH".into(),
                st.delivered_last_month.to_string(),
            ),
        ]
    };
    Some(Inspector {
        title: st.name.clone(),
        rows,
        actions: if st.owner == PLAYER {
            vec![Action::StartRoute, Action::RemoveStop]
        } else {
            vec![]
        },
    })
}

pub(super) fn act(s: &mut Session, id: StationId, a: Action) -> Option<String> {
    match a {
        Action::StartRoute => {
            s.window = Some(Window::Timetable(Timetable::new_route(Some(id))));
            None
        }
        Action::RemoveStop => {
            let cmd = SimCommand::RemoveStation { station: id };
            match s.act_player(cmd, None) {
                Ok(_) => {
                    s.selected = None;
                    None
                }
                Err(r) => Some(r.to_string()),
            }
        }
        _ => None,
    }
}
