//! Building tools: what each does with the mouse, and the preview it shows
//! (tinted tiles plus a line of text by the cursor) before anything is built.

use super::*;
use crate::sim::command::{Command as SimCommand, Refusal};
use crate::sim::economy::{BUS_PRICE, Money, OPINION_LOW, demolish_opinion};
use crate::sim::industry::Cargo;
use crate::sim::roads::{Owner, Tile, l_path};
use crate::sim::routes::RouteSpec;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Tool {
    Inspect,
    Road,
    Stop,
    TruckStop,
    Bus,
    Bulldoze,
}

/// A button on the toolbar: a tool, or a menu of tools that opens above it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Group {
    Inspect,
    Road,
    Bulldoze,
}

impl Group {
    pub(super) const ALL: [Group; 3] = [Group::Inspect, Group::Road, Group::Bulldoze];

    /// The tools it holds; more than one opens a menu.
    pub(super) fn tools(self) -> &'static [Tool] {
        match self {
            Group::Inspect => &[Tool::Inspect],
            Group::Road => &[Tool::Road, Tool::Stop, Tool::TruckStop, Tool::Bus],
            Group::Bulldoze => &[Tool::Bulldoze],
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Group::Inspect => "INSPECT",
            Group::Road => "ROAD",
            Group::Bulldoze => "BULLDOZE",
        }
    }

    pub(super) fn icon(self) -> Icon {
        self.tools()[0].icon()
    }

    /// The number key that picks it.
    pub(super) fn key(self) -> usize {
        Group::ALL.iter().position(|&g| g == self).unwrap() + 1
    }

    pub(super) fn hint(self) -> &'static str {
        match self {
            Group::Road => "ROADS, STOPS AND VEHICLES. PRESS AGAIN FOR THE NEXT",
            g => g.tools()[0].hint(),
        }
    }

    pub(super) fn has_menu(self) -> bool {
        self.tools().len() > 1
    }
}

impl Tool {
    pub(super) fn group(self) -> Group {
        *Group::ALL
            .iter()
            .find(|g| g.tools().contains(&self))
            .expect("every tool is in a group")
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Tool::Inspect => "INSPECT",
            Tool::Road => "BUILD ROAD",
            Tool::Stop => "BUS STOP",
            Tool::TruckStop => "TRUCK STOP",
            Tool::Bus => "NEW BUS",
            Tool::Bulldoze => "BULLDOZE",
        }
    }

    pub(super) fn icon(self) -> Icon {
        match self {
            Tool::Inspect => Icon::Pointer,
            Tool::Road => Icon::Road,
            Tool::Stop => Icon::Stop,
            Tool::TruckStop => Icon::Package,
            Tool::Bus => Icon::Bus,
            Tool::Bulldoze => Icon::Bulldoze,
        }
    }

    /// The key that picks it, as shown: "2", or "2 2" for the second in a menu.
    pub(super) fn key_label(self) -> String {
        let g = self.group();
        let i = g.tools().iter().position(|&t| t == self).unwrap();
        vec![g.key().to_string(); i + 1].join(" ")
    }

    /// What to do with the mouse, shown on the toolbar tooltip.
    pub(super) fn hint(self) -> &'static str {
        match self {
            Tool::Inspect => "CLICK TO SEE DETAILS, DRAG TO PAN",
            Tool::Road => "DRAG, OR CLICK POINT TO POINT. RIGHT-CLICK ENDS",
            Tool::Stop => "CLICK A STRAIGHT ROAD. THE SQUARE SHOWS WHO IT SERVES",
            Tool::TruckStop => "CLICK A STRAIGHT ROAD NEAR INDUSTRY. IT LOADS AND DELIVERS CARGO",
            Tool::Bus => "CLICK YOUR STOPS IN ORDER, THEN ENTER (OR THE FIRST AGAIN)",
            Tool::Bulldoze => "CLICK A STOP OR HOUSE, OR DRAG OVER YOUR ROADS",
        }
    }
}

/// Tints for previews.
pub(super) const OK_TINT: u32 = 0x5BE08A;
pub(super) const REUSE_TINT: u32 = 0x9EC5FF;
pub(super) const BAD_TINT: u32 = 0xFF4A4A;
pub(super) const DEMOLISH_TINT: u32 = 0xFF8A3D;
pub(super) const NEUTRAL_TINT: u32 = 0xC8C8C8;
pub(super) const CATCHMENT_TINT: u32 = 0x4F9DFF;
pub(super) const COVERED_TINT: u32 = 0xB6E3FF;
pub(super) const ROUTE_TINT: u32 = 0xFFD24A;
pub(super) const LEG_TINT: u32 = 0xFFF0B0;

