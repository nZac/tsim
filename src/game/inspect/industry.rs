//! An industry in the inspector.

use super::*;
use crate::sim::industry::IndustryId;

pub(super) fn rows(s: &Session, id: IndustryId) -> Option<Inspector> {
    let ind = s.sim.industry(id)?;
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
    Some(Inspector {
        title: ind.name.clone(),
        rows,
        actions: vec![],
    })
}
