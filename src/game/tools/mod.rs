//! Building tools: what each does with the mouse, and the preview it shows
//! (tinted tiles plus a line of text by the cursor) before anything is built.
//!
//! Each tool is one file here exporting a `ToolDef`, listed in `TOOLS`. To add
//! a tool: give it a `Tool` id, write `my_tool.rs` with a `pub(super) const
//! TOOL: ToolDef`, and add `my_tool::TOOL` to `TOOLS` (its place there is its
//! place in its group's menu). A new toolbar button is a `Group` id and a line
//! in `GROUPS`.

use super::*;
use crate::render::models::MeshBuf;
use crate::sim::command::{Command as SimCommand, Refusal};
use crate::sim::economy::Money;
use crate::sim::roads::Tile;

mod bulldoze;
mod bus_route;
mod inspect;
mod rail;
mod rail_station;
mod road;
mod signal;
mod stop;
mod tram;
mod truck_stop;

/// Names a tool. What it does is in its `ToolDef`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Tool {
    Inspect,
    Road,
    Stop,
    TruckStop,
    Bus,
    Rail,
    RailStation,
    BlockSignal,
    PathSignal,
    Monorail,
    Tram,
    Bulldoze,
}

/// Every tool, in toolbar order: grouped by `group`, and in menu order within one.
pub(super) static TOOLS: &[ToolDef] = &[
    inspect::TOOL,
    road::TOOL,
    stop::TOOL,
    truck_stop::TOOL,
    bus_route::TOOL,
    rail::TOOL,
    rail_station::TOOL,
    signal::BLOCK,
    signal::PATH,
    rail::MONORAIL,
    tram::TOOL,
    bulldoze::TOOL,
];

/// What a tool is and does.
pub(super) struct ToolDef {
    pub(super) tool: Tool,
    /// The toolbar button it lives under.
    pub(super) group: Group,
    pub(super) name: &'static str,
    pub(super) icon: Icon,
    /// What to do with the mouse, shown on the toolbar tooltip.
    pub(super) hint: &'static str,
    /// What a click on the hovered tile would do.
    pub(super) preview: fn(&Session, Tile) -> Option<Preview>,
    /// The left button went down on a tile (after `ToolState::pressed` is set).
    pub(super) press: Option<fn(&mut Session, Tile)>,
    /// The left button came up: where it went down, and where it is now.
    /// Returns a message for the status line, if any.
    pub(super) release: fn(&mut Session, Tile, Tile) -> Option<String>,
    /// Enter was pressed with this tool out.
    pub(super) enter: Option<fn(&mut Session) -> Option<String>>,
    /// Translucent geometry to show at the hovered tile, beyond tile tints.
    pub(super) ghost: Option<fn(&Session, Tile) -> MeshBuf>,
}

/// A button on the toolbar: a tool, or a menu of tools that opens above it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Group {
    Inspect,
    Road,
    Rail,
    Bulldoze,
}

pub(super) struct GroupDef {
    group: Group,
    name: &'static str,
    /// The tooltip; `None` uses its first tool's hint.
    hint: Option<&'static str>,
}

/// The toolbar buttons, left to right; number keys pick them in this order.
static GROUPS: &[GroupDef] = &[
    GroupDef {
        group: Group::Inspect,
        name: "INSPECT",
        hint: None,
    },
    GroupDef {
        group: Group::Road,
        name: "ROAD",
        hint: Some("ROADS, STOPS AND VEHICLES. PRESS AGAIN FOR THE NEXT"),
    },
    GroupDef {
        group: Group::Rail,
        name: "RAIL",
        hint: None,
    },
    GroupDef {
        group: Group::Bulldoze,
        name: "BULLDOZE",
        hint: None,
    },
];

impl Group {
    /// Every toolbar button, left to right.
    pub(super) fn all() -> impl Iterator<Item = Group> {
        GROUPS.iter().map(|g| g.group)
    }

    fn def(self) -> &'static GroupDef {
        GROUPS
            .iter()
            .find(|g| g.group == self)
            .expect("every group is in GROUPS")
    }

    /// The tools it holds, in menu order; more than one opens a menu.
    pub(super) fn tools(self) -> Vec<Tool> {
        TOOLS
            .iter()
            .filter(|t| t.group == self)
            .map(|t| t.tool)
            .collect()
    }

    pub(super) fn name(self) -> &'static str {
        self.def().name
    }

    pub(super) fn icon(self) -> Icon {
        self.tools()[0].icon()
    }

    /// Its place on the toolbar, from 0.
    pub(super) fn index(self) -> usize {
        Group::all().position(|g| g == self).unwrap()
    }

    /// The number key that picks it.
    pub(super) fn key(self) -> usize {
        self.index() + 1
    }

    pub(super) fn hint(self) -> &'static str {
        self.def().hint.unwrap_or_else(|| self.tools()[0].hint())
    }

    pub(super) fn has_menu(self) -> bool {
        self.tools().len() > 1
    }
}

impl Tool {
    pub(super) fn def(self) -> &'static ToolDef {
        TOOLS
            .iter()
            .find(|t| t.tool == self)
            .expect("every tool is in TOOLS")
    }

    pub(super) fn group(self) -> Group {
        self.def().group
    }

    pub(super) fn name(self) -> &'static str {
        self.def().name
    }

    pub(super) fn icon(self) -> Icon {
        self.def().icon
    }

    /// Its place in its group's menu, from 0.
    pub(super) fn index(self) -> usize {
        self.group()
            .tools()
            .iter()
            .position(|&t| t == self)
            .unwrap()
    }

    /// The key that picks it, as shown: "2", or "2 2" for the second in a menu.
    pub(super) fn key_label(self) -> String {
        vec![self.group().key().to_string(); self.index() + 1].join(" ")
    }

    /// What to do with the mouse, shown on the toolbar tooltip.
    pub(super) fn hint(self) -> &'static str {
        self.def().hint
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
    /// Road and rail tools: where the next segment starts (the end of the
    /// road or track so far).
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

