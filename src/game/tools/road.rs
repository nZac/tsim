//! Road: drag, or click point to point, to lay road along an L. Each segment
//! starts where the last one ended until a right-click (or a second click on
//! the end) finishes the chain.

use super::*;
use crate::sim::roads::l_path;

pub(super) const TOOL: ToolDef = ToolDef {
    tool: Tool::Road,
    group: Group::Road,
    name: "BUILD ROAD",
    icon: Icon::Road,
    hint: "DRAG, OR CLICK POINT TO POINT. RIGHT-CLICK ENDS",
    preview,
    press: Some(press),
    release,
    enter: None,
    ghost: None,
};

fn preview(s: &Session, hover: Tile) -> Option<Preview> {
    let start = s.tools.anchor.unwrap_or(hover);
    let path = l_path(start, hover);
    let tiles = path
        .iter()
        .map(|&t| {
            let tint = match s.sim.road_tile_cost(&s.world, t) {
                Ok(0) => REUSE_TINT,
                Ok(_) => OK_TINT,
                Err(_) => BAD_TINT,
            };
            (t, tint)
        })
        .collect();
    let new = path.iter().filter(|&&t| !s.sim.roads.has(t)).count();
    let title = if s.tools.anchor.is_none() {
        "CLICK OR DRAG TO START A ROAD".to_string()
    } else if path.len() == 1 {
        "CLICK AGAIN TO FINISH".to_string()
    } else {
        format!("ROAD  {} TILES ({new} NEW)", path.len())
    };
    let (detail, ok) = quote_line(s, &SimCommand::BuildRoad { path });
    Some(Preview {
        tiles,
        title,
        detail,
        ok,
    })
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
        // Clicking the end of the road again finishes it.
        if !s.tools.began_chain {
            s.tools.anchor = None;
        }
        return None;
    }
    let r = s.act_player(SimCommand::BuildRoad { path: l_path(a, t) }, s.hover);
    if r.is_ok() {
        s.tools.anchor = Some(t);
    }
    report(r)
}
