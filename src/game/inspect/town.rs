//! A town in the inspector.

use super::*;
use crate::sim::towns::TownId;

pub(super) fn rows(s: &Session, id: TownId) -> Option<Inspector> {
    let sim = &s.sim;
    let t = sim.towns.get(id as usize)?;
    let houses = sim.houses.iter().filter(|h| h.town == id).count();
    let stops = sim.stations.iter().filter(|s| s.town == Some(id)).count();
    Some(Inspector {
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
    })
}
