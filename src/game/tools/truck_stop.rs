//! Truck stop: click a straight road near industry to build a stop that loads
//! and delivers cargo.

use super::*;
use crate::sim::industry::Cargo;

pub(super) const TOOL: ToolDef = ToolDef {
    tool: Tool::TruckStop,
    group: Group::Road,
    name: "TRUCK STOP",
    icon: Icon::Package,
    hint: "CLICK A STRAIGHT ROAD NEAR INDUSTRY. IT LOADS AND DELIVERS CARGO",
    preview,
    press: None,
    release,
    enter: None,
    ghost: None,
};

fn preview(s: &Session, hover: Tile) -> Option<Preview> {
    let cmd = SimCommand::BuildTruckStop { tile: hover };
    let (tiles, detail, ok) =
        catchment_preview(s, hover, &|t| s.sim.industry_at(t).is_some(), &cmd);
    let list = |f: &dyn Fn(Cargo) -> bool| {
        let names: Vec<_> = Cargo::ALL
            .into_iter()
            .filter(|&c| f(c))
            .map(|c| c.name())
            .collect();
        if names.is_empty() {
            "NOTHING".to_string()
        } else {
            names.join(", ")
        }
    };
    let gets = list(&|c| s.sim.supplies_cargo(hover, c));
    let takes = list(&|c| s.sim.accepts_cargo(hover, c));
    Some(Preview {
        tiles,
        title: format!("TRUCK STOP  GETS {gets}  TAKES {takes}"),
        detail,
        ok,
    })
}

fn release(s: &mut Session, _pressed: Tile, t: Tile) -> Option<String> {
    report(s.act_player(SimCommand::BuildTruckStop { tile: t }, s.hover))
}
