//! Building tools: what each does with the mouse, and the preview it shows
//! (tinted tiles plus a line of text by the cursor) before anything is built.

use super::*;
use crate::sim::command::{Command as SimCommand, Refusal};
use crate::sim::economy::Money;
use crate::sim::roads::{Owner, Tile, l_path};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Tool {
    Inspect,
    Road,
    Stop,
    Bulldoze,
}

impl Tool {
    pub(super) const ALL: [Tool; 4] = [Tool::Inspect, Tool::Road, Tool::Stop, Tool::Bulldoze];

    pub(super) fn name(self) -> &'static str {
        match self {
            Tool::Inspect => "INSPECT",
            Tool::Road => "BUILD ROAD",
            Tool::Stop => "BUS STOP",
            Tool::Bulldoze => "BULLDOZE",
        }
    }

    pub(super) fn icon(self) -> Icon {
        match self {
            Tool::Inspect => Icon::Pointer,
            Tool::Road => Icon::Road,
            Tool::Stop => Icon::Stop,
            Tool::Bulldoze => Icon::Bulldoze,
        }
    }

    /// The number key that picks it.
    pub(super) fn key(self) -> usize {
        Tool::ALL.iter().position(|&t| t == self).unwrap() + 1
    }

    /// What to do with the mouse, shown on the toolbar tooltip.
    pub(super) fn hint(self) -> &'static str {
        match self {
            Tool::Inspect => "CLICK TO SEE DETAILS, DRAG TO PAN",
            Tool::Road => "DRAG, OR CLICK POINT TO POINT. RIGHT-CLICK ENDS",
            Tool::Stop => "CLICK A STRAIGHT ROAD. THE SQUARE SHOWS WHO IT SERVES",
            Tool::Bulldoze => "CLICK A STOP, OR DRAG OVER YOUR ROADS",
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

#[derive(Clone, Debug)]
pub(super) struct ToolState {
    pub(super) tool: Tool,
    /// Road tool: where the next segment starts (the end of the road so far).
    pub(super) anchor: Option<Tile>,
    /// The left button went down over the world on this tile.
    pub(super) pressed: Option<Tile>,
    /// The press began a new road chain (rather than continuing one).
    pub(super) began_chain: bool,
}

impl ToolState {
    pub(super) fn new() -> Self {
        Self {
            tool: Tool::Inspect,
            anchor: None,
            pressed: None,
            began_chain: false,
        }
    }

    pub(super) fn select(&mut self, tool: Tool) {
        *self = Self::new();
        self.tool = tool;
    }

    /// Backs out one step: an unfinished road, then the tool. False if there was
    /// nothing to back out of.
    pub(super) fn cancel(&mut self) -> bool {
        if self.anchor.is_some() || self.pressed.is_some() {
            self.anchor = None;
            self.pressed = None;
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
    /// The current tool's preview at the hovered tile, if any.
    pub(super) fn preview(&self) -> Option<Preview> {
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
        self.selected = self.hover.and_then(|t| {
            if let Some(st) = self.sim.station_at(t) {
                return Some(Selection::Station(st.id));
            }
            self.sim.town_at(t).map(Selection::Town)
        });
    }

    /// Carries out a command for the player and reports the result.
    pub(super) fn act(&mut self, cmd: SimCommand) -> Result<Money, Refusal> {
        let r = self.sim.apply(&self.world, PLAYER, &cmd);
        if let (Ok(cost), Some(t)) = (&r, self.hover)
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
            Tool::Stop => match self.act(SimCommand::BuildStation { tile: t }) {
                Ok(_) => None,
                Err(r) => Some(r.to_string()),
            },
            Tool::Bulldoze => {
                let cmd = match self.sim.station_at(t) {
                    Some(st) if t == pressed => SimCommand::RemoveStation { station: st.id },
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
