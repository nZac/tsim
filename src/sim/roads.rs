//! The road network: for each tile, whether it has road and which of its four
//! neighbours that road connects to.

use super::Sim;
use super::command::Refusal;
use super::company::CompanyId;
use super::economy::{Money, Price, ROAD_MAX_SLOPE};
pub use super::grid::*;
use crate::world::World;
use serde::{Deserialize, Serialize};

/// Who owns a road tile.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Owner {
    /// Built with a town; anyone may drive on it and nobody may remove it.
    Town,
    Company(CompanyId),
}

const PRESENT: u8 = 0x80;
const TOWN: u8 = 0xFF;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(from = "RoadsFile", into = "RoadsFile")]
pub struct Roads {
    size: u32,
    /// Per tile: `PRESENT` plus one bit per connected direction; 0 for no road.
    bits: Vec<u8>,
    /// Per tile: owning company id, or `TOWN`.
    owner: Vec<u8>,
}

impl Roads {
    pub fn new(size: u32) -> Self {
        let n = (size * size) as usize;
        Self {
            size,
            bits: vec![0; n],
            owner: vec![TOWN; n],
        }
    }

    fn idx(&self, t: Tile) -> usize {
        (t.1 * self.size + t.0) as usize
    }

    pub fn has(&self, t: Tile) -> bool {
        self.bits[self.idx(t)] & PRESENT != 0
    }

    /// The connection bits (`Dir::bit`) of a road tile; 0 if none.
    pub fn links(&self, t: Tile) -> u8 {
        self.bits[self.idx(t)] & 0x0F
    }

    pub fn connects(&self, t: Tile, d: Dir) -> bool {
        self.links(t) & d.bit() != 0
    }

    pub fn owner(&self, t: Tile) -> Option<Owner> {
        self.has(t).then(|| match self.owner[self.idx(t)] {
            TOWN => Owner::Town,
            id => Owner::Company(id),
        })
    }

    /// Puts road on a tile (keeping any that is there, and its owner).
    pub fn place(&mut self, t: Tile, owner: Owner) {
        let i = self.idx(t);
        if self.bits[i] & PRESENT == 0 {
            self.bits[i] = PRESENT;
            self.owner[i] = match owner {
                Owner::Town => TOWN,
                Owner::Company(id) => id,
            };
        }
    }

    /// Joins two adjacent road tiles.
    pub fn link(&mut self, a: Tile, b: Tile) {
        if let Some(d) = Dir::between(a, b) {
            let (ia, ib) = (self.idx(a), self.idx(b));
            self.bits[ia] |= d.bit();
            self.bits[ib] |= d.opposite().bit();
        }
    }

    /// Takes the road off a tile and unhooks its neighbours from it.
    pub fn remove(&mut self, t: Tile) {
        for d in Dir::ALL {
            if self.connects(t, d)
                && let Some(n) = step(t, d, self.size)
            {
                let i = self.idx(n);
                self.bits[i] &= !d.opposite().bit();
            }
        }
        let i = self.idx(t);
        self.bits[i] = 0;
        self.owner[i] = TOWN;
    }

    /// Road tiles that `t` is joined to.
    pub fn neighbours(&self, t: Tile) -> impl Iterator<Item = Tile> + '_ {
        Dir::ALL
            .into_iter()
            .filter(move |&d| self.connects(t, d))
            .filter_map(move |d| step(t, d, self.size))
    }

    /// Every road tile with its links and owner, row by row.
    pub fn tiles(&self) -> impl Iterator<Item = (Tile, u8, Owner)> + '_ {
        (0..self.bits.len()).filter_map(move |i| {
            let b = self.bits[i];
            (b & PRESENT != 0).then(|| {
                let t = (i as u32 % self.size, i as u32 / self.size);
                (t, b & 0x0F, self.owner(t).expect("present"))
            })
        })
    }

    /// Number of road tiles a company owns.
    pub fn count_owned(&self, id: CompanyId) -> usize {
        self.bits
            .iter()
            .zip(&self.owner)
            .filter(|&(&b, &o)| b & PRESENT != 0 && o == id)
            .count()
    }
}

impl Sim {
    /// What it costs to put road on one tile (0 if it already has road).
    pub fn road_tile_cost(&self, world: &World, t: Tile) -> Result<Money, Refusal> {
        if !world.contains(t.0 as i64, t.1 as i64) {
            return Err(Refusal::at("OUTSIDE THE WORLD", t));
        }
        let here = self.tile_use(t);
        if here.road {
            return Ok(0);
        }
        if here.rail_station.is_some() {
            return Err(Refusal::at("STATION IN THE WAY", t));
        }
        // A monorail is overhead: the road passes under it.
        if here.rail.is_some_and(|k| !k.elevated()) {
            // Level crossings are made by `quote_build_road`, which knows the
            // road's direction.
            return Err(Refusal::at("TRACK IN THE WAY", t));
        }
        if world.tile_is_wet(t.0, t.1) {
            return Err(Refusal::at("WATER", t));
        }
        if here.building() {
            return Err(Refusal::at("BUILDING IN THE WAY", t));
        }
        let slope = world.tile_slope(t.0, t.1);
        if slope > ROAD_MAX_SLOPE {
            return Err(Refusal::at("TOO STEEP", t));
        }
        Ok(self.price(Price::RoadTile)
            + (slope * self.price(Price::RoadSlope) as f32).round() as Money)
    }

