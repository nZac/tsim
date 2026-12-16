//! Signals, blocks and path reservation: the layer that keeps trains apart.
//!
//! # Model
//!
//! * A **signal** stands on a link of a tile and faces trains entering the
//!   tile: its key is a `TrackNode` `(tile, heading)`, the node a train has
//!   when it has just crossed the signal. It needs the link behind it
//!   (`heading.opposite()`) and a way on (`exits` not empty). Signals are
//!   **one-way**: a train may cross a signalled link only in the direction
//!   the signal faces, unless a second signal faces the other way.
//! * A **block** is a set of tiles joined by links no signal stands on. A
//!   link is cut if a signal faces either way along it. A junction tile
//!   (switch, diamond) is one tile, so it is always inside one block. With
//!   no signals the whole connected network is one block.
//! * **Block signals** (`SignalKind::Block`) hand a train the *whole* block
//!   ahead or nothing: it stops at red until no other train holds any tile
//!   of it. **Path signals** (`SignalKind::Path`) hand it only the tiles of
//!   the path it asks for, so several trains may share a block when their
//!   paths don't touch; a junction tile is always taken whole.
//! * A **reservation** is a set of tiles held by one train. The unit is the
//!   tile, so two trains can never overlap, whichever way they run: a
//!   train's body, its path, a reversal on a dead end and a diamond crossing
//!   are all just tiles held. Nothing here moves trains; it only says
//!   whether they may.
//!
//! # Using it (trains)
//!
//! A train holds the tiles under it and ahead of it. Each time it needs more
//! road it calls [`RailState::try_reserve`] with its route from its current
//! node (`path[0]`) as far ahead as it wants to commit, and moves only over
//! tiles it holds. `Err` means stop (before the signal, or at the end of
//! what it holds) and ask again later. As the tail clears a tile, the train
//! calls [`RailState::release`]; a sold or crashed train, `release_all`.
//! [`RailState::aspect`] is a cheap red/green for drawing lights. Where a
//! train may turn round is `reverse_at` (dead ends by default; stations
//! can pass their own rule to `try_reserve_with`). Look a signal up with
//! [`RailState::signal`].
//!
//! Exclusivity holds by construction: `held` maps each tile to at most one
//! train, and `try_reserve` takes all its tiles or none. It cannot prevent
//! a deadlock (two trains each holding what the other needs); ask for a
//! long enough path, to the next place a train can wait, to avoid that.
//!
//! Storage is `RailState::sig`: signals and held tiles, ordered maps, saved
//! behind `#[serde(default)]`. Removing track drops its signals; held tiles
//! of removed track are the trains' to release.

use super::graph::TrackNode;
use super::{Dir8, RailState};
use crate::sim::Sim;
use crate::sim::command::Refusal;
use crate::sim::company::CompanyId;
use crate::sim::economy::{Money, Price};
use crate::sim::grid::Tile;
use crate::sim::vehicles::VehicleId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Who holds a reservation: the train's vehicle id.
pub type TrainId = VehicleId;

/// What a signal does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    /// Reserves the whole block ahead.
    Block,
    /// Reserves just the path asked for, so a block can be shared.
    Path,
}

impl SignalKind {
    pub fn name(self) -> &'static str {
        match self {
            SignalKind::Block => "BLOCK SIGNAL",
            SignalKind::Path => "PATH SIGNAL",
        }
    }
}

/// A signal's light.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Aspect {
    Red,
    Green,
}

/// Why a reservation failed. Nothing is held after an `Err`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReserveError {
    /// The path is empty.
    Empty,
    /// `path[index]` doesn't follow from `path[index - 1]` along the track
    /// (or a reversal isn't allowed there).
    Disconnected { index: usize },
    /// `path[index]` crosses a signal from behind.
    AgainstSignal { index: usize },
    /// `tile` is held by another train.
    Held { tile: Tile, by: TrainId },
}

/// The tiles of each block, by id. Block ids are numbered by the least tile
/// in each block, so they are the same on every machine.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(dead_code)] // for signal drawing and tools (rail-ui)
pub struct Blocks {
    of: BTreeMap<Tile, usize>,
    tiles: Vec<Vec<Tile>>,
}

