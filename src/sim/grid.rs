//! Grid primitives shared by every network on the tile grid (roads now, rail
//! later): tile positions, the four directions, and simple tile walks.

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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn steps_stay_inside_the_world() {
        assert_eq!(step((0, 0), Dir::E, 4), Some((1, 0)));
        assert_eq!(step((0, 0), Dir::N, 4), None);
        assert_eq!(step((3, 3), Dir::S, 4), None);
    }
}
