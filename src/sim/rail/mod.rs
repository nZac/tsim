//! Rail track: its own per-tile layer, beside roads rather than instead of
//! them. The design (pieces, the search graph, and how signals, platforms and
//! trams attach) is in `docs/ai/rail.md`.
//!
//! A tile's track is a set of **links**, one bit per direction of eight
//! (`Dir8`): a half-track from the tile's centre to the middle of a side
//! (N, E, S, W) or to a corner (the diagonals). A link is always stored on
//! both tiles it joins. Two links on one tile make a **piece** a train can run
//! along when they are at least 135 degrees apart: straight across, or a
//! gentle 45 degree curve (`joins`). Three or more links make a junction
//! (a switch), and two straight pieces at right angles a diamond crossing. A
//! tile with one link is a dead end with a buffer stop at its centre.
//!
//! Files: this one holds the data (`RailState`, `TrackTile`, `Dir8`); `build`
//! the commands, costs and refusals; `graph` the directional search over
//! (tile, heading) for trains; `plan` the planner for new track.

mod build;
pub mod graph;
mod monorail;
mod plan;
pub(in crate::sim) mod rival;
pub mod signals;
pub mod train;
mod trains;

pub use plan::track_lines;
pub use signals::{SignalKind, SignalState};
#[allow(unused_imports)] // the UI's way to the train API (rail-ui)
pub use train::{CarKind, Train};
#[allow(unused_imports)]
pub use trains::{CarView, TrainStatus, TrainView};

use super::company::CompanyId;
use super::grid::{Dir, Tile};
use crate::world::World;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What runs on a track. Only heavy rail can be built yet; trams (on road
/// tiles) and monorail come later.
#[derive(
    Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    #[default]
    Heavy,
    Tram,
    Monorail,
}

impl TrackKind {
    pub fn name(self) -> &'static str {
        match self {
            TrackKind::Heavy => "RAIL",
            TrackKind::Tram => "TRAM TRACK",
            TrackKind::Monorail => "MONORAIL",
        }
    }

    /// Whether companies can build it yet.
    pub fn buildable(self) -> bool {
        matches!(
            self,
            TrackKind::Heavy | TrackKind::Monorail | TrackKind::Tram
        )
    }

    /// The sharpest turn two links on one tile may make and still be a piece,
    /// in eighths of a turn between the links: 3 (a 45 degree curve) for
    /// heavy rail; 2 (a 90 degree street corner) for trams.
    fn min_turn(self) -> u8 {
        match self {
            TrackKind::Tram => 2,
            _ => 3,
        }
    }

    /// Whether two links on one tile make a piece a train can run along:
    /// straight (180 degrees apart) or a gentle curve (135 degrees); for tram
    /// track also a street corner (90 degrees).
    pub fn joins(self, a: Dir8, b: Dir8) -> bool {
        Dir8::turn(a, b) >= self.min_turn()
    }
}

/// The eight directions a link can point, clockwise from north (north is
/// towards -z, east towards +x). Diagonals point at a tile's corners.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Dir8 {
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
    NW,
}

impl Dir8 {
    pub const ALL: [Dir8; 8] = [
        Dir8::N,
        Dir8::NE,
        Dir8::E,
        Dir8::SE,
        Dir8::S,
        Dir8::SW,
        Dir8::W,
        Dir8::NW,
    ];

    pub fn bit(self) -> u8 {
        1 << self as u8
    }

    /// Turned clockwise by `eighths` eighths of a turn (negative: anticlockwise).
    pub fn rotate(self, eighths: i32) -> Dir8 {
        Dir8::ALL[(self as i32 + eighths).rem_euclid(8) as usize]
    }

    pub fn opposite(self) -> Dir8 {
        self.rotate(4)
    }

    pub fn diagonal(self) -> bool {
        self as u8 % 2 == 1
    }

    pub fn offset(self) -> (i64, i64) {
        match self {
            Dir8::N => (0, -1),
            Dir8::NE => (1, -1),
            Dir8::E => (1, 0),
            Dir8::SE => (1, 1),
            Dir8::S => (0, 1),
            Dir8::SW => (-1, 1),
            Dir8::W => (-1, 0),
            Dir8::NW => (-1, -1),
        }
    }

