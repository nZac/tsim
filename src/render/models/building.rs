//! Shared pieces of town buildings: the plot a building stands on, the face
//! towards its street, window bands, shopfronts, awnings and pitched roofs.
//! Footprints are shares of the plot (the tile); heights are in metres.

use super::{MeshBuf, face_normal};
use crate::render::mesh::{Vertex, rgb};
use crate::render::units;
use crate::sim::Sim;
use crate::sim::roads::{Dir, Tile, step};
use crate::sim::towns::{House, Zone};
use crate::world::{Scale, World};

/// Where a building stands: its footprint (tile units) and ground heights.
pub struct Plot {
    pub x0: f32,
    pub z0: f32,
    pub x1: f32,
    pub z1: f32,
    /// A little below the lowest corner, so walls meet sloping ground.
    pub lo: f32,
    /// The highest corner: floors are measured from here.
    pub hi: f32,
    scale: Scale,
}

impl Plot {
    /// The plot of `tile`, inset by `inset` (a share of the tile) on every side.
    pub fn new(world: &World, tile: Tile, inset: f32) -> Plot {
        Plot::inset(world, tile, [inset; 4])
    }

    /// The plot inset by `[west, north, east, south]` shares of the tile.
    pub fn inset(world: &World, tile: Tile, i: [f32; 4]) -> Plot {
        let (x, z) = (tile.0 as f32, tile.1 as f32);
        let c = world.tile_corners(tile.0, tile.1);
        let scale = world.scale();
        Plot {
            x0: x + i[0],
            z0: z + i[1],
            x1: x + 1.0 - i[2],
            z1: z + 1.0 - i[3],
            lo: c.iter().copied().fold(f32::INFINITY, f32::min) - units::m(scale, 0.6),
            hi: c.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            scale,
        }
    }

    /// `metres` in render units.
    pub fn m(&self, metres: f32) -> f32 {
        units::m(self.scale, metres)
    }

    /// The whole block from the ground to `top`.
    pub fn block(&self, buf: &mut MeshBuf, top: f32, wall: u32, roof: u32) {
        buf.cuboid(self.x0, self.z0, self.x1, self.z1, self.lo, top, wall, roof);
    }

    /// Side `d`'s edge as two corners (in the order walls wind) and its
    /// outward direction, all on the ground plane (x, z).
    pub fn face(&self, d: Dir) -> ([f32; 2], [f32; 2], [f32; 2]) {
        let (x0, z0, x1, z1) = (self.x0, self.z0, self.x1, self.z1);
        match d {
            Dir::S => ([x0, z1], [x1, z1], [0.0, 1.0]),
            Dir::N => ([x1, z0], [x0, z0], [0.0, -1.0]),
            Dir::E => ([x1, z1], [x1, z0], [1.0, 0.0]),
            Dir::W => ([x0, z0], [x0, z1], [-1.0, 0.0]),
        }
    }

    /// A flat panel on side `d` from height `y0` to `y1`, `edge` (tiles) in
    /// from each corner, standing just proud of the wall.
    pub fn panel(&self, buf: &mut MeshBuf, d: Dir, y0: f32, y1: f32, edge: f32, color: u32) {
        let (a, b, n) = self.face(d);
        let e = self.m(0.06);
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        if len <= 2.0 * edge {
            return;
        }
        let t = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let p = |s: [f32; 2], k: f32, y: f32| {
            [s[0] + t[0] * k + n[0] * e, y, s[1] + t[1] * k + n[1] * e]
        };
        let c = rgb(color);
        buf.quad(
            [
                p(a, edge, y0),
                p(b, -edge, y0),
                p(b, -edge, y1),
                p(a, edge, y1),
            ],
            c,
        );
    }

    /// Bands of windows on all four sides, one per floor of `floor` metres,
    /// from `from` to `to` (render heights).
    pub fn windows(&self, buf: &mut MeshBuf, from: f32, to: f32, floor: f32, color: u32) {
        let (edge, tall) = (self.m(0.6), floor * 0.3);
        let mut y = from + floor * 0.35;
        while y + tall < to - self.m(0.3) {
            for d in Dir::ALL {
                self.panel(buf, d, y, y + tall, edge, color);
            }
            y += floor;
        }
    }

