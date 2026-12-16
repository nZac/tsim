//! Signals: drag from one tile of your track to the next one along it, the
//! way trains will go, to put a signal on that link. A block signal holds a
//! train until the whole block ahead is free; a path signal only until its own
//! path is. Dragging the same way again over a signal of the same kind takes
//! it away; over the other kind, swaps it.

use super::*;
use crate::render::models::signal;
use crate::sim::rail::Dir8;
use crate::sim::rail::SignalKind;
use crate::sim::rail::graph::TrackNode;

pub(super) const BLOCK: ToolDef = def(Tool::BlockSignal, SignalKind::Block);
pub(super) const PATH: ToolDef = def(Tool::PathSignal, SignalKind::Path);

const fn def(tool: Tool, kind: SignalKind) -> ToolDef {
    // Plain `fn` pointers can't capture `kind`, so each kind has its own.
    match kind {
        SignalKind::Block => ToolDef {
            tool,
            group: Group::Rail,
            name: "BLOCK SIGNAL",
            icon: Icon::Signal,
            hint: "DRAG ALONG YOUR TRACK THE WAY TRAINS GO. HOLDS A TRAIN UNTIL THE BLOCK AHEAD IS FREE",
            preview: |s, h| preview(s, h, SignalKind::Block),
            press: None,
            release: |s, a, b| release(s, a, b, SignalKind::Block),
            enter: None,
            ghost: Some(|s, h| ghost(s, h, SignalKind::Block)),
        },
        SignalKind::Path => ToolDef {
            tool,
            group: Group::Rail,
            name: "PATH SIGNAL",
            icon: Icon::Signal,
            hint: "DRAG ALONG YOUR TRACK THE WAY TRAINS GO. HOLDS A TRAIN ONLY UNTIL ITS OWN PATH IS FREE",
            preview: |s, h| preview(s, h, SignalKind::Path),
            press: None,
            release: |s, a, b| release(s, a, b, SignalKind::Path),
            enter: None,
            ghost: Some(|s, h| ghost(s, h, SignalKind::Path)),
        },
    }
}

/// The node a drag from `from` towards `to` means: the next tile along, and
/// the heading of the step.
fn target(from: Tile, to: Tile) -> Option<TrackNode> {
    let step = |a: u32, b: u32| (b as i64 - a as i64).signum();
    let d = (step(from.0, to.0), step(from.1, to.1));
    let heading = Dir8::ALL.into_iter().find(|h| h.offset() == d)?;
    let next = (
        u32::try_from(from.0 as i64 + d.0).ok()?,
        u32::try_from(from.1 as i64 + d.1).ok()?,
    );
    Some((next, heading))
}

/// What the drag does: place the signal, or take the same one away.
fn command(s: &Session, node: TrackNode, kind: SignalKind) -> SimCommand {
    if s.sim.rail.signal(node) == Some(kind) {
        SimCommand::RemoveSignal {
            tile: node.0,
            heading: node.1,
        }
    } else {
        SimCommand::PlaceSignal {
            tile: node.0,
            heading: node.1,
            kind,
        }
    }
}

fn heading_name(h: Dir8) -> &'static str {
    match h {
        Dir8::N => "NORTH",
        Dir8::NE => "NORTHEAST",
        Dir8::E => "EAST",
        Dir8::SE => "SOUTHEAST",
        Dir8::S => "SOUTH",
        Dir8::SW => "SOUTHWEST",
        Dir8::W => "WEST",
        Dir8::NW => "NORTHWEST",
    }
}

fn preview(s: &Session, hover: Tile, kind: SignalKind) -> Option<Preview> {
    let name = kind.name();
    let Some(from) = s.tools.pressed.filter(|&p| p != hover) else {
        let mine = s.sim.rail.owner(hover) == Some(PLAYER);
        return Some(Preview {
            tiles: vec![(hover, if mine { OK_TINT } else { BAD_TINT })],
            title: format!("{name}: DRAG ALONG THE TRACK, THE WAY TRAINS GO"),
            detail: if mine {
                String::new()
            } else {
                "POINT AT YOUR TRACK".to_string()
            },
            ok: mine,
        });
    };
    let node = target(from, hover)?;
    let cmd = command(s, node, kind);
    let removing = matches!(cmd, SimCommand::RemoveSignal { .. });
    let (detail, ok) = quote_line(s, &cmd);
    let tint = if ok { OK_TINT } else { BAD_TINT };
    let title = format!(
        "{}{name}, TRAINS GOING {}",
        if removing { "TAKE AWAY " } else { "" },
        heading_name(node.1)
    );
    Some(Preview {
        tiles: vec![(from, REUSE_TINT), (node.0, tint)],
        title,
        detail,
        ok,
    })
}

/// The signal as it would stand, unless the drag would take one away or is refused.
fn ghost(s: &Session, hover: Tile, kind: SignalKind) -> MeshBuf {
    let Some(from) = s.tools.pressed.filter(|&p| p != hover) else {
        return MeshBuf::default();
    };
    match target(from, hover) {
        Some(node)
            if s.preview().is_some_and(|p| p.ok) && s.sim.rail.signal(node) != Some(kind) =>
        {
            signal::ghost(&s.world, &s.sim, node, kind)
        }
        _ => MeshBuf::default(),
    }
}

fn release(s: &mut Session, pressed: Tile, t: Tile, kind: SignalKind) -> Option<String> {
    let Some(node) = (pressed != t).then(|| target(pressed, t)).flatten() else {
        return Some("DRAG TO THE NEXT TILE ALONG THE TRACK, THE WAY TRAINS GO".to_string());
    };
    let cmd = command(s, node, kind);
    report(s.act_player(cmd, Some(node.0)))
}
