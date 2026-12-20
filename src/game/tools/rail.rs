//! Rail: drag, or click point to point, to lay track as one straight and one
//! diagonal run (whichever order fits the track it starts from), or, when
//! neither can be built, along a planned way around what is in the way. Each
//! segment starts where the last ended until a right-click (or a second
//! click on the end) finishes the chain, as with roads.

use super::*;
use crate::sim::rail::{TrackKind, track_lines};

pub(super) const TOOL: ToolDef = def(Tool::Rail, TrackKind::Heavy);
pub(super) const MONORAIL: ToolDef = def(Tool::Monorail, TrackKind::Monorail);

const fn def(tool: Tool, kind: TrackKind) -> ToolDef {
    // Plain `fn` pointers can't capture `kind`, so each kind has its own.
    match kind {
        TrackKind::Monorail => ToolDef {
            tool,
            group: Group::Rail,
            name: "MONORAIL",
            icon: Icon::Track,
            hint: "ELEVATED BEAM, OVER ROADS. DRAG, OR CLICK POINT TO POINT. RIGHT-CLICK ENDS",
            preview: |s, h| preview(s, h, TrackKind::Monorail),
            press: Some(chain_press),
            release: |s, a, b| release(s, a, b, TrackKind::Monorail),
            enter: None,
            ghost: Some(|s, h| ghost(s, h, TrackKind::Monorail)),
        },
        _ => ToolDef {
            tool,
            group: Group::Rail,
            name: "BUILD TRACK",
            icon: Icon::Track,
            hint: "DRAG, OR CLICK POINT TO POINT. RIGHT-CLICK ENDS",
            preview: |s, h| preview(s, h, TrackKind::Heavy),
            press: Some(chain_press),
            release: |s, a, b| release(s, a, b, TrackKind::Heavy),
            enter: None,
            ghost: Some(|s, h| ghost(s, h, TrackKind::Heavy)),
        },
    }
}

fn build(path: Vec<Tile>, kind: TrackKind) -> SimCommand {
    SimCommand::BuildTrack { path, kind }
}

/// The track a click on `hover` would lay: the first line that can be
/// built, else a planned way round, else the first line. The flag says the
/// live search ran out of work and should be tried again on release.
fn path(s: &Session, hover: Tile, kind: TrackKind, live: bool) -> (Vec<Tile>, bool) {
    let start = s.tools.anchor.unwrap_or(hover);
    if start == hover {
        return (vec![hover], false);
    }
    let lines = track_lines(start, hover);
    let ok = |p: &Vec<Tile>| {
        s.sim
            .quote(&s.world, PLAYER, &build(p.clone(), kind))
            .is_ok()
    };
    if let Some(p) = lines.iter().find(|p| ok(p)) {
        return (p.clone(), false);
    }
    // The planner knows heavy rail's rules only; a monorail is laid in
    // straight and diagonal runs.
    if kind.elevated() {
        return (lines[0].clone(), false);
    }
    let planned = if live {
        s.sim.preview_track(&s.world, PLAYER, start, hover)
    } else {
        Ok(s.sim.plan_track(&s.world, PLAYER, start, hover))
    };
    let deferred = planned.is_err();
    let path = planned
        .ok()
        .flatten()
        .filter(ok)
        .unwrap_or_else(|| lines[0].clone());
    (path, deferred)
}

fn preview(s: &Session, hover: Tile, kind: TrackKind) -> Option<Preview> {
    let (path, deferred) = path(s, hover, kind, true);
    let tiles = path
        .iter()
        .map(|&t| {
            let tint = if deferred {
                NEUTRAL_TINT
            } else if s.sim.rail.owner(t) == Some(PLAYER) {
                REUSE_TINT
            } else if s.sim.track_tile_cost_of(&s.world, PLAYER, kind, t).is_ok() {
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
        let (detail, ok) = match s.sim.track_tile_cost_of(&s.world, PLAYER, kind, hover) {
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
    if deferred {
        return Some(Preview {
            tiles,
            title: kind.name().to_string(),
            detail: "RELEASE TO SEARCH FOR A DETOUR".to_string(),
            ok: false,
        });
    }
    let new = path.iter().filter(|&&t| !s.sim.rail.has(t)).count();
    let title = format!("{}  {} TILES ({new} NEW)", kind.name(), path.len());
    let (detail, ok) = quote_line(s, &build(path, kind));
    Some(Preview {
        tiles,
        title,
        detail,
        ok,
    })
}

/// The track the preview would build, drawn. Reads the (cached) preview, whose
/// tiles are the path in order, rather than planning again every frame.
fn ghost(s: &Session, _hover: Tile, kind: TrackKind) -> MeshBuf {
    // From this far away the tile tints show the route without drawing
    // every sleeper and rail in a long preview.
    if s.camera.zoom < 0.25 {
        return MeshBuf::default();
    }
    match s.preview() {
        Some(p) if p.ok && p.tiles.len() > 1 => {
            let path: Vec<Tile> = p.tiles.iter().map(|&(t, _)| t).collect();
            if kind.elevated() {
                crate::render::models::monorail::ghost(&s.world, &s.sim, &path)
            } else {
                crate::render::models::rail::ghost(&s.world, &s.sim, &path)
            }
        }
        _ => MeshBuf::default(),
    }
}

fn release(s: &mut Session, _pressed: Tile, t: Tile, kind: TrackKind) -> Option<String> {
    chain_release(s, t, |s, t| build(path(s, t, kind, false).0, kind))
}