    /// Centre-to-centre length of a link this way, in tiles.
    pub fn length(self) -> f32 {
        if self.diagonal() {
            std::f32::consts::SQRT_2
        } else {
            1.0
        }
    }

    /// The direction from `a` to `b`, if they are neighbours (diagonals count).
    pub fn between(a: Tile, b: Tile) -> Option<Dir8> {
        let d = (b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64);
        Dir8::ALL.into_iter().find(|dir| dir.offset() == d)
    }

    /// The angle between two directions in eighths of a turn, 0 to 4.
    pub fn turn(a: Dir8, b: Dir8) -> u8 {
        let d = (b as i32 - a as i32).rem_euclid(8) as u8;
        d.min(8 - d)
    }

    pub fn from_dir(d: Dir) -> Dir8 {
        match d {
            Dir::N => Dir8::N,
            Dir::E => Dir8::E,
            Dir::S => Dir8::S,
            Dir::W => Dir8::W,
        }
    }

    /// The links in a bit set, clockwise from north.
    pub fn in_bits(bits: u8) -> impl Iterator<Item = Dir8> {
        Dir8::ALL.into_iter().filter(move |d| bits & d.bit() != 0)
    }
}

/// The neighbour of `t` in direction `d`, if inside a world of `size` tiles.
pub fn step8(t: Tile, d: Dir8, size: u32) -> Option<Tile> {
    let (dx, dz) = d.offset();
    let (x, z) = (t.0 as i64 + dx, t.1 as i64 + dz);
    (x >= 0 && z >= 0 && x < size as i64 && z < size as i64).then_some((x as u32, z as u32))
}

/// The pieces a set of links makes, each pair once (`a < b`).
pub fn pieces(links: u8) -> impl Iterator<Item = (Dir8, Dir8)> {
    pieces_of(TrackKind::Heavy, links)
}

/// `pieces` for a kind of track.
pub fn pieces_of(kind: TrackKind, links: u8) -> impl Iterator<Item = (Dir8, Dir8)> {
    Dir8::in_bits(links).flat_map(move |a| {
        Dir8::in_bits(links)
            .filter(move |&b| b > a && kind.joins(a, b))
            .map(move |b| (a, b))
    })
}

/// Links in a set that join no other link: track that ends at the centre.
/// A single link is a dead end; in a bigger set it is a stub.
pub fn loose_links(links: u8) -> impl Iterator<Item = Dir8> {
    loose_links_of(TrackKind::Heavy, links)
}

/// `loose_links` for a kind of track.
pub fn loose_links_of(kind: TrackKind, links: u8) -> impl Iterator<Item = Dir8> {
    Dir8::in_bits(links).filter(move |&a| Dir8::in_bits(links).all(|b| !kind.joins(a, b)))
}

/// A tile's links make sense: one link (a dead end), or every link joins at
/// least one other.
pub fn links_valid(links: u8) -> bool {
    links_valid_for(TrackKind::Heavy, links)
}

/// `links_valid` for a kind of track.
pub fn links_valid_for(kind: TrackKind, links: u8) -> bool {
    links.count_ones() <= 1 || loose_links_of(kind, links).next().is_none()
}

/// The track on one tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackTile {
    /// One bit per `Dir8` link.
    pub links: u8,
    pub owner: CompanyId,
    pub kind: TrackKind,
}

/// Every track tile. Sparse (most of the world has none), and ordered, so
/// walking it is deterministic.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "RailFile", into = "RailFile")]
pub struct RailState {
    tracks: BTreeMap<Tile, TrackTile>,
    /// Signals and train reservations (`signals.rs`).
    pub(super) sig: SignalState,
}

impl RailState {
    pub fn get(&self, t: Tile) -> Option<&TrackTile> {
        self.tracks.get(&t)
    }

    pub fn has(&self, t: Tile) -> bool {
        self.tracks.contains_key(&t)
    }

    /// The link bits of a tile; 0 if it has no track.
    pub fn links(&self, t: Tile) -> u8 {
        self.get(t).map_or(0, |k| k.links)
    }

    pub fn connects(&self, t: Tile, d: Dir8) -> bool {
        self.links(t) & d.bit() != 0
    }

    pub fn owner(&self, t: Tile) -> Option<CompanyId> {
        self.get(t).map(|k| k.owner)
    }

