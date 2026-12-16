//! Bulldoze: click a stop or a house to knock it down, or drag along an L to
//! remove your track (if the L crosses any) or else your road.

use super::*;
use crate::sim::economy::{OPINION_LOW, demolish_opinion};
use crate::sim::roads::{Owner, l_path};

pub(super) const TOOL: ToolDef = ToolDef {
    tool: Tool::Bulldoze,
    group: Group::Bulldoze,
    name: "BULLDOZE",
    icon: Icon::Bulldoze,
    hint: "CLICK A STOP OR HOUSE, OR DRAG OVER YOUR ROADS OR TRACK",
    preview,
    press: None,
    release,
    enter: None,
    ghost: None,
};

fn preview(s: &Session, hover: Tile) -> Option<Preview> {
    let me = PLAYER;
    let clicking = s.tools.pressed.is_none_or(|p| p == hover);
    if clicking && let Some(st) = s.sim.station_at(hover) {
        let (detail, ok) = quote_line(s, &SimCommand::RemoveStation { station: st.id });
        let tint = if ok { DEMOLISH_TINT } else { BAD_TINT };
        return Some(Preview {
            tiles: vec![(hover, tint)],
            title: format!("REMOVE {}", st.name),
            detail,
            ok,
        });
    }
    if clicking && let Some(h) = s.sim.house_at(hover) {
        let (detail, ok) = quote_line(s, &SimCommand::DemolishHouse { tile: hover });
        let opinion = s.sim.company(me).opinion;
        let people = h.people().min(u16::MAX as u32) as u16;
        let after = opinion.saturating_sub(demolish_opinion(people));
        let detail = format!("{detail}  OPINION {opinion}% > {after}%");
        let tint = if ok { DEMOLISH_TINT } else { BAD_TINT };
        let town = &s.sim.towns[h.town as usize].name;
        return Some(Preview {
            tiles: vec![(hover, tint)],
            title: format!("DEMOLISH {} IN {town}  ({people} PEOPLE)", h.tier_name()),
            detail,
            ok: ok && after >= OPINION_LOW,
        });
    }
    let start = s.tools.pressed.unwrap_or(hover);
    let path = l_path(start, hover);
    if path.iter().any(|&t| s.sim.rail.owner(t) == Some(me)) {
        let tiles = path
            .iter()
            .map(|&t| match s.sim.rail.owner(t) {
                Some(id) if id == me => (t, DEMOLISH_TINT),
                _ => (t, NEUTRAL_TINT),
            })
            .collect();
        let (detail, ok) = quote_line(s, &SimCommand::RemoveTrack { tiles: path });
        return Some(Preview {
            tiles,
            title: "REMOVE TRACK".to_string(),
            detail,
            ok,
        });
    }
    let tiles = path
        .iter()
        .map(|&t| {
            let tint = match s.sim.roads.owner(t) {
                Some(Owner::Company(id)) if id == me => DEMOLISH_TINT,
                Some(_) => NEUTRAL_TINT,
                None => NEUTRAL_TINT,
            };
            (t, tint)
        })
        .collect();
    let (detail, ok) = quote_line(s, &SimCommand::RemoveRoad { tiles: path });
    Some(Preview {
        tiles,
        title: "REMOVE ROAD".to_string(),
        detail,
        ok,
    })
}

fn release(s: &mut Session, pressed: Tile, t: Tile) -> Option<String> {
    let cmd = match s.sim.station_at(t) {
        Some(st) if t == pressed => SimCommand::RemoveStation { station: st.id },
        _ if t == pressed && s.sim.house_at(t).is_some() => SimCommand::DemolishHouse { tile: t },
        _ => {
            let tiles = l_path(pressed, t);
            if tiles.iter().any(|&t| s.sim.rail.owner(t) == Some(PLAYER)) {
                SimCommand::RemoveTrack { tiles }
            } else {
                SimCommand::RemoveRoad { tiles }
            }
        }
    };
    report(s.act_player(cmd, s.hover))
}