#[allow(dead_code)] // for signal drawing and tools (rail-ui)
impl Blocks {
    pub fn count(&self) -> usize {
        self.tiles.len()
    }

    /// The block a track tile is in.
    pub fn id_of(&self, t: Tile) -> Option<usize> {
        self.of.get(&t).copied()
    }

    /// The tiles of a block, in tile order.
    pub fn tiles(&self, id: usize) -> &[Tile] {
        &self.tiles[id]
    }
}

/// Signals and reservations. Ordered maps, so walking them is deterministic.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SignalState {
    signals: BTreeMap<TrackNode, SignalKind>,
    held: BTreeMap<Tile, TrainId>,
}

impl SignalState {
    pub fn is_empty(&self) -> bool {
        self.signals.is_empty() && self.held.is_empty()
    }

    /// Track on `t` is gone: its signals and (stale) holds go.
    pub(super) fn drop_tile(&mut self, t: Tile) {
        self.signals.retain(|n, _| n.0 != t);
        self.held.remove(&t);
    }

    /// `t` now has `links`: signals whose link behind is gone go.
    pub(super) fn drop_unlinked(&mut self, t: Tile, links: u8) {
        self.signals
            .retain(|n, _| n.0 != t || links & n.1.opposite().bit() != 0);
    }
}

/// Saved form of `SignalState`.
#[derive(Serialize, Deserialize, Default)]
struct SignalFile {
    /// `[x, z, heading, kind]` per signal.
    #[serde(default)]
    signals: Vec<(u32, u32, Dir8, SignalKind)>,
    /// `[x, z, train]` per held tile.
    #[serde(default)]
    held: Vec<(u32, u32, TrainId)>,
}

impl Serialize for SignalState {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        SignalFile {
            signals: self
                .signals
                .iter()
                .map(|(&((x, z), h), &k)| (x, z, h, k))
                .collect(),
            held: self.held.iter().map(|(&(x, z), &v)| (x, z, v)).collect(),
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for SignalState {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let f = SignalFile::deserialize(d)?;
        Ok(SignalState {
            signals: f
                .signals
                .into_iter()
                .map(|(x, z, h, k)| (((x, z), h), k))
                .collect(),
            held: f.held.into_iter().map(|(x, z, v)| ((x, z), v)).collect(),
        })
    }
}

/// The neighbour of `t` in direction `d` (no world size needed: an
/// off-world neighbour simply has no track).
fn neighbour(t: Tile, d: Dir8) -> Option<Tile> {
    let (dx, dz) = d.offset();
    let (x, z) = (t.0 as i64 + dx, t.1 as i64 + dz);
    (x >= 0 && z >= 0).then_some((x as u32, z as u32))
}

impl RailState {
    // ---- signals ----

    /// The signal facing trains that have just entered `node.0` heading
    /// `node.1`.
    pub fn signal(&self, node: TrackNode) -> Option<SignalKind> {
        self.sig.signals.get(&node).copied()
    }

    /// Every signal, in node order.
    pub fn signals(&self) -> impl Iterator<Item = (TrackNode, SignalKind)> + '_ {
        self.sig.signals.iter().map(|(&n, &k)| (n, k))
    }

    /// Whether a signal could stand at `node`: the link behind is there and
    /// a train can go on from it.
    pub fn signal_site(&self, node: TrackNode) -> bool {
        self.connects(node.0, node.1.opposite()) && self.exits(node.0, node.1).next().is_some()
    }

    pub(in crate::sim) fn set_signal(&mut self, node: TrackNode, kind: SignalKind) {
        if self.signal_site(node) {
            self.sig.signals.insert(node, kind);
        }
    }

    pub(in crate::sim) fn clear_signal(&mut self, node: TrackNode) {
        self.sig.signals.remove(&node);
    }

    // ---- blocks ----

    /// Whether the link from `t` along `d` is a block boundary: a signal
    /// faces either way along it.
    pub fn cut(&self, t: Tile, d: Dir8) -> bool {
        self.signal((t, d.opposite())).is_some()
            || neighbour(t, d).is_some_and(|n| self.signal((n, d)).is_some())
    }

