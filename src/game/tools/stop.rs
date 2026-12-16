//! Bus stop: click a straight road to build a stop; the square around it shows
//! the houses it would serve.

use super::*;

pub(super) const TOOL: ToolDef = ToolDef {
    tool: Tool::Stop,
    group: Group::Road,
    name: "BUS STOP",
    icon: Icon::Stop,
    hint: "CLICK A STRAIGHT ROAD. THE SQUARE SHOWS WHO IT SERVES",
    preview,
    press: None,
    release,
    enter: None,
    ghost: None,
};

fn preview(s: &Session, hover: Tile) -> Option<Preview> {
    let cmd = SimCommand::BuildStation { tile: hover };
    let (tiles, detail, ok) = catchment_preview(s, hover, &|t| s.sim.house_at(t).is_some(), &cmd);
    let people = s.sim.catchment_population(hover);
    Some(Preview {
        tiles,
        title: format!("BUS STOP  COVERS {people} PEOPLE"),
        detail,
        ok,
    })
}

fn release(s: &mut Session, _pressed: Tile, t: Tile) -> Option<String> {
    report(s.act_player(SimCommand::BuildStation { tile: t }, s.hover))
}
