//! Industry: ground yards (decals) and buildings (solids).

use super::{MeshBuf, drape};
use crate::sim::Sim;
use crate::sim::industry::{Industry, IndustryKind};
use crate::world::World;

/// Layer: every industry's yard.
pub fn yards(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    for ind in &sim.industries {
        yard(buf, world, ind);
    }
}

/// Layer: every industry's buildings.
pub fn build(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    for ind in &sim.industries {
        buildings(buf, world, ind);
    }
}

/// The footprint's lowest corner height, for a level floor.
fn floor(world: &World, ind: &Industry) -> f32 {
    ind.tiles()
        .flat_map(|t| world.tile_corners(t.0, t.1))
        .fold(f32::INFINITY, f32::min)
        - 0.05
}

/// The ground of an industry: fields for a farm, yards for the rest.
pub fn yard(buf: &mut MeshBuf, world: &World, ind: &Industry) {
    let (x, z) = (ind.tile.0 as f32, ind.tile.1 as f32);
    let n = ind.size() as f32;
    match ind.kind {
        IndustryKind::Farm => {
            // Strips of crops in two colours; the barnyard in one corner.
            let strips = 6;
            for i in 0..strips {
                let x0 = x + 0.05 + i as f32 * (n - 0.1) / strips as f32;
                let x1 = x0 + (n - 0.1) / strips as f32 - 0.04;
                let color = if i % 2 == 0 { 0xC9B458 } else { 0x7FA650 };
                drape(buf, world, [x0, z + 1.1, x1, z + n - 0.05], 0.02, color);
            }
            drape(
                buf,
                world,
                [x + 0.05, z + 0.05, x + n - 0.05, z + 1.05],
                0.02,
                0x8C7B5E,
            );
        }
        IndustryKind::Mine => drape(buf, world, [x, z, x + n, z + n], 0.02, 0x5C5650),
        IndustryKind::Depot => drape(buf, world, [x, z, x + n, z + n], 0.02, 0x8A8F96),
        _ => drape(buf, world, [x, z, x + n, z + n], 0.02, 0x6E7178),
    }
}

/// An industry's buildings.
pub fn buildings(buf: &mut MeshBuf, world: &World, ind: &Industry) {
    let (x, z) = (ind.tile.0 as f32, ind.tile.1 as f32);
    let g = floor(world, ind);
    match ind.kind {
        IndustryKind::Farm => {
            // A red barn with a grey roof, and a silo.
            buf.cuboid(
                x + 0.2,
                z + 0.15,
                x + 1.3,
                z + 0.9,
                g,
                g + 0.55,
                0xA8432F,
                0x6B6B6B,
            );
            buf.cuboid(
                x + 0.3,
                z + 0.25,
                x + 1.2,
                z + 0.8,
                g + 0.55,
                g + 0.72,
                0x8E3626,
                0x6B6B6B,
            );
            buf.cuboid(
                x + 1.5,
                z + 0.25,
                x + 1.85,
                z + 0.6,
                g,
                g + 1.1,
                0xC9CED3,
                0x9AA2AA,
            );
        }
        IndustryKind::Mine => {
            // A headframe over the shaft, a winding house, and a heap of spoil.
            let (hx, hz) = (x + 0.6, z + 0.6);
            for (dx, dz) in [(-0.2, -0.2), (0.2, -0.2), (-0.2, 0.2), (0.2, 0.2)] {
                buf.cuboid(
                    hx + dx - 0.03,
                    hz + dz - 0.03,
                    hx + dx + 0.03,
                    hz + dz + 0.03,
                    g,
                    g + 1.4,
                    0x3A3A3A,
                    0x3A3A3A,
                );
            }
            buf.cuboid(
                hx - 0.28,
                hz - 0.28,
                hx + 0.28,
                hz + 0.28,
                g + 1.4,
                g + 1.5,
                0x2E2E2E,
                0x8A3A2A,
            );
            buf.cuboid(
                x + 1.1,
                z + 0.2,
                x + 1.85,
                z + 0.8,
                g,
                g + 0.45,
                0x8F7E6A,
                0x4C4C4C,
            );
            buf.cuboid(
                x + 0.9,
                z + 1.15,
                x + 1.8,
                z + 1.85,
                g,
                g + 0.25,
                0x4A403A,
                0x4A403A,
            );
            buf.cuboid(
                x + 1.05,
                z + 1.3,
                x + 1.65,
                z + 1.7,
                g + 0.25,
                g + 0.45,
                0x4A403A,
                0x544A42,
            );
        }
        IndustryKind::Smelter => {
            // A long dark furnace hall, two tall stacks and a glowing hearth.
            buf.cuboid(
                x + 0.2,
                z + 0.3,
                x + 2.4,
                z + 1.6,
                g,
                g + 0.9,
                0x5A5550,
                0x3E3A36,
            );
            for sx in [0.6, 1.4] {
                buf.cuboid(
                    x + sx,
                    z + 1.9,
                    x + sx + 0.3,
                    z + 2.2,
                    g,
                    g + 2.2,
                    0x6A5F58,
                    0x2A2522,
                );
            }
            buf.cuboid(
                x + 2.5,
                z + 0.6,
                x + 2.85,
                z + 1.3,
                g,
                g + 0.35,
                0xE0782A,
                0xF0A040,
            );
            buf.cuboid(
                x + 1.8,
                z + 1.8,
                x + 2.7,
                z + 2.7,
                g,
                g + 0.5,
                0x7A716A,
                0x55504A,
            );
        }
        IndustryKind::Factory => {
            // A sawtooth-roofed works and a brick chimney.
            buf.cuboid(
                x + 0.2,
                z + 0.4,
                x + 2.8,
                z + 2.0,
                g,
                g + 0.6,
                0xB9A27E,
                0x8C8C8C,
            );
            for i in 0..4 {
                let x0 = x + 0.2 + i as f32 * 0.65;
                buf.cuboid(
                    x0,
                    z + 0.4,
                    x0 + 0.35,
                    z + 2.0,
                    g + 0.6,
                    g + 0.85,
                    0x9A9A9A,
                    0x5F7A8A,
                );
            }
            buf.cuboid(
                x + 2.3,
                z + 2.2,
                x + 2.6,
                z + 2.5,
                g,
                g + 1.8,
                0x8A4A34,
                0x3A2A22,
            );
            buf.cuboid(
                x + 0.3,
                z + 2.2,
                x + 1.4,
                z + 2.8,
                g,
                g + 0.35,
                0xA8946E,
                0x6A6A6A,
            );
        }
        IndustryKind::Depot => {
            // A warehouse with a loading door.
            buf.cuboid(
                x + 0.1,
                z + 0.1,
                x + 0.9,
                z + 0.9,
                g,
                g + 0.5,
                0xC2B59B,
                0x5E6E7E,
            );
            buf.cuboid(
                x + 0.3,
                z + 0.88,
                x + 0.7,
                z + 0.92,
                g,
                g + 0.3,
                0x3E5E8E,
                0x3E5E8E,
            );
        }
    }
}