#[derive(Clone, Debug)]
pub(super) struct ToolState {
    pub(super) tool: Tool,
    /// Road tool: where the next segment starts (the end of the road so far).
    pub(super) anchor: Option<Tile>,
    /// The left button went down over the world on this tile.
    pub(super) pressed: Option<Tile>,
    /// The press began a new road chain (rather than continuing one).
    pub(super) began_chain: bool,
    /// Bus tool: the stops picked so far, in order.
    pub(super) route: Vec<crate::sim::stations::StationId>,
    /// The tool last used from each menu, picked again when the menu opens.
    pub(super) last_in_menu: Tool,
}

impl ToolState {
    pub(super) fn new() -> Self {
        Self {
            tool: Tool::Inspect,
            anchor: None,
            pressed: None,
            began_chain: false,
            route: Vec::new(),
            last_in_menu: Tool::Road,
        }
    }

    pub(super) fn select(&mut self, tool: Tool) {
        let last = if tool.group().has_menu() {
            tool
        } else {
            self.last_in_menu
        };
        *self = Self::new();
        self.tool = tool;
        self.last_in_menu = last;
    }

    /// A toolbar button or its number key: a plain tool is picked; a menu opens on
    /// the tool last used from it, or, if already open, moves to its next tool.
    pub(super) fn pick_group(&mut self, g: Group) {
        let tools = g.tools();
        let next = if self.tool.group() == g {
            let i = tools.iter().position(|&t| t == self.tool).unwrap();
            tools[(i + 1) % tools.len()]
        } else if tools.contains(&self.last_in_menu) {
            self.last_in_menu
        } else {
            tools[0]
        };
        self.select(next);
    }

    /// The menu open above the toolbar, if any.
    pub(super) fn open_menu(&self) -> Option<Group> {
        let g = self.tool.group();
        g.has_menu().then_some(g)
    }

    /// Backs out one step: an unfinished road, then the tool. False if there was
    /// nothing to back out of.
    pub(super) fn cancel(&mut self) -> bool {
        if self.anchor.is_some() || self.pressed.is_some() || !self.route.is_empty() {
            self.anchor = None;
            self.pressed = None;
            self.route.clear();
            true
        } else if self.tool != Tool::Inspect {
            self.select(Tool::Inspect);
            true
        } else {
            false
        }
    }
}

/// What the current tool would do if clicked now.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Preview {
    pub(super) tiles: Vec<(Tile, u32)>,
    /// First line by the cursor.
    pub(super) title: String,
    /// Second line: the price, or why not.
    pub(super) detail: String,
    pub(super) ok: bool,
}

fn price_line(cost: Money, cash: Money) -> (String, bool) {
    if cost > cash {
        (
            format!("{}  (YOU HAVE {})", fmt_money(cost), fmt_money(cash)),
            false,
        )
    } else if cost < 0 {
        (format!("+{}", fmt_money(-cost)), true)
    } else {
        (fmt_money(cost), true)
    }
}

