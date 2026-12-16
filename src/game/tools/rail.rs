//! Rail: drag, or click point to point, to lay track as one straight and one
//! diagonal run (whichever order fits the track it starts from), or, when
//! neither can be built, along a planned way around what is in the way. Each
//! segment starts where the last ended until a right-click (or a second
//! click on the end) finishes the chain, as with roads.

use super::*;
use crate::sim::rail::{TrackKind, track_lines};

pub(super) const TOOL: ToolDef = ToolDef {
    tool: Tool::Rail,
    group: Group::Rail,
    name: "BUILD TRACK",
    icon: Icon::Track,
    hint: "DRAG, OR CLICK POINT TO POINT. RIGHT-CLICK ENDS",
    preview,
    press: Some(press),
    release,
    enter: None,
    ghost: Some(ghost),
};

fn build(path: Vec<Tile>) -> SimCommand {
    SimCommand::BuildTrack {
        path,
        kind: TrackKind::Heavy,
    }
}

/// The track a click on `hover` would lay: the first line that can be
/// built, else a planned way round, else the first line (to show why not).
fn path(s: &Session, hover: Tile) -> Vec<Tile> {
    let start = s.tools.anchor.unwrap_or(hover);
    if start == hover {
        return vec![hover];
    }
    let lines = track_lines(start, hover);
    let ok = |p: &Vec<Tile>| s.sim.quote(&s.world, PLAYER, &build(p.clone())).is_ok();
    if let Some(p) = lines.iter().find(|p| ok(p)) {
        return p.clone();
    }
    s.sim
        .plan_track(&s.world, PLAYER, start, hover)
        .filter(ok)
        .unwrap_or_else(|| lines[0].clone())
}

fn preview(s: &Session, hover: Tile) -> Option<Preview> {
    let path = path(s, hover);
    let tiles = path
        .iter()
        .map(|&t| {
            let tint = if s.sim.rail.owner(t) == Some(PLAYER) {
                REUSE_TINT
            } else if s.sim.track_tile_cost(&s.world, PLAYER, t).is_ok() {
                OK_TINT
            } else {
                BAD_TINT
            };
            (t, tint)
        })
        .collect();
    if s.tools.anchor.is_none() || path.len() == 1 {
        let title = if s.tools.anchor.is_none() {
            "CLICK OR DRAG TO START TRACK"
        } else {
            "CLICK AGAIN TO FINISH"
        };
        let (detail, ok) = match s.sim.track_tile_cost(&s.world, PLAYER, hover) {
            Ok(_) => (String::new(), true),
            Err(r) => (r.to_string(), false),
        };
        return Some(Preview {
            tiles,
            title: title.to_string(),
            detail,
            ok,
        });
    }
    let new = path.iter().filter(|&&t| !s.sim.rail.has(t)).count();
    let title = format!("TRACK  {} TILES ({new} NEW)", path.len());
    let (detail, ok) = quote_line(s, &build(path));
    Some(Preview {
        tiles,
        title,
        detail,
        ok,
    })
}

/// The track the preview would build, drawn. Reads the (cached) preview, whose
/// tiles are the path in order, rather than planning again every frame.
fn ghost(s: &Session, _hover: Tile) -> MeshBuf {
    match s.preview() {
        Some(p) if p.ok && p.tiles.len() > 1 => {
            let path: Vec<Tile> = p.tiles.iter().map(|&(t, _)| t).collect();
            crate::render::models::rail::ghost(&s.world, &s.sim, &path)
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
        // Clicking the end of the track again finishes it.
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
