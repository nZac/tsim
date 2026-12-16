//! Building and removing track: `Command::BuildTrack` / `RemoveTrack`, their
//! costs and refusals, and the rule for roads crossing track.

use super::{Dir8, TrackKind, crossing_diagonal, grade, links_valid_for, step8};
use crate::sim::Sim;
use crate::sim::command::Refusal;
use crate::sim::company::CompanyId;
use crate::sim::economy::{Money, Price};
use crate::sim::grid::{Dir, Tile};
use crate::world::World;
use std::collections::BTreeMap;

/// Steepest a link may climb: rise over run between tile centres. Terrain
/// heights are exaggerated, so this is far above real railway grades; it
/// keeps track off hillsides and lets it follow valleys.
pub const MAX_GRADE: f32 = 0.25;
/// Steepest tile track can be laid on (height difference across its corners,
/// as for roads), however the track runs over it.
pub const MAX_TILE_SLOPE: f32 = 0.75;

const AXIS_NS: u8 = (1 << Dir::N as u8) | (1 << Dir::S as u8);
const AXIS_EW: u8 = (1 << Dir::E as u8) | (1 << Dir::W as u8);

impl Sim {
    /// Whether track can start on tile `t` for `company`: inside the world,
    /// dry, not too steep, no building or stop, and any track there is the
    /// company's own and of the same kind. Roads are allowed here; whether the
    /// track may cross them is checked against the finished links.
    fn track_site(
        &self,
        world: &World,
        company: CompanyId,
        kind: TrackKind,
        t: Tile,
    ) -> Result<(), Refusal> {
        if !world.contains(t.0 as i64, t.1 as i64) {
            return Err(Refusal::at("OUTSIDE THE WORLD", t));
        }
        let here = self.tile_use(t);
        if let Some(k) = self.rail.get(t) {
            if k.owner != company {
                let name = &self.company(k.owner).name;
                return Err(Refusal::at(format!("OWNED BY {name}"), t));
            }
            if k.kind != kind {
                return Err(Refusal::at(format!("{} IN THE WAY", k.kind.name()), t));
            }
            return Ok(());
        }
        if kind == TrackKind::Tram {
            // Tram track goes in an existing road, stops and all: the road
            // already passed these checks.
            return if here.road {
                Ok(())
            } else {
                Err(Refusal::at("TRAM TRACK GOES ON ROADS", t))
            };
        }
        if world.tile_is_wet(t.0, t.1) {
            return Err(Refusal::at("WATER", t));
        }
        if here.building() {
            return Err(Refusal::at("BUILDING IN THE WAY", t));
        }
        if here.station.is_some() {
            return Err(Refusal::at("STOP IN THE WAY", t));
        }
        if world.tile_slope(t.0, t.1) > kind.max_tile_slope() {
            return Err(Refusal::at("TOO STEEP", t));
        }
        Ok(())
    }

    /// What new track on a tile costs before its length: the earthworks for
    /// its slope (0 if the tile already has track), or why it can't go there.
    /// Used by previews and the planner.
    pub fn track_tile_cost(
        &self,
        world: &World,
        company: CompanyId,
        t: Tile,
    ) -> Result<Money, Refusal> {
        self.track_tile_cost_of(world, company, TrackKind::Heavy, t)
    }

    /// `track_tile_cost` for track of `kind`.
    pub fn track_tile_cost_of(
        &self,
        world: &World,
        company: CompanyId,
        kind: TrackKind,
        t: Tile,
    ) -> Result<Money, Refusal> {
        self.track_site(world, company, kind, t)?;
        if self.rail.has(t) {
            return Ok(0);
        }
        if !kind.elevated() && self.roads.has(t) && !crossable_road(self.roads.links(t)) {
            return Err(Refusal::at("ROAD IN THE WAY", t));
        }
        Ok(self.slope_cost(world, kind, t))
    }

    fn slope_cost(&self, world: &World, kind: TrackKind, t: Tile) -> Money {
        let p = match kind {
            TrackKind::Monorail => Price::MonoSlope,
            _ => Price::RailSlope,
        };
        (world.tile_slope(t.0, t.1) * self.price(p) as f32).round() as Money
    }

