//! New bus: click your stops in order, then Enter (or the first stop again) to
//! buy a bus that runs between them.

use super::*;
use crate::sim::economy::Price;
use crate::sim::routes::RouteSpec;
use crate::sim::stations::StationKind;
use crate::sim::vehicles::VehicleKind;

pub(super) const TOOL: ToolDef = ToolDef {
    tool: Tool::Bus,
    group: Group::Road,
    name: "NEW BUS",
    icon: Icon::Bus,
    hint: "CLICK YOUR STOPS IN ORDER, THEN ENTER (OR THE FIRST AGAIN)",
    preview: |s, hover| Some(preview(s, hover)),
    press: None,
    release,
    enter: Some(finish_route),
    ghost: None,
};

/// The route so far, the leg to the hovered stop, and the price.
fn preview(s: &Session, hover: Tile) -> Preview {
    let route = &s.tools.route;
    let stop_tile = |id| s.sim.station(id).map(|s| s.tile);
    let mut tiles: Vec<(Tile, u32)> = Vec::new();
    let leg = |tiles: &mut Vec<(Tile, u32)>, a: Tile, b: Tile, tint: u32| -> bool {
        match crate::sim::vehicles::find_path(&s.sim, a, b) {
            Some(p) => {
                tiles.extend(p.into_iter().map(|t| (t, tint)));
                true
            }
            None => false,
        }
    };
    for w in route.windows(2) {
        if let (Some(a), Some(b)) = (stop_tile(w[0]), stop_tile(w[1])) {
            leg(&mut tiles, a, b, LEG_TINT);
        }
    }
    let names: Vec<String> = route
        .iter()
        .filter_map(|&id| s.sim.station(id).map(|s| s.name.clone()))
        .collect();
    let hovered = s.sim.station_at(hover);
    let mut title = if names.is_empty() {
        "NEW BUS: CLICK YOUR FIRST STOP".to_string()
    } else {
        format!("NEW BUS: {}", names.join(" > "))
    };
    let mut ok = true;
    let mut detail = String::new();
    match hovered {
        Some(st) if st.owner != PLAYER => {
            detail = "NOT YOUR STOP".into();
            ok = false;
        }
        Some(st) if st.kind != StationKind::Bus => {
            detail = format!("THAT IS NOT A BUS STOP ({})", st.kind.plural());
            ok = false;
        }
        Some(st) => {
            if let Some(last) = route.last().and_then(|&id| stop_tile(id))
                && last != st.tile
                && !leg(&mut tiles, last, st.tile, OK_TINT)
            {
                detail = "NO ROAD TO THERE".into();
                ok = false;
                tiles.push((st.tile, BAD_TINT));
            }
            if route.len() >= 2 && route[0] == st.id {
                title = format!("{title} > (BACK TO START)");
            } else if route.last() != Some(&st.id) {
                title = format!("{title} > {}", st.name);
            }
        }
        None if route.is_empty() => {
            detail = "POINT AT ONE OF YOUR STOPS".into();
            ok = false;
        }
        None => {}
    }
    for &id in route {
        if let Some(t) = stop_tile(id) {
            tiles.push((t, ROUTE_TINT));
        }
    }
    if detail.is_empty() {
        if route.len() >= 2 {
            let cmd = SimCommand::BuyBus {
                route: RouteSpec::Stops(route.clone()),
            };
            (detail, ok) = match s.sim.quote(&s.world, PLAYER, &cmd) {
                Ok(cost) => {
                    let (line, can) = price_line(cost, s.sim.company(PLAYER).money);
                    (format!("{line}  ENTER TO BUY"), can)
                }
                Err(r) => (r.to_string(), false),
            };
        } else {
            let bus = VehicleKind::Bus;
            let price = s.sim.price(Price::Vehicle(bus));
            detail = format!(
                "{} A {}, TWO STOPS OR MORE",
                fmt_money(price),
                bus.spec().name
            );
        }
    }
    Preview {
        tiles,
        title,
        detail,
        ok,
    }
}

fn release(s: &mut Session, _pressed: Tile, t: Tile) -> Option<String> {
    match s.sim.station_at(t) {
        None => Some("CLICK ONE OF YOUR STOPS".into()),
        Some(st) if st.owner != PLAYER => Some("NOT YOUR STOP".into()),
        Some(st) if st.kind != StationKind::Bus => {
            Some(format!("THAT IS NOT A BUS STOP ({})", st.kind.plural()))
        }
        Some(st) => {
            let id = st.id;
            if s.tools.route.len() >= 2 && s.tools.route[0] == id {
                finish_route(s)
            } else {
                if s.tools.route.last() != Some(&id) {
                    s.tools.route.push(id);
                }
                None
            }
        }
    }
}

/// Buys a bus for the route picked so far.
fn finish_route(s: &mut Session) -> Option<String> {
    if s.tools.route.len() < 2 {
        return Some("PICK AT LEAST TWO STOPS".into());
    }
    let route = std::mem::take(&mut s.tools.route);
    let first = s.sim.station(route[0]).map(|s| s.tile);
    let cmd = SimCommand::BuyBus {
        route: RouteSpec::Stops(route),
    };
    let r = s.act_player(cmd, first);
    if r.is_ok() {
        let id = s.sim.vehicles.last().map(|v| v.id);
        s.selected = id.map(Selection::Vehicle);
    }
    report(r)
}
