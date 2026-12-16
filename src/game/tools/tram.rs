//! Tram track: click one road tile, then another, and track is laid along the
//! road between them (the shortest way over the roads). Each segment starts
//! where the last ended until a right-click (or a second click on the end)
//! finishes the chain, as with roads and rail.

use super::*;
use crate::sim::rail::TrackKind;
use crate::sim::vehicles::find_path;

pub(super) const TOOL: ToolDef = ToolDef {
    tool: Tool::Tram,
    group: Group::Rail,
    name: "BUILD TRAM TRACK",
    icon: Icon::Track,
    hint: "CLICK ONE ROAD TILE THEN ANOTHER. RIGHT-CLICK ENDS",
    preview,
    press: Some(press),
    release,
    enter: None,
    ghost: Some(ghost),
};

fn build(path: Vec<Tile>) -> SimCommand {
    SimCommand::BuildTrack {
        path,
        kind: TrackKind::Tram,
    }
}

/// The track a click on `hover` would lay: the road path from the anchor, or
/// just the tile if there is no way (so the preview can say why).
fn path(s: &Session, hover: Tile) -> Vec<Tile> {
    let start = s.tools.anchor.unwrap_or(hover);
    if start == hover {
        return vec![hover];
    }
    find_path(&s.sim, start, hover).unwrap_or_else(|| vec![start, hover])
}

fn preview(s: &Session, hover: Tile) -> Option<Preview> {
    let path = path(s, hover);
    let tiles = path
        .iter()
        .map(|&t| {
            let tint = if s.sim.rail.owner(t) == Some(PLAYER)
                && s.sim.rail.kind(t) == Some(TrackKind::Tram)
            {
                REUSE_TINT
            } else if s.sim.roads.has(t) && !s.sim.rail.has(t) {
                OK_TINT
            } else {
                BAD_TINT
            };
            (t, tint)
        })
        .collect();
    if s.tools.anchor.is_none() || path.len() == 1 {
        let title = if s.tools.anchor.is_none() {
            "CLICK A ROAD TILE TO START TRAM TRACK"
        } else {
            "CLICK AGAIN TO FINISH"
        };
        let (detail, ok) = if s.sim.roads.has(hover) {
            (String::new(), true)
        } else {
            ("TRAM TRACK GOES ON ROADS".to_string(), false)
        };
        return Some(Preview {
            tiles,
            title: title.to_string(),
            detail,
            ok,
        });
    }
    let new = path.iter().filter(|&&t| !s.sim.rail.has(t)).count();
    let title = format!("TRAM TRACK  {} TILES ({new} NEW)", path.len());
    let (detail, ok) = quote_line(s, &build(path));
    Some(Preview {
        tiles,
        title,
        detail,
        ok,
    })
}

/// The track the preview would build, drawn from the (cached) preview's path.
fn ghost(s: &Session, _hover: Tile) -> MeshBuf {
    match s.preview() {
        Some(p) if p.ok && p.tiles.len() > 1 => {
            let path: Vec<Tile> = p.tiles.iter().map(|&(t, _)| t).collect();
            crate::render::models::tram::ghost(&s.world, &s.sim, &path)
        }
        _ => MeshBuf::default(),
    }
}

fn press(s: &mut Session, t: Tile) {
    s.tools.began_chain = s.tools.anchor.is_none();
    if s.tools.began_chain {
        s.tools.anchor = Some(t);
    }
}

fn release(s: &mut Session, _pressed: Tile, t: Tile) -> Option<String> {
    let a = s.tools.anchor?;
    if t == a {
        if !s.tools.began_chain {
            s.tools.anchor = None;
        }
        return None;
    }
    let r = s.act_player(build(path(s, t)), s.hover);
    if r.is_ok() {
        s.tools.anchor = Some(t);
    }
    report(r)
}