/// A price against the cash on hand: the text, and whether it is affordable.
pub(in crate::game) fn price_line(cost: Money, cash: Money) -> (String, bool) {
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

/// The price line for a command, or why the player can't do it.
fn quote_line(s: &Session, cmd: &SimCommand) -> (String, bool) {
    match s.sim.quote(&s.world, PLAYER, cmd) {
        Ok(cost) => price_line(cost, s.sim.company(PLAYER).money),
        Err(r) => (r.to_string(), false),
    }
}

/// A stop's preview: its catchment (tiles that `covered` picks out lit up), the
/// stop tile itself, and the price line for building it with `cmd`.
fn catchment_preview(
    s: &Session,
    hover: Tile,
    covered: &dyn Fn(Tile) -> bool,
    cmd: &SimCommand,
) -> (Vec<(Tile, u32)>, String, bool) {
    let mut tiles: Vec<(Tile, u32)> = s
        .sim
        .catchment(hover)
        .filter(|&t| t != hover)
        .map(|t| {
            let tint = if covered(t) {
                COVERED_TINT
            } else {
                CATCHMENT_TINT
            };
            (t, tint)
        })
        .collect();
    let quotable = s.sim.quote(&s.world, PLAYER, cmd).is_ok();
    tiles.push((hover, if quotable { OK_TINT } else { BAD_TINT }));
    let (detail, ok) = quote_line(s, cmd);
    (tiles, detail, ok)
}

/// The left button went down while laying a chain of segments (road, track):
/// the first press anchors the chain, later ones continue it.
fn chain_press(s: &mut Session, t: Tile) {
    s.tools.began_chain = s.tools.anchor.is_none();
    if s.tools.began_chain {
        s.tools.anchor = Some(t);
    }
}

/// The button came up on `t`: build the segment from the anchor with `build`
/// and carry on from `t`, or, on a click on the anchor itself, finish the
/// chain (unless that click began it).
fn chain_release(
    s: &mut Session,
    t: Tile,
    build: impl FnOnce(&Session, Tile) -> SimCommand,
) -> Option<String> {
    let a = s.tools.anchor?;
    if t == a {
        if !s.tools.began_chain {
            s.tools.anchor = None;
        }
        return None;
    }
    let cmd = build(s, t);
    let r = s.act_player(cmd, s.hover);
    if r.is_ok() {
        s.tools.anchor = Some(t);
    }
    report(r)
}

/// An action's result as a message for the status line: why not, if refused.
fn report(r: Result<Money, Refusal>) -> Option<String> {
    r.err().map(|r| r.to_string())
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
        let p = self
            .hover
            .and_then(|hover| (self.tools.tool.def().preview)(self, hover));
        *self.preview_cache.borrow_mut() = Some((key, p.clone()));
        p
    }

    /// The current tool's ghost geometry at the hovered tile, if it has one.
    pub(super) fn ghost(&self) -> Option<MeshBuf> {
        let ghost = self.tools.tool.def().ghost?;
        Some(ghost(self, self.hover?))
    }

    /// Carries out a command for the player. What it cost (or refunded) floats
    /// up from `at`, if given.
    pub(super) fn act_player(
        &mut self,
        cmd: SimCommand,
        at: Option<Tile>,
    ) -> Result<Money, Refusal> {
        let what = format!("tick {}: {cmd:?}", self.sim.tick);
        crate::debug::snapshot(&what, || self.snapshot_text());
        let r = self.sim.apply(&self.world, PLAYER, &cmd);
        crate::debug::note(format!("{what} -> {r:?}"));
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
        if let Some(press) = self.tools.tool.def().press {
            press(self, t);
        }
    }

    /// The left button came up; returns a message for the status line, if any.
    pub(super) fn tool_release(&mut self) -> Option<String> {
        let pressed = self.tools.pressed.take()?;
        let t = self.hover.unwrap_or(pressed);
        (self.tools.tool.def().release)(self, pressed, t)
    }

    /// Enter with a tool out (the bus tool buys its route). `None` if the tool
    /// doesn't use Enter.
    pub(super) fn tool_enter(&mut self) -> Option<Option<String>> {
        let enter = self.tools.tool.def().enter?;
        Some(enter(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_registered_once_in_a_known_group() {
        for (i, t) in TOOLS.iter().enumerate() {
            assert!(Group::all().any(|g| g == t.group), "{:?}", t.tool);
            assert!(
                TOOLS[..i].iter().all(|o| o.tool != t.tool),
                "{:?} is listed once",
                t.tool
            );
        }
        for g in Group::all() {
            assert!(!g.tools().is_empty(), "{g:?} has a tool");
        }
    }

    #[test]
    fn hotkeys_follow_the_registry_order() {
        assert_eq!(Group::Inspect.key(), 1);
        assert_eq!(Group::Road.key(), 2);
        assert_eq!(Group::Rail.key(), 3);
        assert_eq!(Group::Bulldoze.key(), 4);
        assert_eq!(Tool::Road.key_label(), "2");
        assert_eq!(Tool::Stop.key_label(), "2 2");
        assert_eq!(Tool::Bus.key_label(), "2 2 2 2");
    }
}