    /// The kind of track on a tile, if any.
    pub fn kind(&self, t: Tile) -> Option<TrackKind> {
        self.get(t).map(|k| k.kind)
    }

    /// Every track tile, row by row (z, then x... by tile order).
    pub fn tiles(&self) -> impl Iterator<Item = (Tile, &TrackTile)> + '_ {
        self.tracks.iter().map(|(&t, k)| (t, k))
    }

    /// Number of track tiles a company owns.
    pub fn count_owned(&self, id: CompanyId) -> usize {
        self.tracks.values().filter(|k| k.owner == id).count()
    }

    /// The ways out of `t` for a train at its centre travelling `heading`:
    /// links that make a piece with the one behind it (whether or not that
    /// link exists, so a train can start from a dead end).
    pub fn exits(&self, t: Tile, heading: Dir8) -> impl Iterator<Item = Dir8> {
        let back = heading.opposite();
        let kind = self.get(t).map_or(TrackKind::Heavy, |k| k.kind);
        Dir8::in_bits(self.links(t)).filter(move |&l| kind.joins(l, back))
    }

    /// The direction of a plain straight tile (exactly two opposite links),
    /// the shorter of the two: platforms and signals sit on these.
    pub fn straight(&self, t: Tile) -> Option<Dir8> {
        let links = self.links(t);
        Dir8::ALL[..4]
            .iter()
            .copied()
            .find(|d| links == d.bit() | d.opposite().bit())
    }

    /// Adds a link from `a` to its neighbour `b` on both tiles, making either
    /// tile's track if new.
    pub(super) fn link(&mut self, a: Tile, b: Tile, owner: CompanyId, kind: TrackKind) {
        let Some(d) = Dir8::between(a, b) else { return };
        for (t, bit) in [(a, d.bit()), (b, d.opposite().bit())] {
            self.tracks
                .entry(t)
                .or_insert(TrackTile {
                    links: 0,
                    owner,
                    kind,
                })
                .links |= bit;
        }
    }

    /// Takes the track off a tile and unhooks its neighbours from it;
    /// neighbours left with no links lose their track too.
    pub(super) fn remove(&mut self, t: Tile) {
        let Some(k) = self.tracks.remove(&t) else {
            return;
        };
        self.sig.drop_tile(t);
        for d in Dir8::in_bits(k.links) {
            let (dx, dz) = d.offset();
            let n = ((t.0 as i64 + dx) as u32, (t.1 as i64 + dz) as u32);
            if let Some(nk) = self.tracks.get_mut(&n) {
                nk.links &= !d.opposite().bit();
                let links = nk.links;
                if links == 0 {
                    self.tracks.remove(&n);
                }
                self.sig.drop_unlinked(n, links);
            }
        }
    }
}

/// How steep a link from `a` in direction `d` is: rise over run between the
/// two tile centres (a ratio, so the same in metres or tiles).
pub fn grade(world: &World, a: Tile, d: Dir8) -> f32 {
    let (dx, dz) = d.offset();
    let (x, z) = (a.0 as f32 + 0.5, a.1 as f32 + 0.5);
    let rise = world.height_at(x + dx as f32, z + dz as f32) - world.height_at(x, z);
    let run = d.length();
    let s = world.scale();
    s.metres(rise.abs()) / s.metres(run)
}

/// The diagonal link that would cross a diagonal link from `a` going `d` at
/// their shared corner: its tile and direction. `None` for straight links or
/// at the world's edge.
pub fn crossing_diagonal(a: Tile, d: Dir8) -> Option<(Tile, Dir8)> {
    if !d.diagonal() {
        return None;
    }
    let (dx, dz) = d.offset();
    let x = a.0 as i64 + dx;
    if x < 0 {
        return None;
    }
    let other = Dir8::ALL
        .into_iter()
        .find(|o| o.offset() == (-dx, dz))
        .expect("a diagonal");
    Some(((x as u32, a.1), other))
}

/// Saved form: only the tiles with track.
#[derive(Serialize, Deserialize)]
struct RailFile {
    /// `[x, z, links, owner, kind]` per track tile.
    tracks: Vec<(u32, u32, u8, CompanyId, TrackKind)>,
    #[serde(default, skip_serializing_if = "SignalState::is_empty")]
    signals: SignalState,
}

