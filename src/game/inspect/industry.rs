//! An industry in the inspector.

use super::*;
use crate::sim::industry::IndustryId;

pub(super) fn rows(s: &Session, id: IndustryId) -> Option<Inspector> {
    let ind = s.sim.industry(id)?;
    let report = s.sim.industry_row(PLAYER, ind);
    let mut rows = vec![(ind.kind.name().to_string(), String::new())];
    rows.push(("STATUS".into(), report.status.label().into()));
    if let Some(c) = ind.kind.produces() {
        rows.push(("PRODUCES".into(), c.name().into()));
        rows.push(("THIS MONTH".into(), format!("{} T", ind.produced_month)));
        rows.push((
            "LAST MONTH".into(),
            format!("{} T", ind.produced_last_month),
        ));
        rows.push((
            "TRANSPORTED".into(),
            format!("{}%", report.transported_percent()),
        ));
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
    if report.stops.is_empty() {
        rows.push(("YOUR STOPS".into(), "NONE".into()));
        rows.push(("HINT".into(), "A TRUCK STOP WITHIN 3 TILES".into()));
    } else {
        let names: Vec<_> = report
            .stops
            .iter()
            .map(|&st| s.sim.station(st).map_or("?", |x| x.name.as_str()))
            .collect();
        rows.push(("YOUR STOPS".into(), names.join(", ")));
        if ind.kind.produces().is_some() {
            rows.push((
                "CARRIED BY".into(),
                format!(
                    "{} ROUTES, {} VEHICLES",
                    report.routes_out.len(),
                    report.vehicles_out.len()
                ),
            ));
        }
        if !accepts.is_empty() {
            rows.push((
                "DELIVERED BY".into(),
                format!(
                    "{} ROUTES, {} VEHICLES",
                    report.routes_in.len(),
                    report.vehicles_in.len()
                ),
            ));
        }
    }
    Some(Inspector {
        title: ind.name.clone(),
        rows,
        actions: vec![],
    })
}
