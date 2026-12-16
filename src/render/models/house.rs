//! Town houses: pitched-roof houses, and taller flat-roofed blocks on busy tiles.

use super::{MeshBuf, face_normal};
use crate::render::mesh::{Vertex, rgb};
use crate::sim::Sim;
use crate::sim::towns::House;
use crate::world::World;

/// Layer: every house.
pub fn build(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    for h in &sim.houses {
        house(buf, world, h);
    }
}

const WALLS: [u32; 6] = [0xE8DCC4, 0xD9C9A8, 0xCFD8DC, 0xF2E3C6, 0xC9B79C, 0xE6D0C0];
const ROOFS: [u32; 4] = [0x9C4A3A, 0x7A3B2E, 0x5D5F66, 0x8A6A4A];
const BLOCK_WALLS: [u32; 3] = [0x9AA5B1, 0xB8BEC6, 0x8A9BAE];

/// A house: a box with a pitched roof; busy central tiles get taller flat-roofed blocks.
pub fn house(buf: &mut MeshBuf, world: &World, h: &House) {
    let (x, z) = (h.tile.0 as f32, h.tile.1 as f32);
    let c = world.tile_corners(h.tile.0, h.tile.1);
    let lo = c.iter().copied().fold(f32::INFINITY, f32::min) - 0.05;
    let hi = c.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let style = h.style as usize;
    let inset = 0.12 + (style % 3) as f32 * 0.04;
    let (x0, z0, x1, z1) = (x + inset, z + inset, x + 1.0 - inset, z + 1.0 - inset);
    let pop = h.population as f32;
    if pop >= 36.0 {
        let top = hi + 0.5 + pop / 40.0 * (0.8 + (style % 4) as f32 * 0.15);
        let wall = BLOCK_WALLS[style % BLOCK_WALLS.len()];
        buf.cuboid(x0, z0, x1, z1, lo, top, wall, 0x6B7280);
        // A band of windows on each floor-ish.
        let mut y = hi + 0.25;
        while y < top - 0.15 {
            let win = rgb(0x3E4C5E);
            let e = 0.005;
            buf.quad(
                [
                    [x0 + 0.05, y, z1 + e],
                    [x1 - 0.05, y, z1 + e],
                    [x1 - 0.05, y + 0.08, z1 + e],
                    [x0 + 0.05, y + 0.08, z1 + e],
                ],
                win,
            );
            buf.quad(
                [
                    [x1 - 0.05, y, z0 - e],
                    [x0 + 0.05, y, z0 - e],
                    [x0 + 0.05, y + 0.08, z0 - e],
                    [x1 - 0.05, y + 0.08, z0 - e],
                ],
                win,
            );
            buf.quad(
                [
                    [x1 + e, y, z1 - 0.05],
                    [x1 + e, y, z0 + 0.05],
                    [x1 + e, y + 0.08, z0 + 0.05],
                    [x1 + e, y + 0.08, z1 - 0.05],
                ],
                win,
            );
            buf.quad(
                [
                    [x0 - e, y, z0 + 0.05],
                    [x0 - e, y, z1 - 0.05],
                    [x0 - e, y + 0.08, z1 - 0.05],
                    [x0 - e, y + 0.08, z0 + 0.05],
                ],
                win,
            );
            y += 0.3;
        }
        return;
    }
    let eaves = hi + 0.28 + pop / 36.0 * 0.25 + (style % 2) as f32 * 0.06;
    let ridge = eaves + 0.22;
    let wall = WALLS[style % WALLS.len()];
    let roof = rgb(ROOFS[(style / 8) % ROOFS.len()]);
    buf.cuboid(x0, z0, x1, z1, lo, eaves, wall, wall);
    let o = 0.04; // overhang
    let w = rgb(wall);
    if style & 0x40 == 0 {
        // Ridge along x: slopes face north and south.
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
