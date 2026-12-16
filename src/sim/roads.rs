//! The road network: for each tile, whether it has road and which of its four
//! neighbours that road connects to.

use super::company::CompanyId;
use serde::{Deserialize, Serialize};

/// A tile position (x, z).
pub type Tile = (u32, u32);

/// The four directions; north is towards -z, east towards +x.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Dir {
    N,
    E,
    S,
    W,
}

impl Dir {
    pub const ALL: [Dir; 4] = [Dir::N, Dir::E, Dir::S, Dir::W];

    pub fn bit(self) -> u8 {
        1 << self as u8
    }

    pub fn offset(self) -> (i64, i64) {
        match self {
            Dir::N => (0, -1),
            Dir::E => (1, 0),
            Dir::S => (0, 1),
            Dir::W => (-1, 0),
        }
    }

    pub fn opposite(self) -> Dir {
        match self {
            Dir::N => Dir::S,
            Dir::E => Dir::W,
            Dir::S => Dir::N,
            Dir::W => Dir::E,
        }
    }

    /// The direction from `a` to the adjacent tile `b`.
    pub fn between(a: Tile, b: Tile) -> Option<Dir> {
        let d = (b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64);
        Dir::ALL.into_iter().find(|dir| dir.offset() == d)
    }
}

/// The neighbour of `t` in direction `d`, if inside a world of `size` tiles.
pub fn step(t: Tile, d: Dir, size: u32) -> Option<Tile> {
    let (dx, dz) = d.offset();
    let (x, z) = (t.0 as i64 + dx, t.1 as i64 + dz);
    (x >= 0 && z >= 0 && x < size as i64 && z < size as i64).then_some((x as u32, z as u32))
}

/// Who owns a road tile.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Owner {
    /// Built with a town; anyone may drive on it and nobody may remove it.
    Town,
    Company(CompanyId),
}

const PRESENT: u8 = 0x80;
const TOWN: u8 = 0xFF;

#[derive(Clone, Debug, Serialize, Deserialize)]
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

    pub fn size(&self) -> u32 {
        self.size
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

/// A run of adjacent tiles from `a` to `b`: along the longer axis first, then
/// the shorter (an L), so dragging mostly sideways lays the long leg first.
pub fn l_path(a: Tile, b: Tile) -> Vec<Tile> {
    let (dx, dz) = (b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64);
    let mut path = vec![a];
    let (mut x, mut z) = (a.0 as i64, a.1 as i64);
    let walk_x = |x: &mut i64, z: i64, path: &mut Vec<Tile>| {
        while *x != b.0 as i64 {
            *x += dx.signum();
            path.push((*x as u32, z as u32));
        }
    };
    if dx.abs() >= dz.abs() {
        walk_x(&mut x, z, &mut path);
        while z != b.1 as i64 {
            z += dz.signum();
            path.push((x as u32, z as u32));
        }
    } else {
        while z != b.1 as i64 {
            z += dz.signum();
            path.push((x as u32, z as u32));
        }
        walk_x(&mut x, z, &mut path);
    }
    path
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
    fn l_paths_are_connected_and_take_the_long_leg_first() {
        let p = l_path((1, 1), (5, 3));
        assert_eq!(p.first(), Some(&(1, 1)));
        assert_eq!(p.last(), Some(&(5, 3)));
        assert_eq!(p.len(), 4 + 2 + 1);
        assert_eq!(p[1], (2, 1), "x first: it is the longer leg");
        assert!(p.windows(2).all(|w| Dir::between(w[0], w[1]).is_some()));
        let q = l_path((3, 9), (2, 2));
        assert_eq!(q[1], (3, 8), "z first");
        assert_eq!(l_path((4, 4), (4, 4)), vec![(4, 4)]);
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
