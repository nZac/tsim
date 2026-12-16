//! Rail station: drag along your own straight track to lay a platform, the
//! squares around it show who it would serve. A run parallel to and near one
//! of your stations adds a platform to it instead of making a new station.
//! (Take a station away with the bulldozer.)

use super::*;
use crate::sim::stations::{Platform, PlatformSpec, StationId};

pub(super) const TOOL: ToolDef = ToolDef {
    tool: Tool::RailStation,
    group: Group::Rail,
    name: "RAIL STATION",
    icon: Icon::Train,
    hint: "DRAG ALONG YOUR STRAIGHT TRACK FOR A PLATFORM. PARALLEL RUNS JOIN",
    preview,
    press: None,
    release,
    enter: None,
    ghost: None,
};

/// The straight run from `a` towards `b`, along the longer way.
fn run(a: Tile, b: Tile) -> (Tile, Tile) {
    if a.0.abs_diff(b.0) >= a.1.abs_diff(b.1) {
        (a, (b.0, a.1))
    } else {
        (a, (a.0, b.1))
    }
}

/// The command for a drag: it joins the first of the player's stations it fits.
fn command(s: &Session, a: Tile, b: Tile) -> SimCommand {
    let (from, to) = run(a, b);
    let runs = vec![PlatformSpec { from, to }];
    let join = |id: Option<StationId>| SimCommand::BuildRailStation {
        runs: runs.clone(),
        station: id,
    };
    let joined = s
        .sim
        .stations
        .iter()
        .filter(|st| st.is_rail() && st.owner == PLAYER)
        .map(|st| join(Some(st.id)))
        .find(|c| s.sim.quote(&s.world, PLAYER, c).is_ok());
    joined.unwrap_or_else(|| join(None))
}

fn preview(s: &Session, hover: Tile) -> Option<Preview> {
    let start = s.tools.pressed.unwrap_or(hover);
    let (from, to) = run(start, hover);
    let Some(p) = Platform::between(from, to) else {
        let ok = s.sim.rail.straight(hover).is_some() && s.sim.rail.owner(hover) == Some(PLAYER);
        return Some(Preview {
            tiles: vec![(hover, if ok { OK_TINT } else { BAD_TINT })],
            title: "DRAG ALONG STRAIGHT TRACK".to_string(),
            detail: String::new(),
            ok,
        });
    };
    let cmd = command(s, from, to);
    let (detail, ok) = quote_line(s, &cmd);
    let platforms = [p];
    let mut tiles: Vec<(Tile, u32)> = s
        .sim
        .platforms_catchment(&platforms)
        .into_iter()
        .filter(|&t| !p.contains(t))
        .map(|t| {
            let tint = if s.sim.house_at(t).is_some() {
                COVERED_TINT
            } else {
                CATCHMENT_TINT
            };
            (t, tint)
        })
        .collect();
    for t in p.tiles() {
        let good = s.sim.rail.straight(t).is_some() && s.sim.rail.owner(t) == Some(PLAYER);
        tiles.push((t, if good && ok { OK_TINT } else { BAD_TINT }));
    }
    let people = s.sim.platforms_population(&platforms);
    let what = match &cmd {
        SimCommand::BuildRailStation {
            station: Some(id), ..
        } => format!(
            "PLATFORM FOR {}",
            s.sim.station(*id).map_or("", |st| &st.name)
        ),
        _ if s.sim.rail.get(from).is_some_and(|k| k.kind.elevated()) => {
            "MONORAIL STATION".to_string()
        }
        _ => "RAIL STATION".to_string(),
    };
    Some(Preview {
        tiles,
        title: format!("{what}  {} TILES, COVERS {people} PEOPLE", p.len),
        detail,
        ok,
    })
}

fn release(s: &mut Session, pressed: Tile, t: Tile) -> Option<String> {
    if pressed == t {
        return Some("DRAG ALONG YOUR STRAIGHT TRACK".to_string());
    }
    let cmd = command(s, pressed, t);
    report(s.act_player(cmd, s.hover))
}