impl Session {
    /// The current tool's preview at the hovered tile, if any. Cached, since it
    /// may search for paths and is asked for several times a frame.
    pub(super) fn preview(&self) -> Option<Preview> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            self.tools.tool,
            self.tools.anchor,
            self.tools.pressed,
            &self.tools.route,
            self.hover,
            self.sim.version,
            self.sim.company(PLAYER).money,
        )
            .hash(&mut h);
        let key = h.finish();
        if let Some((k, p)) = &*self.preview_cache.borrow()
            && *k == key
        {
            return p.clone();
        }
        let p = self.compute_preview();
        *self.preview_cache.borrow_mut() = Some((key, p.clone()));
        p
    }

    fn compute_preview(&self) -> Option<Preview> {
        let hover = self.hover?;
        let me = PLAYER;
        let cash = self.sim.company(me).money;
        match self.tools.tool {
            Tool::Inspect => None,
            Tool::Road => {
                let start = self.tools.anchor.unwrap_or(hover);
                let path = l_path(start, hover);
                let tiles = path
                    .iter()
                    .map(|&t| {
                        let tint = match self.sim.road_tile_cost(&self.world, t) {
                            Ok(0) => REUSE_TINT,
                            Ok(_) => OK_TINT,
                            Err(_) => BAD_TINT,
                        };
                        (t, tint)
                    })
                    .collect();
                let new = path.iter().filter(|&&t| !self.sim.roads.has(t)).count();
                let title = if self.tools.anchor.is_none() {
                    "CLICK OR DRAG TO START A ROAD".to_string()
                } else if path.len() == 1 {
                    "CLICK AGAIN TO FINISH".to_string()
                } else {
                    format!("ROAD  {} TILES ({new} NEW)", path.len())
                };
                let cmd = SimCommand::BuildRoad { path };
                let (detail, ok) = match self.sim.quote(&self.world, me, &cmd) {
                    Ok(cost) => price_line(cost, cash),
                    Err(r) => (r.to_string(), false),
                };
                Some(Preview {
                    tiles,
                    title,
                    detail,
                    ok,
                })
            }
            Tool::Stop => {
                let mut tiles: Vec<(Tile, u32)> = self
                    .sim
                    .catchment(hover)
                    .filter(|&t| t != hover)
                    .map(|t| {
                        let tint = if self.sim.house_at(t).is_some() {
                            COVERED_TINT
                        } else {
                            CATCHMENT_TINT
                        };
                        (t, tint)
                    })
                    .collect();
                let cmd = SimCommand::BuildStation { tile: hover };
                let quote = self.sim.quote(&self.world, me, &cmd);
                tiles.push((hover, if quote.is_ok() { OK_TINT } else { BAD_TINT }));
                let people = self.sim.catchment_population(hover);
                let (detail, ok) = match quote {
                    Ok(cost) => price_line(cost, cash),
                    Err(r) => (r.to_string(), false),
                };
                Some(Preview {
                    tiles,
                    title: format!("BUS STOP  COVERS {people} PEOPLE"),
                    detail,
                    ok,
                })
            }
            Tool::TruckStop => {
                let mut tiles: Vec<(Tile, u32)> = self
                    .sim
                    .catchment(hover)
                    .filter(|&t| t != hover)
                    .map(|t| {
                        let tint = if self.sim.industry_at(t).is_some() {
                            COVERED_TINT
                        } else {
                            CATCHMENT_TINT
                        };
                        (t, tint)
                    })
                    .collect();
                let cmd = SimCommand::BuildTruckStop { tile: hover };
                let quote = self.sim.quote(&self.world, me, &cmd);
                tiles.push((hover, if quote.is_ok() { OK_TINT } else { BAD_TINT }));
                let list = |f: &dyn Fn(Cargo) -> bool| {
                    let names: Vec<_> = Cargo::ALL
                        .into_iter()
                        .filter(|&c| f(c))
                        .map(|c| c.name())
                        .collect();
                    if names.is_empty() {
                        "NOTHING".to_string()
                    } else {
                        names.join(", ")
                    }
                };
                let gets = list(&|c| self.sim.supplies_cargo(hover, c));
                let takes = list(&|c| self.sim.accepts_cargo(hover, c));
                let (detail, ok) = match quote {
                    Ok(cost) => price_line(cost, cash),
                    Err(r) => (r.to_string(), false),
                };
                Some(Preview {
                    tiles,
                    title: format!("TRUCK STOP  GETS {gets}  TAKES {takes}"),
                    detail,
                    ok,
                })
            }
            Tool::Bus => Some(self.route_preview(hover)),
            Tool::Bulldoze => {
                if self.tools.pressed.is_none_or(|p| p == hover)
                    && let Some(st) = self.sim.station_at(hover)
                {
                    let cmd = SimCommand::RemoveStation { station: st.id };
                    let (detail, ok) = match self.sim.quote(&self.world, me, &cmd) {
                        Ok(cost) => price_line(cost, cash),
                        Err(r) => (r.to_string(), false),
                    };
                    let tint = if ok { DEMOLISH_TINT } else { BAD_TINT };
                    return Some(Preview {
                        tiles: vec![(hover, tint)],
                        title: format!("REMOVE {}", st.name),
                        detail,
                        ok,
                    });
                }
                if self.tools.pressed.is_none_or(|p| p == hover)
                    && let Some(h) = self.sim.house_at(hover)
                {
                    let cmd = SimCommand::DemolishHouse { tile: hover };
                    let (mut detail, ok) = match self.sim.quote(&self.world, me, &cmd) {
                        Ok(cost) => price_line(cost, cash),
                        Err(r) => (r.to_string(), false),
                    };
                    let opinion = self.sim.company(me).opinion;
                    let after = opinion.saturating_sub(demolish_opinion(h.population));
                    detail = format!("{detail}  OPINION {opinion}% > {after}%");
                    let tint = if ok { DEMOLISH_TINT } else { BAD_TINT };
                    let town = &self.sim.towns[h.town as usize].name;
                    return Some(Preview {
                        tiles: vec![(hover, tint)],
                        title: format!("DEMOLISH HOUSE IN {town}  ({} PEOPLE)", h.population),
                        detail,
                        ok: ok && after >= OPINION_LOW,
                    });
                }
                let start = self.tools.pressed.unwrap_or(hover);
                let path = l_path(start, hover);
                let tiles = path
                    .iter()
                    .map(|&t| {
                        let tint = match self.sim.roads.owner(t) {
                            Some(Owner::Company(id)) if id == me => DEMOLISH_TINT,
                            Some(_) => NEUTRAL_TINT,
                            None => NEUTRAL_TINT,
                        };
                        (t, tint)
                    })
                    .collect();
                let cmd = SimCommand::RemoveRoad { tiles: path };
                let (detail, ok) = match self.sim.quote(&self.world, me, &cmd) {
                    Ok(cost) => price_line(cost, cash),
                    Err(r) => (r.to_string(), false),
                };
                Some(Preview {
                    tiles,
                    title: "REMOVE ROAD".to_string(),
                    detail,
                    ok,
                })
            }
        }
    }

    /// Selects whatever is under the mouse for the inspector (or clears it).
    pub(super) fn select_at_hover(&mut self) {
        if let Some(p) = self.hover_point {
            let near = self
                .sim
                .vehicles
                .iter()
                .map(|v| (v.id, (v.pos[0] - p[0]).hypot(v.pos[1] - p[1])))
                .filter(|&(_, d)| d < 0.6)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((id, _)) = near {
                self.selected = Some(Selection::Vehicle(id));
                return;
            }
        }
        self.selected = self.hover.and_then(|t| {
            if let Some(st) = self.sim.station_at(t) {
                return Some(Selection::Station(st.id));
            }
            if let Some(ind) = self.sim.industry_at(t) {
                return Some(Selection::Industry(ind.id));
            }
            self.sim.town_at(t).map(Selection::Town)
        });
    }

    /// The bus tool: the route so far, the leg to the hovered stop, and the price.
    fn route_preview(&self, hover: Tile) -> Preview {
        let route = &self.tools.route;
        let stop_tile = |id| self.sim.station(id).map(|s| s.tile);
        let mut tiles: Vec<(Tile, u32)> = Vec::new();
        let leg = |tiles: &mut Vec<(Tile, u32)>, a: Tile, b: Tile, tint: u32| -> bool {
            match crate::sim::vehicles::find_path(&self.sim, a, b) {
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
            .filter_map(|&id| self.sim.station(id).map(|s| s.name.clone()))
            .collect();
        let hovered = self.sim.station_at(hover);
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
            let cash = self.sim.company(PLAYER).money;
            if route.len() >= 2 {
                let cmd = SimCommand::BuyBus {
                    route: RouteSpec::Stops(route.clone()),
                };
                match self.sim.quote(&self.world, PLAYER, &cmd) {
                    Ok(cost) => {
                        let (line, can) = price_line(cost, cash);
                        detail = format!("{line}  ENTER TO BUY");
                        ok = can;
                    }
                    Err(r) => {
                        detail = r.to_string();
                        ok = false;
                    }
                }
            } else {
                detail = format!("{} A BUS, TWO STOPS OR MORE", fmt_money(BUS_PRICE));
            }
        }
        Preview {
            tiles,
            title,
            detail,
            ok,
        }
    }

    /// Buys a bus for the route picked with the bus tool.
    pub(super) fn finish_route(&mut self) -> Option<String> {
        if self.tools.route.len() < 2 {
            return Some("PICK AT LEAST TWO STOPS".into());
        }
        let route = std::mem::take(&mut self.tools.route);
        let first = self.sim.station(route[0]).map(|s| s.tile);
        let cmd = SimCommand::BuyBus {
            route: RouteSpec::Stops(route),
        };
        match self.act_player(cmd, first) {
            Ok(_) => {
                let id = self.sim.vehicles.last().map(|v| v.id);
                self.selected = id.map(Selection::Vehicle);
                None
            }
            Err(r) => Some(r.to_string()),
        }
    }

    /// Carries out a command for the player and reports the result.
    pub(super) fn act(&mut self, cmd: SimCommand) -> Result<Money, Refusal> {
        self.act_player(cmd, self.hover)
    }

    /// Carries out a command for the player. What it cost (or refunded) floats
    /// up from `at`, if given.
    pub(super) fn act_player(
        &mut self,
        cmd: SimCommand,
        at: Option<Tile>,
    ) -> Result<Money, Refusal> {
        let r = self.sim.apply(&self.world, PLAYER, &cmd);
        if let (Ok(cost), Some(t)) = (&r, at)
            && *cost != 0
        {
            self.popups.push(Popup::money(t, -*cost));
        }
        r
    }

    /// The left button went down over the world.
    pub(super) fn tool_press(&mut self) {
        let Some(t) = self.hover else { return };
        self.tools.pressed = Some(t);
        if self.tools.tool == Tool::Road {
            self.tools.began_chain = self.tools.anchor.is_none();
            if self.tools.began_chain {
                self.tools.anchor = Some(t);
            }
        }
    }

    /// The left button came up; returns a message for the status line, if any.
    pub(super) fn tool_release(&mut self) -> Option<String> {
        let pressed = self.tools.pressed.take()?;
        let t = self.hover.unwrap_or(pressed);
        match self.tools.tool {
            Tool::Inspect => None,
            Tool::Road => {
                let a = self.tools.anchor?;
                if t == a {
                    // Clicking the end of the road again finishes it.
                    if !self.tools.began_chain {
                        self.tools.anchor = None;
                    }
                    return None;
                }
                match self.act(SimCommand::BuildRoad { path: l_path(a, t) }) {
                    Ok(_) => {
                        self.tools.anchor = Some(t);
                        None
                    }
                    Err(r) => Some(r.to_string()),
                }
            }
            Tool::Bus => match self.sim.station_at(t) {
                None => Some("CLICK ONE OF YOUR STOPS".into()),
                Some(st) if st.owner != PLAYER => Some("NOT YOUR STOP".into()),
                Some(st) => {
                    let id = st.id;
                    if self.tools.route.len() >= 2 && self.tools.route[0] == id {
                        self.finish_route()
                    } else if self.tools.route.last() != Some(&id) {
                        self.tools.route.push(id);
                        None
                    } else {
                        None
                    }
                }
            },
            Tool::Stop => match self.act(SimCommand::BuildStation { tile: t }) {
                Ok(_) => None,
                Err(r) => Some(r.to_string()),
            },
            Tool::TruckStop => match self.act(SimCommand::BuildTruckStop { tile: t }) {
                Ok(_) => None,
                Err(r) => Some(r.to_string()),
            },
            Tool::Bulldoze => {
                let cmd = match self.sim.station_at(t) {
                    Some(st) if t == pressed => SimCommand::RemoveStation { station: st.id },
                    _ if t == pressed && self.sim.house_at(t).is_some() => {
                        SimCommand::DemolishHouse { tile: t }
                    }
                    _ => SimCommand::RemoveRoad {
                        tiles: l_path(pressed, t),
                    },
                };
                match self.act(cmd) {
                    Ok(_) => None,
                    Err(r) => Some(r.to_string()),
                }
            }
        }
    }
}

/// A short-lived label that floats up from a tile (money spent or earned).
#[derive(Clone, Debug)]
pub(super) struct Popup {
    pub(super) tile: Tile,
    pub(super) text: String,
    pub(super) color: u32,
    /// Seconds since it appeared.
    pub(super) age: f32,
}

pub(super) const POPUP_SECONDS: f32 = 1.6;

impl Popup {
    pub(super) fn money(tile: Tile, amount: Money) -> Self {
        let (text, color) = if amount < 0 {
            (format!("-{}", fmt_money(-amount)), NEGATIVE)
        } else {
            (format!("+{}", fmt_money(amount)), POSITIVE)
        };
        Self {
            tile,
            text,
            color,
            age: 0.0,
        }
    }
}