    /// The links a path would add, per tile (only links not already there).
    fn new_links(&self, path: &[Tile]) -> BTreeMap<Tile, u8> {
        let mut added: BTreeMap<Tile, u8> = BTreeMap::new();
        for w in path.windows(2) {
            let Some(d) = Dir8::between(w[0], w[1]) else {
                continue;
            };
            for (t, l) in [(w[0], d), (w[1], d.opposite())] {
                if !self.rail.connects(t, l) {
                    *added.entry(t).or_default() |= l.bit();
                }
            }
        }
        added
    }

    /// Whether a tile's finished links fit with what else is on it: links
    /// that make sense together, and on a road only a level crossing (one
    /// straight track at right angles to a straight road).
    fn check_links(&self, t: Tile, links: u8, kind: TrackKind) -> Result<(), Refusal> {
        if !links_valid_for(kind, links) {
            return Err(Refusal::at("TOO SHARP A TURN", t));
        }
        if self.rail_station_at(t).is_some() {
            return Err(Refusal::at("STATION IN THE WAY", t));
        }
        if kind == TrackKind::Tram {
            // Trams follow the street: every link runs along a road link.
            let along_road =
                Dir8::in_bits(links).all(|d| dir4(d).is_some_and(|d| self.roads.connects(t, d)));
            return if along_road {
                Ok(())
            } else {
                Err(Refusal::at("TRAM TRACK FOLLOWS THE ROAD", t))
            };
        }
        // Elevated track stands over any road; pillars are all it takes.
        if self.roads.has(t) && !kind.elevated() {
            let road = self.roads.links(t);
            let ok = match crossing_axis(road) {
                Some(AXIS_NS) => links == Dir8::E.bit() | Dir8::W.bit(),
                Some(_) => links == Dir8::N.bit() | Dir8::S.bit(),
                None if road == 0 => {
                    links == Dir8::E.bit() | Dir8::W.bit() || links == Dir8::N.bit() | Dir8::S.bit()
                }
                None => false,
            };
            if !ok {
                return Err(Refusal::at("CROSS ROADS STRAIGHT, AT RIGHT ANGLES", t));
            }
        }
        Ok(())
    }

    /// `Command::BuildTrack`: the new track's cost. Links that already exist
    /// are free; new ones cost their length, plus earthworks on each new tile.
    pub(in crate::sim) fn quote_build_track(
        &self,
        world: &World,
        company: CompanyId,
        kind: TrackKind,
        path: &[Tile],
    ) -> Result<Money, Refusal> {
        if !kind.buildable() {
            return Err(Refusal::new(format!(
                "{} IS NOT AVAILABLE YET",
                kind.name()
            )));
        }
        if path.len() < 2 {
            return Err(Refusal::new("TRACK NEEDS TWO TILES OR MORE"));
        }
        let mut dirs = Vec::with_capacity(path.len() - 1);
        for w in path.windows(2) {
            let d = Dir8::between(w[0], w[1])
                .ok_or_else(|| Refusal::at("TRACK TILES MUST BE NEIGHBOURS", w[1]))?;
            dirs.push(d);
        }
        for (i, w) in dirs.windows(2).enumerate() {
            // Coming in heading w[0], leaving heading w[1].
            if !kind.joins(w[0].opposite(), w[1]) {
                return Err(Refusal::at("TOO SHARP A TURN", path[i + 1]));
            }
        }
        for &t in path {
            self.track_site(world, company, kind, t)?;
        }
        let added = self.new_links(path);
        for (&t, &bits) in &added {
            for d in Dir8::in_bits(bits) {
                let n = step8(t, d, self.size).expect("a neighbour on the path");
                if grade(world, t, d) > kind.max_grade() {
                    return Err(Refusal::at("TOO STEEP", n));
                }
                if let Some((c, cd)) = crossing_diagonal(t, d)
                    && self.rail.connects(c, cd)
                {
                    return Err(Refusal::at("TRACK IN THE WAY", c));
                }
            }
        }
        // Two new diagonals of this path crossing each other.
        for (&t, &bits) in &added {
            for d in Dir8::in_bits(bits) {
                if let Some((c, cd)) = crossing_diagonal(t, d)
                    && added.get(&c).is_some_and(|b| b & cd.bit() != 0)
                {
                    return Err(Refusal::at("TRACK IN THE WAY", c));
                }
            }
        }
        let per_km = self.price(match kind {
            TrackKind::Monorail => Price::MonoTrack,
            TrackKind::Tram => Price::TramTrack,
            _ => Price::RailTrack,
        });
        let mut cost = 0;
        for (&t, &bits) in &added {
            let links = self.rail.links(t) | bits;
            self.check_links(t, links, kind)?;
            // Each link is half its centre-to-centre length on this tile.
            let tiles: f32 = Dir8::in_bits(bits).map(|d| d.length() / 2.0).sum();
            cost += (self.scale.metres(tiles) * per_km as f32 / 1000.0).round() as Money;
            if !self.rail.has(t) && kind != TrackKind::Tram {
                cost += self.slope_cost(world, kind, t);
            }
        }
        Ok(cost)
    }