impl From<RailState> for RailFile {
    fn from(r: RailState) -> Self {
        RailFile {
            tracks: r
                .tracks
                .into_iter()
                .map(|((x, z), k)| (x, z, k.links, k.owner, k.kind))
                .collect(),
            signals: r.sig,
        }
    }
}

impl From<RailFile> for RailState {
    fn from(f: RailFile) -> Self {
        let tracks = f
            .tracks
            .into_iter()
            .filter(|t| t.2 != 0)
            .map(|(x, z, links, owner, kind)| ((x, z), TrackTile { links, owner, kind }))
            .collect();
        RailState {
            tracks,
            sig: f.signals,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_turn_and_measure() {
        assert_eq!(Dir8::N.opposite(), Dir8::S);
        assert_eq!(Dir8::NW.rotate(1), Dir8::N);
        assert_eq!(Dir8::N.rotate(-1), Dir8::NW);
        assert_eq!(Dir8::turn(Dir8::N, Dir8::SW), 3);
        assert_eq!(Dir8::turn(Dir8::W, Dir8::NE), 3);
        assert_eq!(Dir8::between((3, 3), (4, 2)), Some(Dir8::NE));
        assert_eq!(Dir8::between((3, 3), (5, 3)), None);
        assert!(Dir8::NE.diagonal() && !Dir8::E.diagonal());
        assert_eq!(step8((0, 0), Dir8::NW, 4), None);
        assert_eq!(step8((0, 0), Dir8::SE, 4), Some((1, 1)));
    }

    #[test]
    fn pieces_are_straights_and_gentle_curves() {
        // All twelve: four straights and eight curves.
        assert_eq!(pieces(0xFF).count(), 12);
        let ew = Dir8::E.bit() | Dir8::W.bit();
        assert_eq!(pieces(ew).collect::<Vec<_>>(), vec![(Dir8::E, Dir8::W)]);
        // A right angle is no piece: both links are loose.
        let ne = Dir8::N.bit() | Dir8::E.bit();
        assert_eq!(pieces(ne).count(), 0);
        assert!(!links_valid(ne));
        // A switch: W to E, and W to NE.
        let switch = ew | Dir8::NE.bit();
        assert_eq!(pieces(switch).count(), 2);
        assert!(links_valid(switch));
        assert!(links_valid(Dir8::S.bit()), "a dead end");
        // A diamond crossing joins nothing across.
        let diamond = ew | Dir8::N.bit() | Dir8::S.bit();
        assert_eq!(pieces(diamond).count(), 2);
    }

    #[test]
    fn links_are_kept_on_both_tiles_and_removed_from_both() {
        let mut r = RailState::default();
        r.link((2, 2), (3, 2), 0, TrackKind::Heavy);
        r.link((3, 2), (4, 1), 0, TrackKind::Heavy);
        assert!(r.connects((2, 2), Dir8::E) && r.connects((3, 2), Dir8::W));
        assert!(r.connects((3, 2), Dir8::NE) && r.connects((4, 1), Dir8::SW));
        // A train heading east through (3,2) leaves north-east.
        let out: Vec<_> = r.exits((3, 2), Dir8::E).collect();
        assert_eq!(out, vec![Dir8::NE]);
        let back: Vec<_> = r.exits((3, 2), Dir8::W).collect();
        assert_eq!(
            back,
            vec![Dir8::W],
            "the curve doesn't lead west-north-east"
        );
        r.remove((3, 2));
        assert!(!r.has((3, 2)) && !r.has((2, 2)) && !r.has((4, 1)));
    }

    #[test]
    fn saves_only_track_tiles() {
        let mut r = RailState::default();
        r.link((5, 6), (6, 6), 2, TrackKind::Heavy);
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(json, r#"{"tracks":[[5,6,4,2,"heavy"],[6,6,64,2,"heavy"]]}"#);
        let back: RailState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, r);
        assert_eq!(back.straight((5, 6)), None, "a dead end, not straight");
    }

    #[test]
    fn diagonals_cross_at_corners() {
        assert_eq!(
            crossing_diagonal((3, 3), Dir8::NE),
            Some(((4, 3), Dir8::NW))
        );
        assert_eq!(
            crossing_diagonal((3, 3), Dir8::SW),
            Some(((2, 3), Dir8::SE))
        );
        assert_eq!(crossing_diagonal((3, 3), Dir8::E), None);
    }
}