    /// Whether the link `t -> d` joins two tiles of one block.
    fn open(&self, t: Tile, d: Dir8) -> Option<Tile> {
        let n = neighbour(t, d)?;
        (self.connects(t, d) && self.connects(n, d.opposite()) && !self.cut(t, d)).then_some(n)
    }

    /// The tiles of the block `t` is in, in tile order; empty without track.
    pub fn block_tiles(&self, t: Tile) -> Vec<Tile> {
        if !self.has(t) {
            return Vec::new();
        }
        let mut seen = BTreeSet::from([t]);
        let mut todo = vec![t];
        while let Some(a) = todo.pop() {
            for d in Dir8::in_bits(self.links(a)) {
                if let Some(n) = self.open(a, d)
                    && seen.insert(n)
                {
                    todo.push(n);
                }
            }
        }
        seen.into_iter().collect()
    }

    /// Every block of the network.
    #[allow(dead_code)] // for signal drawing and tools (rail-ui)
    pub fn blocks(&self) -> Blocks {
        let mut b = Blocks::default();
        for (t, _) in self.tiles() {
            if b.of.contains_key(&t) {
                continue;
            }
            let id = b.tiles.len();
            let tiles = self.block_tiles(t);
            for &n in &tiles {
                b.of.insert(n, id);
            }
            b.tiles.push(tiles);
        }
        b
    }

    // ---- reservations ----

    /// The train holding `t`, if any.
    pub fn held_by(&self, t: Tile) -> Option<TrainId> {
        self.sig.held.get(&t).copied()
    }

    /// The tiles a train holds, in tile order.
    pub fn held_tiles(&self, train: TrainId) -> Vec<Tile> {
        self.sig
            .held
            .iter()
            .filter(|&(_, &v)| v == train)
            .map(|(&t, _)| t)
            .collect()
    }

    /// Every held tile with its train, in tile order.
    #[allow(dead_code)] // for signal drawing and tools (rail-ui)
    pub fn held(&self) -> impl Iterator<Item = (Tile, TrainId)> + '_ {
        self.sig.held.iter().map(|(&t, &v)| (t, v))
    }

    /// The light for a train about to cross the signal at `node`: `Green`
    /// where there is no signal. A block signal is red while any other train
    /// holds a tile of the block ahead; a path signal while another train
    /// holds the tile itself. (The full answer for a particular path is
    /// `try_reserve`; this is for drawing lights and quick checks.)
    pub fn aspect(&self, node: TrackNode, train: Option<TrainId>) -> Aspect {
        let others = |t: Tile| self.held_by(t).is_some_and(|h| Some(h) != train);
        let red = match self.signal(node) {
            None => false,
            Some(SignalKind::Path) => others(node.0),
            Some(SignalKind::Block) => self.block_tiles(node.0).into_iter().any(others),
        };
        if red { Aspect::Red } else { Aspect::Green }
    }

    /// Where a train may turn round: at a dead end (one link).
    pub fn dead_end(&self, t: Tile) -> bool {
        self.links(t).count_ones() == 1
    }

    /// The node a train at `node` has after turning round on the spot.
    pub fn reversed(node: TrackNode) -> TrackNode {
        (node.0, node.1.opposite())
    }

    /// `try_reserve_with`, turning round at dead ends only.
    pub fn try_reserve(
        &mut self,
        train: TrainId,
        path: &[TrackNode],
    ) -> Result<usize, ReserveError> {
        let need = self.needed(path, &|t| self.dead_end(t))?;
        self.commit(train, need)
    }

    /// Holds, for `train`, every tile it needs to run `path`, or nothing.
    /// `path[0]` is where the train is now; the rest are consecutive nodes
    /// ahead: each a link `exits` allows, or a reversal on the same tile
    /// (`(t, h)` then `(t, h.opposite())`) where `reverse_at(t)`. Returns how
    /// many tiles were newly held (tiles it already holds cost nothing).
    ///
    /// Tiles needed: those of the path; plus, where the path crosses a
    /// block signal (`path[i]`, `i > 0`, carries one), the whole block
    /// beyond it. Crossing a signal from behind is refused.
    pub fn try_reserve_with(
        &mut self,
        train: TrainId,
        path: &[TrackNode],
        reverse_at: &dyn Fn(Tile) -> bool,
    ) -> Result<usize, ReserveError> {
        let need = self.needed(path, reverse_at)?;
        self.commit(train, need)
    }

    /// Holds `need` for `train` if no other train holds any of it.
    fn commit(&mut self, train: TrainId, need: BTreeSet<Tile>) -> Result<usize, ReserveError> {
        for &t in &need {
            if let Some(by) = self.held_by(t)
                && by != train
            {
                return Err(ReserveError::Held { tile: t, by });
            }
        }
        let before = self.sig.held.len();
        for t in need {
            self.sig.held.insert(t, train);
        }
        Ok(self.sig.held.len() - before)
    }

    /// The tiles `try_reserve_with` would hold for this path: checks the
    /// path only, not who holds what.
    pub fn needed(
        &self,
        path: &[TrackNode],
        reverse_at: &dyn Fn(Tile) -> bool,
    ) -> Result<BTreeSet<Tile>, ReserveError> {
        let first = path.first().ok_or(ReserveError::Empty)?;
        let mut need = BTreeSet::new();
        if !self.has(first.0) {
            return Err(ReserveError::Disconnected { index: 0 });
        }
        need.insert(first.0);
        for (i, w) in path.windows(2).enumerate() {
            let index = i + 1;
            let ((t, h), next @ (n, l)) = (w[0], w[1]);
            if t == n {
                // Turning round on the spot.
                if l != h.opposite() || !reverse_at(t) {
                    return Err(ReserveError::Disconnected { index });
                }
                continue;
            }
            if neighbour(t, l) != Some(n) || !self.exits(t, h).any(|e| e == l) {
                return Err(ReserveError::Disconnected { index });
            }
            if self.cut(t, l) {
                match self.signal(next) {
                    None => return Err(ReserveError::AgainstSignal { index }),
                    Some(SignalKind::Block) => need.extend(self.block_tiles(n)),
                    Some(SignalKind::Path) => {}
                }
            }
            need.insert(n);
        }
        Ok(need)
    }

    /// Lets go of these tiles if `train` holds them (others' are untouched).
    pub fn release(&mut self, train: TrainId, tiles: &[Tile]) {
        for t in tiles {
            if self.held_by(*t) == Some(train) {
                self.sig.held.remove(t);
            }
        }
    }

    /// Lets go of everything `train` holds; returns how many tiles.
    pub fn release_all(&mut self, train: TrainId) -> usize {
        let before = self.sig.held.len();
        self.sig.held.retain(|_, &mut v| v != train);
        before - self.sig.held.len()
    }
}