    pub(in crate::sim) fn apply_build_track(
        &mut self,
        company: CompanyId,
        kind: TrackKind,
        path: &[Tile],
    ) {
        for w in path.windows(2) {
            self.rail.link(w[0], w[1], company, kind);
        }
    }

    /// `Command::RemoveTrack`: the company's own track on these tiles.
    pub(in crate::sim) fn quote_remove_track(
        &self,
        company: CompanyId,
        tiles: &[Tile],
    ) -> Result<Money, Refusal> {
        let mut count = 0;
        let mut cost = 0;
        let mut refusal = None;
        let mut seen = std::collections::BTreeSet::new();
        for &t in tiles {
            if let Some(at) = self.station_lock_near(t)
                && self.rail.owner(t) == Some(company)
            {
                return Err(Refusal::at("STATION IN THE WAY", at));
            }
            if self.rail.owner(t) == Some(company) && self.rail.held_by(t).is_some() {
                return Err(Refusal::at("TRAIN IN THE WAY", t));
            }
            match self.rail.owner(t) {
                Some(id) if id == company => {
                    if seen.insert(t) {
                        count += 1;
                        cost += self.price(match self.rail.get(t).map(|k| k.kind) {
                            Some(TrackKind::Monorail) => Price::MonoRemove,
                            Some(TrackKind::Tram) => Price::TramRemove,
                            _ => Price::RailRemove,
                        });
                    }
                }
                Some(id) => {
                    let name = &self.company(id).name;
                    refusal = Some(Refusal::at(format!("OWNED BY {name}"), t));
                }
                None => {}
            }
        }
        if count == 0 {
            return Err(refusal.unwrap_or_else(|| Refusal::new("NO TRACK HERE")));
        }
        Ok(cost)
    }

    /// A company's yearly track upkeep (all kinds).
    pub(in crate::sim) fn track_upkeep(&self, id: CompanyId) -> Money {
        let (heavy, mono, tram) = self.rail.tiles().filter(|(_, k)| k.owner == id).fold(
            (0, 0, 0),
            |(h, m, t), (_, k)| match k.kind {
                TrackKind::Monorail => (h, m + 1, t),
                TrackKind::Tram => (h, m, t + 1),
                _ => (h + 1, m, t),
            },
        );
        heavy * self.price(Price::RailUpkeep)
            + mono * self.price(Price::MonoUpkeep)
            + tram * self.price(Price::TramUpkeep)
    }

    pub(in crate::sim) fn apply_remove_track(&mut self, company: CompanyId, tiles: &[Tile]) {
        for &t in tiles {
            if self.rail.owner(t) == Some(company) {
                self.rail.remove(t);
            }
        }
    }

