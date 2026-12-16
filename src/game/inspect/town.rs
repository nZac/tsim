//! A town in the inspector: its people and jobs, its buildings by zone and
//! tier, how it is growing and what it wants, and what its council thinks of
//! the player (and of each rival).

use super::*;
use crate::sim::authority::{Attitude, FINE_FREE, PERMIT_BUILD, PERMIT_DEMOLISH, Rating};
use crate::sim::company::PLAYER;
use crate::sim::towns::{TownId, Zone};

pub(super) fn rows(s: &Session, id: TownId) -> Option<Inspector> {
    let sim = &s.sim;
    let t = sim.towns.get(id as usize)?;
    let stats = sim.town_stats(id);
    let stops = sim.stations.iter().filter(|s| s.town == Some(id)).count();
    let change = t.population as i64 - t.population_before as i64;
    let mut rows: Vec<(String, String)> = vec![
        ("TOWN".into(), String::new()),
        ("POPULATION".into(), t.population.to_string()),
        ("JOBS".into(), stats.total_jobs().to_string()),
        ("GROWTH LAST MONTH".into(), format!("{change:+}")),
    ];
    for z in Zone::ALL {
        let lots = stats.lots[z as usize];
        if lots == 0 {
            continue;
        }
        rows.push((z.label().into(), format!("{lots} LOTS")));
        for (k, (name, _)) in z.tiers().iter().enumerate() {
            let n = stats.tiers[z as usize][k];
            if n > 0 {
                rows.push((format!("  {name}"), n.to_string()));
            }
        }
    }
    rows.push(("WANTS MORE".into(), stats.most_wanted().label().into()));
    rows.push((
        "FOOD AND GOODS".into(),
        format!(
            "{} OF {} T A MONTH",
            t.supplied_last_month,
            stats.freight_wanted()
        ),
    ));
    rows.push(("STOPS".into(), stops.to_string()));
    rows.push((
        "BOARDED LAST MONTH".into(),
        t.boarded_last_month.to_string(),
    ));
    let me = sim.rating(id, PLAYER);
    rows.push(("YOUR RATING".into(), rating(me)));
    rows.push(("COUNCIL".into(), attitude(me).into()));
    for c in sim
        .companies
        .iter()
        .filter(|c| c.id != PLAYER && !c.bankrupt)
    {
        rows.push((c.name.clone(), rating(sim.rating(id, c.id))));
    }
    Some(Inspector {
        title: t.name.clone(),
        rows,
        actions: vec![],
    })
}

/// "620 GOOD".
fn rating(r: Rating) -> String {
    format!("{r} {}", Attitude::of(r).label())
}

/// What the council will let a company with rating `r` do.
fn attitude(r: Rating) -> &'static str {
    if r < PERMIT_BUILD {
        "REFUSES ALL BUILDING"
    } else if r < PERMIT_DEMOLISH {
        "REFUSES DEMOLITION"
    } else if r < FINE_FREE {
        "FINES DEMOLITION"
    } else {
        "WELCOMES YOU"
    }
}