impl Sim {
    /// `Command::PlaceSignal`.
    pub(in crate::sim) fn quote_place_signal(
        &self,
        company: CompanyId,
        tile: Tile,
        heading: Dir8,
        kind: SignalKind,
    ) -> Result<Money, Refusal> {
        self.signal_owner(company, tile)?;
        if self.rail.kind(tile) == Some(super::TrackKind::Tram) {
            return Err(Refusal::at("TRAMS RUN WITHOUT SIGNALS", tile));
        }
        if !self.rail.signal_site((tile, heading)) {
            return Err(Refusal::at("NO ROOM FOR A SIGNAL HERE", tile));
        }
        if self.rail.signal((tile, heading)) == Some(kind) {
            return Err(Refusal::at(format!("ALREADY A {}", kind.name()), tile));
        }
        Ok(self.price(Price::Signal(kind)))
    }

    /// `Command::RemoveSignal`.
    pub(in crate::sim) fn quote_remove_signal(
        &self,
        company: CompanyId,
        tile: Tile,
        heading: Dir8,
    ) -> Result<Money, Refusal> {
        self.signal_owner(company, tile)?;
        if self.rail.signal((tile, heading)).is_none() {
            return Err(Refusal::at("NO SIGNAL HERE", tile));
        }
        Ok(self.price(Price::SignalRemove))
    }

    fn signal_owner(&self, company: CompanyId, tile: Tile) -> Result<(), Refusal> {
        match self.rail.owner(tile) {
            None => Err(Refusal::at("NO TRACK HERE", tile)),
            Some(id) if id != company => {
                let name = &self.company(id).name;
                Err(Refusal::at(format!("OWNED BY {name}"), tile))
            }
            Some(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