    /// Road over a track tile, for `Command::BuildRoad` (tile `path[i]` has
    /// track): only a level crossing, a straight road at right angles to one
    /// straight track. Its price, or why not.
    pub fn road_over_track(
        &self,
        world: &World,
        path: &[Tile],
        i: usize,
    ) -> Result<Money, Refusal> {
        let t = path[i];
        if self.rail.kind(t) == Some(TrackKind::Tram) {
            // Tram track lies in the road: more road around it is no crossing.
            return if self.roads.has(t) {
                Ok(0)
            } else {
                Err(Refusal::at("TRAM TRACK IN THE WAY", t))
            };
        }
        if self.rail_station_at(t).is_some() {
            return Err(Refusal::at("STATION IN THE WAY", t));
        }
        // A road under a monorail is just a road: the beam is overhead.
        let under = self.rail.get(t).is_some_and(|k| k.kind.elevated());
        if under {
            return Ok(if self.roads.has(t) {
                0
            } else {
                self.road_tile_cost_flat(world, t)
            });
        }
        let mut road = self.roads.links(t);
        for j in [i.wrapping_sub(1), i + 1] {
            if let Some(d) = path.get(j).and_then(|&n| Dir::between(t, n)) {
                road |= d.bit();
            }
        }
        let track = self.rail.links(t);
        let ok = match crossing_axis(road) {
            Some(AXIS_NS) => track == Dir8::E.bit() | Dir8::W.bit(),
            Some(_) => track == Dir8::N.bit() | Dir8::S.bit(),
            None => false,
        };
        if !ok {
            return Err(Refusal::at("CROSS TRACK STRAIGHT, AT RIGHT ANGLES", t));
        }
        if self.roads.has(t) {
            return Ok(0);
        }
        Ok(self.road_tile_cost_flat(world, t))
    }

    fn road_tile_cost_flat(&self, world: &World, t: Tile) -> Money {
        self.price(Price::RoadTile)
            + (world.tile_slope(t.0, t.1) * self.price(Price::RoadSlope) as f32).round() as Money
    }
}

/// The road direction of an orthogonal link; `None` for a diagonal.
fn dir4(d: Dir8) -> Option<Dir> {
    match d {
        Dir8::N => Some(Dir::N),
        Dir8::E => Some(Dir::E),
        Dir8::S => Some(Dir::S),
        Dir8::W => Some(Dir::W),
        _ => None,
    }
}

/// The axis a road tile's links lie on (`AXIS_NS` or `AXIS_EW`), if they all
/// lie on one; `None` for bends, junctions and bare tiles.
fn crossing_axis(road: u8) -> Option<u8> {
    if road == 0 {
        None
    } else if road & !AXIS_NS == 0 {
        Some(AXIS_NS)
    } else if road & !AXIS_EW == 0 {
        Some(AXIS_EW)
    } else {
        None
    }
}

