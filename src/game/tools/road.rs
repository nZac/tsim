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
    press: Some(chain_press),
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

fn release(s: &mut Session, _pressed: Tile, t: Tile) -> Option<String> {
    chain_release(s, t, |s, t| SimCommand::BuildRoad {
        path: l_path(s.tools.anchor.unwrap_or(t), t),
    })
}