    /// A sloping canvas awning over side `d`, its top edge at height `h`.
    pub fn awning(&self, buf: &mut MeshBuf, d: Dir, h: f32, color: u32) {
        let (a, b, n) = self.face(d);
        let (out, drop) = (self.m(1.6), self.m(0.7));
        let o = |s: [f32; 2], k: f32, y: f32| [s[0] + n[0] * k, y, s[1] + n[1] * k];
        buf.quad(
            [
                o(a, 0.0, h),
                o(a, out, h - drop),
                o(b, out, h - drop),
                o(b, 0.0, h),
            ],
            rgb(color),
        );
    }

    /// A pitched roof over the plot from `eaves` to `ridge`, the ridge
    /// running along x (`along_x`) or z, with gable ends in `wall`.
    pub fn pitched_roof(
        &self,
        buf: &mut MeshBuf,
        eaves: f32,
        ridge: f32,
        along_x: bool,
        roof: u32,
        wall: u32,
    ) {
        let (x0, z0, x1, z1) = (self.x0, self.z0, self.x1, self.z1);
        let o = self.m(0.48); // overhang
        let (roof, w) = (rgb(roof), rgb(wall));
        if along_x {
            let zm = (z0 + z1) / 2.0;
            buf.quad(
                [
                    [x0 - o, eaves, z0 - o],
                    [x0 - o, ridge, zm],
                    [x1 + o, ridge, zm],
                    [x1 + o, eaves, z0 - o],
                ],
                roof,
            );
            buf.quad(
                [
                    [x1 + o, eaves, z1 + o],
                    [x1 + o, ridge, zm],
                    [x0 - o, ridge, zm],
                    [x0 - o, eaves, z1 + o],
                ],
                roof,
            );
            buf.poly(&gable([x0, eaves, z0], [x0, eaves, z1], [x0, ridge, zm], w));
            buf.poly(&gable([x1, eaves, z1], [x1, eaves, z0], [x1, ridge, zm], w));
        } else {
            let xm = (x0 + x1) / 2.0;
            buf.quad(
                [
                    [x0 - o, eaves, z1 + o],
                    [xm, ridge, z1 + o],
                    [xm, ridge, z0 - o],
                    [x0 - o, eaves, z0 - o],
                ],
                roof,
            );
            buf.quad(
                [
                    [x1 + o, eaves, z0 - o],
                    [xm, ridge, z0 - o],
                    [xm, ridge, z1 + o],
                    [x1 + o, eaves, z1 + o],
                ],
                roof,
            );
            buf.poly(&gable([x1, eaves, z0], [x0, eaves, z0], [xm, ridge, z0], w));
            buf.poly(&gable([x0, eaves, z1], [x1, eaves, z1], [xm, ridge, z1], w));
        }
    }
}

/// A triangular gable end.
fn gable(a: [f32; 3], b: [f32; 3], top: [f32; 3], color: [f32; 3]) -> [Vertex; 3] {
    let n = face_normal(a, b, top);
    [a, b, top].map(|pos| Vertex {
        pos,
        normal: n,
        color,
        ao: 1.0,
    })
}

/// The side of a lot that faces a road (south if none does).
pub fn street_side(sim: &Sim, t: Tile) -> Dir {
    Dir::ALL
        .into_iter()
        .find(|&d| step(t, d, sim.size).is_some_and(|n| sim.roads.has(n)))
        .unwrap_or(Dir::S)
}

/// Whether a street side runs along x (its face points north or south).
pub fn faces_z(d: Dir) -> bool {
    matches!(d, Dir::N | Dir::S)
}

/// Every building of `zone`, drawn by `draw`.
pub fn each(
    world: &World,
    sim: &Sim,
    buf: &mut MeshBuf,
    zone: Zone,
    draw: fn(&mut MeshBuf, &World, &Sim, &House),
) {
    for h in sim.houses.iter().filter(|h| h.zone == zone) {
        draw(buf, world, sim, h);
    }
}

/// How full a building is, 0 to 1 of its tier's capacity.
pub fn fullness(sim: &Sim, h: &House) -> f32 {
    let cap = sim.lot_capacity(h.zone, h.tier).max(1) as f32;
    (h.occupants() as f32 / cap).min(1.0)
}