/// A road tile that track could cross: straight, a dead end, or bare.
fn crossable_road(road: u8) -> bool {
    road == 0 || crossing_axis(road).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::company::PLAYER;
    use crate::sim::economy::{RAIL_PER_KM, START_MONEY};

    /// Track along one legacy 12 m tile, at base prices.
    /// One straight link on the 6 m grid of new worlds.
    const PER_TILE: Money = RAIL_PER_KM * 6 / 1000;
    use crate::sim::grid::l_path;

    fn flat() -> (World, Sim) {
        let w = World::flat(1, 1, 0);
        let s = Sim::new(&w, 1);
        (w, s)
    }

    fn build(path: &[Tile]) -> Command {
        Command::BuildTrack {
            path: path.to_vec(),
            kind: TrackKind::Heavy,
        }
    }

    /// A row of `n` tiles going east from `a`.
    fn east(a: Tile, n: u32) -> Vec<Tile> {
        (0..n).map(|i| (a.0 + i, a.1)).collect()
    }

    /// A flat-world spot with `w` x `h` empty tiles, so towns don't interfere.
    fn open_area(s: &Sim, w: u32, h: u32) -> Tile {
        (2..s.size - w - 2)
            .flat_map(|z| (2..s.size - w - 2).map(move |x| (x, z)))
            .find(|&(x, z)| (0..h).all(|j| (0..w).all(|i| s.tile_use((x + i, z + j)).is_empty())))
            .expect("open land")
    }

    #[test]
    fn building_track_costs_its_length_and_reuse_is_free() {
        let (w, mut s) = flat();
        let a = open_area(&s, 8, 4);
        let path = east(a, 5);
        let cmd = build(&path);
        let cost = s.quote(&w, PLAYER, &cmd).unwrap();
        // Four links of 6 m on flat ground.
        assert_eq!(cost, 4 * PER_TILE);
        assert_eq!(s.apply(&w, PLAYER, &cmd), Ok(cost));
        assert_eq!(s.company(PLAYER).money, START_MONEY - cost);
        assert_eq!(s.rail.tiles().count(), 5);
        assert_eq!(s.rail.straight((a.0 + 2, a.1)), Some(Dir8::E));
        assert_eq!(s.tile_use(a).rail, Some(TrackKind::Heavy));
        assert_eq!(s.quote(&w, PLAYER, &cmd), Ok(0), "already built");
        // A diagonal link is longer.
        let diag = vec![(a.0 + 4, a.1), (a.0 + 5, a.1 + 1), (a.0 + 6, a.1 + 2)];
        let c = s.quote(&w, PLAYER, &build(&diag)).unwrap();
        let want = (2.0 * std::f32::consts::SQRT_2 * PER_TILE as f32).round() as Money;
        assert!((c - want).abs() <= 2, "{c} vs {want}: rounded per tile");
    }

    #[test]
    fn turns_are_gentle_and_junctions_branch() {
        let (w, mut s) = flat();
        let a = open_area(&s, 8, 6);
        // A right angle in one tile is refused.
        let sharp = vec![a, (a.0 + 1, a.1), (a.0 + 1, a.1 + 1)];
        let r = s.quote(&w, PLAYER, &build(&sharp)).unwrap_err();
        assert_eq!(
            (r.reason.as_str(), r.tile),
            ("TOO SHARP A TURN", Some((a.0 + 1, a.1)))
        );
        // Two 45 degree turns make it.
        let gentle = vec![a, (a.0 + 1, a.1), (a.0 + 2, a.1 + 1), (a.0 + 2, a.1 + 2)];
        s.apply(&w, PLAYER, &build(&gentle)).unwrap();
        // A branch off the straight: a switch at (a.0 + 1, a.1).
        let branch = vec![(a.0, a.1), (a.0 + 1, a.1), (a.0 + 2, a.1), (a.0 + 3, a.1)];
        s.apply(&w, PLAYER, &build(&branch)).unwrap();
        let sw = (a.0 + 1, a.1);
        assert_eq!(super::super::pieces(s.rail.links(sw)).count(), 2);
        // Leaving that switch at a right angle would strand a link.
        let stub = vec![sw, (sw.0, sw.1 + 1)];
        let r = s.quote(&w, PLAYER, &build(&stub)).unwrap_err();
        assert_eq!(r.reason, "TOO SHARP A TURN");
    }

    #[test]
    fn track_refuses_water_slopes_buildings_and_others_track() {
        let w = World::generate_with_id(1, 3, 0, 3); // 70% water
        let s = Sim::new(&w, 1);
        let wet = (1..63)
            .flat_map(|z| (1..62).map(move |x| (x, z)))
            .find(|&(x, z)| w.tile_is_wet(x, z))
            .unwrap();
        let r = s.quote(&w, PLAYER, &build(&[wet, (wet.0 + 1, wet.1)]));
        assert!(r.is_err());
        // Steep: the steepest dry tile of a hilly world.
        let w = World::generate_with_id(1, 42, 1, 1);
        let s = Sim::new(&w, 1);
        let steep = (1..w.size - 2)
            .flat_map(|z| (1..w.size - 2).map(move |x| (x, z)))
            .filter(|&(x, z)| !w.tile_is_wet(x, z) && !w.tile_is_wet(x + 1, z))
            .max_by(|a, b| w.tile_slope(a.0, a.1).total_cmp(&w.tile_slope(b.0, b.1)))
            .unwrap();
        let r = s.quote(&w, PLAYER, &build(&[steep, (steep.0 + 1, steep.1)]));
        assert_eq!(r.unwrap_err().reason, "TOO STEEP");
        // Houses, and a rival's track.
        let (w, mut s) = flat();
        let h = s.houses[0].tile;
        let near = if h.0 > 0 {
            (h.0 - 1, h.1)
        } else {
            (h.0 + 1, h.1)
        };
        let r = s.quote(&w, PLAYER, &build(&[near, h])).unwrap_err();
        assert_eq!(r.reason, "BUILDING IN THE WAY");
        let a = open_area(&s, 6, 2);
        s.apply(&w, 1, &build(&east(a, 3))).unwrap();
        let r = s
            .quote(&w, PLAYER, &build(&east((a.0 + 2, a.1), 3)))
            .unwrap_err();
        assert!(r.reason.starts_with("OWNED BY"), "{r:?}");
        // Tram track needs a road under it.
        let tram = Command::BuildTrack {
            path: east((a.0, a.1 + 1), 3),
            kind: TrackKind::Tram,
        };
        assert!(
            s.quote(&w, PLAYER, &tram)
                .unwrap_err()
                .reason
                .contains("GOES ON ROADS")
        );
    }

    #[test]
    fn diagonals_may_not_cross_at_a_corner() {
        let (w, mut s) = flat();
        let a = open_area(&s, 4, 4);
        s.apply(&w, PLAYER, &build(&[a, (a.0 + 1, a.1 + 1)]))
            .unwrap();
        let r = s.quote(&w, PLAYER, &build(&[(a.0 + 1, a.1), (a.0, a.1 + 1)]));
        assert_eq!(r.unwrap_err().reason, "TRACK IN THE WAY");
    }

    #[test]
    fn roads_and_track_meet_only_at_level_crossings() {
        let (w, mut s) = flat();
        let a = open_area(&s, 7, 7);
        // A north-south road through the middle of the area.
        let road = l_path((a.0 + 3, a.1), (a.0 + 3, a.1 + 6));
        s.apply(&w, PLAYER, &Command::BuildRoad { path: road })
            .unwrap();
        // Track straight across it, east-west: a crossing.
        let across = east((a.0 + 1, a.1 + 2), 6);
        let cost = s.quote(&w, PLAYER, &build(&across)).unwrap();
        assert_eq!(cost, 5 * PER_TILE);
        s.apply(&w, PLAYER, &build(&across)).unwrap();
        let x = (a.0 + 3, a.1 + 2);
        let u = s.tile_use(x);
        assert!(u.road && u.rail.is_some());
        // Along the road, or diagonally across it: refused.
        let along = vec![(a.0 + 3, a.1 + 3), (a.0 + 3, a.1 + 4)];
        assert!(s.quote(&w, PLAYER, &build(&along)).is_err());
        let slant = vec![(a.0 + 2, a.1 + 3), (a.0 + 3, a.1 + 4), (a.0 + 4, a.1 + 5)];
        assert!(s.quote(&w, PLAYER, &build(&slant)).is_err());
        // Ending on the road is no crossing either.
        let stop_short = vec![(a.0 + 2, a.1 + 5), (a.0 + 3, a.1 + 5)];
        assert!(s.quote(&w, PLAYER, &build(&stop_short)).is_err());
        // A road may not join the crossing from the side, nor run along track.
        let side = Command::BuildRoad {
            path: vec![(a.0 + 2, a.1 + 2), x],
        };
        assert!(s.quote(&w, PLAYER, &side).is_err());
        let beside = Command::BuildRoad {
            path: l_path((a.0 + 1, a.1 + 3), (a.0 + 1, a.1 + 1)),
        };
        assert_eq!(
            s.quote(&w, PLAYER, &beside).unwrap_err().reason,
            "CROSS TRACK STRAIGHT, AT RIGHT ANGLES"
        );
        // A second road crossing the track at right angles is fine.
        let cross = Command::BuildRoad {
            path: l_path((a.0 + 5, a.1 + 1), (a.0 + 5, a.1 + 3)),
        };
        assert!(s.apply(&w, PLAYER, &cross).is_ok());
        // Stops stay off crossings.
        let stop = Command::BuildStation { tile: x };
        assert!(s.quote(&w, PLAYER, &stop).is_err());
    }

    #[test]
    fn removing_track_takes_only_your_own() {
        let (w, mut s) = flat();
        let a = open_area(&s, 8, 2);
        s.apply(&w, 1, &build(&east(a, 3))).unwrap();
        s.apply(&w, PLAYER, &build(&east((a.0 + 4, a.1), 4)))
            .unwrap();
        let theirs = Command::RemoveTrack { tiles: vec![a] };
        assert!(
            s.quote(&w, PLAYER, &theirs)
                .unwrap_err()
                .reason
                .starts_with("OWNED BY")
        );
        let all = Command::RemoveTrack { tiles: east(a, 6) };
        assert_eq!(
            s.apply(&w, PLAYER, &all),
            Ok(2 * s.price(Price::RailRemove))
        );
        assert!(s.rail.has(a), "the rival's track stays");
        assert!(!s.rail.has((a.0 + 5, a.1)));
        // The tile left beyond the cut is now a dead end.
        assert_eq!(s.rail.links((a.0 + 6, a.1)), Dir8::E.bit());
        assert_eq!(
            s.quote(
                &w,
                PLAYER,
                &Command::RemoveTrack {
                    tiles: vec![(0, 0)]
                }
            )
            .unwrap_err()
            .reason,
            "NO TRACK HERE"
        );
    }

    #[test]
    fn slopes_cost_more() {
        let w = World::generate_with_id(1, 42, 1, 1);
        let s = Sim::new(&w, 0);
        // Any buildable pair of tiles on a slope.
        let path = (1..w.size - 2)
            .flat_map(|z| (1..w.size - 2).map(move |x| vec![(x, z), (x + 1, z)]))
            .find(|p| w.tile_slope(p[0].0, p[0].1) > 0.3 && s.quote(&w, PLAYER, &build(p)).is_ok())
            .expect("a gentle hillside");
        let cost = s.quote(&w, PLAYER, &build(&path)).unwrap();
        assert!(cost > PER_TILE, "{cost}");
    }

    #[test]
    fn track_survives_a_save_and_load() {
        use crate::save::{CameraState, SaveData, decode, encode};
        let (w, mut s) = flat();
        let a = open_area(&s, 8, 4);
        let path = vec![a, (a.0 + 1, a.1), (a.0 + 2, a.1 + 1), (a.0 + 3, a.1 + 1)];
        s.apply(&w, PLAYER, &build(&path)).unwrap();
        s.apply(&w, 1, &build(&east((a.0, a.1 + 3), 3))).unwrap();
        let data = SaveData {
            camera: CameraState::centered(w.size),
            world: w,
            sim: s,
        };
        let back = decode(&encode(&data)).expect("loads");
        assert_eq!(back.sim.rail, data.sim.rail);
        assert_eq!(back.sim.rail.owner((a.0, a.1 + 3)), Some(1));
        assert_eq!(back.sim.tile_use(a).rail, Some(TrackKind::Heavy));
        // Upkeep is charged on loaded track like any other.
        let mut sim = back.sim;
        let before = sim.company(PLAYER).money;
        for _ in 0..31 * crate::sim::TICKS_PER_DAY {
            sim.step(&back.world);
        }
        let upkeep = 4 * sim.price(Price::RailUpkeep) / 12;
        assert_eq!(sim.company(PLAYER).money, before - upkeep);
    }

    #[test]
    fn town_councils_rate_and_permit_track() {
        use crate::sim::authority::PERMIT_BUILD;
        let w = World::flat(1, 77, 1);
        let mut s = Sim::new(&w, 1);
        // Two free neighbouring tiles inside a town's limits.
        let path = (1..s.size - 2)
            .flat_map(|z| (1..s.size - 2).map(move |x| vec![(x, z), (x + 1, z)]))
            .find(|p| {
                s.town_at(p[0]).is_some()
                    && s.town_at(p[1]) == s.town_at(p[0])
                    && s.quote(&w, PLAYER, &build(p)).is_ok()
            })
            .expect("room for track in town");
        let town = s.town_at(path[0]).unwrap();
        let before = s.rating(town, PLAYER);
        s.apply(&w, PLAYER, &build(&path)).unwrap();
        assert!(s.rating(town, PLAYER) < before, "the council noticed");
        s.adjust_rating(town, PLAYER, -1000);
        assert!(s.rating(town, PLAYER) < PERMIT_BUILD);
        let more = vec![path[1], (path[1].0 + 1, path[1].1)];
        let r = s.quote(&w, PLAYER, &build(&more));
        if s.town_at(more[1]) == Some(town) && !s.rail.has(more[1]) {
            assert!(r.unwrap_err().reason.contains("COUNCIL REFUSES"));
        }
        // Lifting track needs a demolition permit.
        let lift = Command::RemoveTrack {
            tiles: path.clone(),
        };
        assert!(
            s.quote(&w, PLAYER, &lift)
                .unwrap_err()
                .reason
                .contains("COUNCIL REFUSES")
        );
    }
}