    /// `Command::BuildRoad`: the new tiles' cost; tiles with road are free.
    pub(super) fn quote_build_road(&self, world: &World, path: &[Tile]) -> Result<Money, Refusal> {
        if path.is_empty() {
            return Err(Refusal::new("EMPTY ROAD"));
        }
        if let Some(w) = path.windows(2).find(|w| Dir::between(w[0], w[1]).is_none()) {
            return Err(Refusal::at("ROAD TILES MUST BE ADJACENT", w[1]));
        }
        let mut cost = 0;
        for (i, &t) in path.iter().enumerate() {
            cost += if self.rail.has(t) {
                self.road_over_track(world, path, i)?
            } else {
                self.road_tile_cost(world, t)?
            };
        }
        Ok(cost)
    }

    pub(super) fn apply_build_road(&mut self, company: CompanyId, path: &[Tile]) {
        for &t in path {
            self.roads.place(t, Owner::Company(company));
        }
        for w in path.windows(2) {
            self.roads.link(w[0], w[1]);
        }
    }

    /// `Command::RemoveRoad`: the company's own tiles without a stop on them.
    pub(super) fn quote_remove_road(
        &self,
        company: CompanyId,
        tiles: &[Tile],
    ) -> Result<Money, Refusal> {
        let mut count = 0;
        let mut last_refusal = None;
        for &t in tiles {
            if self.station_at(t).is_some() {
                last_refusal = Some(Refusal::at("REMOVE THE STOP FIRST", t));
                continue;
            }
            if self.rail.has(t) {
                last_refusal = Some(Refusal::at("REMOVE THE TRAM TRACK FIRST", t));
                continue;
            }
            match self.roads.owner(t) {
                Some(Owner::Company(id)) if id == company => count += 1,
                Some(Owner::Town) => last_refusal = Some(Refusal::at("TOWN ROAD", t)),
                Some(Owner::Company(id)) => {
                    last_refusal = Some(Refusal::at(
                        format!("OWNED BY {}", self.company(id).name),
                        t,
                    ))
                }
                None => {}
            }
        }
        if count == 0 {
            return Err(last_refusal.unwrap_or_else(|| Refusal::new("NO ROAD HERE")));
        }
        Ok(self.price(Price::RoadRemove) * count)
    }

    pub(super) fn apply_remove_road(&mut self, company: CompanyId, tiles: &[Tile]) {
        for &t in tiles {
            if self.roads.owner(t) == Some(Owner::Company(company))
                && self.station_at(t).is_none()
                && !self.rail.has(t)
            {
                self.roads.remove(t);
            }
        }
    }
}

/// Saved form: only the tiles that have road.
#[derive(Serialize, Deserialize)]
struct RoadsFile {
    size: u32,
    /// `[x, z, bits, owner]` per road tile.
    tiles: Vec<[u32; 4]>,
}

impl From<Roads> for RoadsFile {
    fn from(r: Roads) -> Self {
        let tiles = (0..r.bits.len())
            .filter(|&i| r.bits[i] & PRESENT != 0)
            .map(|i| {
                [
                    i as u32 % r.size,
                    i as u32 / r.size,
                    r.bits[i] as u32,
                    r.owner[i] as u32,
                ]
            })
            .collect();
        RoadsFile {
            size: r.size,
            tiles,
        }
    }
}

impl From<RoadsFile> for Roads {
    fn from(f: RoadsFile) -> Self {
        let mut r = Roads::new(f.size);
        for [x, z, bits, owner] in f.tiles {
            if x < f.size && z < f.size {
                let i = r.idx((x, z));
                r.bits[i] = bits as u8 | PRESENT;
                r.owner[i] = owner as u8;
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linking_and_removing_keeps_neighbours_consistent() {
        let mut r = Roads::new(8);
        for t in [(1, 1), (2, 1), (2, 2)] {
            r.place(t, Owner::Company(0));
        }
        r.link((1, 1), (2, 1));
        r.link((2, 1), (2, 2));
        assert!(r.connects((1, 1), Dir::E) && r.connects((2, 1), Dir::W));
        assert_eq!(r.neighbours((2, 1)).count(), 2);
        r.remove((2, 1));
        assert!(!r.has((2, 1)));
        assert_eq!(r.links((1, 1)), 0);
        assert_eq!(r.links((2, 2)), 0);
        assert_eq!(r.count_owned(0), 2);
    }

    #[test]
    fn saves_only_road_tiles() {
        let mut r = Roads::new(16);
        r.place((3, 4), Owner::Town);
        r.place((4, 4), Owner::Company(2));
        r.link((3, 4), (4, 4));
        let json = serde_json::to_string(&r).unwrap();
        assert!(json.len() < 80, "{json}");
        let back: Roads = serde_json::from_str(&json).unwrap();
        assert_eq!(back.owner((3, 4)), Some(Owner::Town));
        assert_eq!(back.owner((4, 4)), Some(Owner::Company(2)));
        assert!(back.connects((4, 4), Dir::W));
    }
}
