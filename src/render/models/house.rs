//! Town houses: pitched-roof houses, and taller flat-roofed blocks on busy tiles.

use super::{MeshBuf, face_normal};
use crate::render::mesh::{Vertex, rgb};
use crate::render::units;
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
/// The footprint is a share of the plot (the tile); heights are in metres.
pub fn house(buf: &mut MeshBuf, world: &World, h: &House) {
    let m = |metres: f32| units::m(world.scale(), metres);
    let (x, z) = (h.tile.0 as f32, h.tile.1 as f32);
    let c = world.tile_corners(h.tile.0, h.tile.1);
    let lo = c.iter().copied().fold(f32::INFINITY, f32::min) - m(0.6);
    let hi = c.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let style = h.style as usize;
    // A share of the plot left as garden, so neighbours don't touch.
    let inset = 0.12 + (style % 3) as f32 * 0.04;
    let (x0, z0, x1, z1) = (x + inset, z + inset, x + 1.0 - inset, z + 1.0 - inset);
    let pop = h.population as f32;
    if pop >= 36.0 {
        // 6 m of ground floor, then up to about 10-15 m more with population.
        let top = hi + m(6.0) + pop / 40.0 * m(9.6 + (style % 4) as f32 * 1.8);
        let wall = BLOCK_WALLS[style % BLOCK_WALLS.len()];
        buf.cuboid(x0, z0, x1, z1, lo, top, wall, 0x6B7280);
        // A band of windows on each floor-ish.
        let (edge, tall) = (m(0.6), m(0.96));
        let mut y = hi + m(3.0);
        while y < top - m(1.8) {
            let win = rgb(0x3E4C5E);
            let e = m(0.06);
            buf.quad(
                [
                    [x0 + edge, y, z1 + e],
                    [x1 - edge, y, z1 + e],
                    [x1 - edge, y + tall, z1 + e],
                    [x0 + edge, y + tall, z1 + e],
                ],
                win,
            );
            buf.quad(
                [
                    [x1 - edge, y, z0 - e],
                    [x0 + edge, y, z0 - e],
                    [x0 + edge, y + tall, z0 - e],
                    [x1 - edge, y + tall, z0 - e],
                ],
                win,
            );
            buf.quad(
                [
                    [x1 + e, y, z1 - edge],
                    [x1 + e, y, z0 + edge],
                    [x1 + e, y + tall, z0 + edge],
                    [x1 + e, y + tall, z1 - edge],
                ],
                win,
            );
            buf.quad(
                [
                    [x0 - e, y, z0 + edge],
                    [x0 - e, y, z1 - edge],
                    [x0 - e, y + tall, z1 - edge],
                    [x0 - e, y + tall, z0 + edge],
                ],
                win,
            );
            y += m(3.6);
        }
        return;
    }
    let eaves = hi + m(3.36) + pop / 36.0 * m(3.0) + (style % 2) as f32 * m(0.72);
    let ridge = eaves + m(2.64);
    let wall = WALLS[style % WALLS.len()];
    let roof = rgb(ROOFS[(style / 8) % ROOFS.len()]);
    buf.cuboid(x0, z0, x1, z1, lo, eaves, wall, wall);
    let o = m(0.48); // overhang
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
