//! Industry: ground yards (decals) and buildings (solids).

use std::collections::BTreeSet;

use super::{MeshBuf, drape};
use crate::render::{mesh::rgb, units};
use crate::sim::Sim;
use crate::sim::industry::{Industry, IndustryKind};
use crate::sim::roads::Tile;
use crate::world::World;

/// Layer: every industry's yard.
pub fn yards(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    let mut grounds_tiles = BTreeSet::new();
    for ind in &sim.industries {
        yard(buf, world, ind);
        grounds(buf, world, sim, ind, &mut grounds_tiles);
    }
}

/// Open land around the freight buildings. These surfaces follow the terrain
/// and yield to construction just as the surrounding grass does.
fn grounds(
    buf: &mut MeshBuf,
    world: &World,
    sim: &Sim,
    ind: &Industry,
    claimed: &mut BTreeSet<Tile>,
) {
    let (frontage_m, depth_m, surfaces) = match ind.kind {
        IndustryKind::Farm => (168.0, 108.0, [0xB5A255, 0xA19046, 0x849552]),
        IndustryKind::Mine => (108.0, 84.0, [0x706454, 0x7D705C, 0x807967]),
        IndustryKind::Smelter => (96.0, 72.0, [0x696661, 0x766D61, 0x83786A]),
        IndustryKind::Factory => (96.0, 60.0, [0x827C74, 0x8E8578, 0x8E8578]),
        IndustryKind::Depot => (24.0, 18.0, [0x827C74, 0x8E8578, 0x8E8578]),
    };
    let scale = world.scale();
    let frontage = scale.tiles(frontage_m).round() as i64;
    let depth = scale.tiles(depth_m).round() as i64;
    let core = i64::from(ind.size());
    let x0 = i64::from(ind.tile.0) - (frontage - core) / 2;
    let z1 = i64::from(ind.tile.1) + core;
    let strip = scale.tiles(12.0).round().max(1.0) as i64;

    for row in 0..depth {
        for col in 0..frontage {
            // Step in the far corners so the yard does not look like a solid lot.
            let inset = ((depth / 3 - row).max(0) + 1) / 2;
            if col < inset || col >= frontage - inset {
                continue;
            }

            let (x, z) = (x0 + col, z1 - depth + row);
            if !world.contains(x, z) {
                continue;
            }
            let tile = (x as u32, z as u32);
            if !sim.tile_use(tile).is_empty()
                || world.tile_is_wet(tile.0, tile.1)
                || world.tile_slope(tile.0, tile.1) > 1.2
                || !claimed.insert(tile)
            {
                continue;
            }

            let band = (col / strip) % 3;
            let (x, z) = (x as f32, z as f32);
            let [nw, ne, sw, se] = world.tile_corners(tile.0, tile.1).map(|y| y + 0.02);
            // The terrain uses the NE–SW diagonal, so two triangles cover
            // the whole tile without subdividing it into smaller decals.
            buf.quad(
                [
                    [x + 1.0, ne, z],
                    [x, nw, z],
                    [x, sw, z + 1.0],
                    [x + 1.0, se, z + 1.0],
                ],
                rgb(surfaces[band as usize]),
            );
        }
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
        - units::m(world.scale(), 0.6)
}

/// How many tiles the footprint has for each tile it had on the legacy grid:
/// the models below are laid out in legacy tiles and stretched by this.
fn stretch(ind: &Industry) -> f32 {
    ind.size() as f32 / ind.kind.size() as f32
}

/// The ground of an industry: fields for a farm, yards for the rest.
pub fn yard(buf: &mut MeshBuf, world: &World, ind: &Industry) {
    let (x, z) = (ind.tile.0 as f32, ind.tile.1 as f32);
    let n = ind.size() as f32;
    let u = stretch(ind);
    match ind.kind {
        IndustryKind::Farm => {
            // Strips of crops in two colours; the barnyard in one corner.
            let strips = 6;
            for i in 0..strips {
                let x0 = x + 0.05 + i as f32 * (n - 0.1) / strips as f32;
                let x1 = x0 + (n - 0.1) / strips as f32 - 0.04;
                let color = if i % 2 == 0 { 0xC9B458 } else { 0x7FA650 };
                drape(buf, world, [x0, z + 1.1 * u, x1, z + n - 0.05], 0.02, color);
            }
            drape(
                buf,
                world,
                [x + 0.05, z + 0.05, x + n - 0.05, z + 1.05 * u],
                0.02,
                0x8C7B5E,
            );
        }
        IndustryKind::Mine => drape(buf, world, [x, z, x + n, z + n], 0.02, 0x5C5650),
        IndustryKind::Depot => drape(buf, world, [x, z, x + n, z + n], 0.02, 0x8A8F96),
        _ => drape(buf, world, [x, z, x + n, z + n], 0.02, 0x6E7178),
    }
}

/// An industry's buildings: laid out in legacy tiles from its corner, then
/// stretched over its footprint (see `stretch`), with heights in metres.
pub fn buildings(buf: &mut MeshBuf, world: &World, ind: &Industry) {
    let start = buf.vertices.len();
    legacy_buildings(buf, world, ind);
    let (x, z, u) = (ind.tile.0 as f32, ind.tile.1 as f32, stretch(ind));
    if u != 1.0 {
        // Even in x and z, so walls keep their normals.
        for v in &mut buf.vertices[start..] {
            v.pos[0] = x + (v.pos[0] - x) * u;
            v.pos[2] = z + (v.pos[2] - z) * u;
        }
    }
}

fn legacy_buildings(buf: &mut MeshBuf, world: &World, ind: &Industry) {
    let m = |metres: f32| units::m(world.scale(), metres);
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
                g + m(6.6),
                0xA8432F,
                0x6B6B6B,
            );
            buf.cuboid(
                x + 0.3,
                z + 0.25,
                x + 1.2,
                z + 0.8,
                g + m(6.6),
                g + m(8.64),
                0x8E3626,
                0x6B6B6B,
            );
            buf.cuboid(
                x + 1.5,
                z + 0.25,
                x + 1.85,
                z + 0.6,
                g,
                g + m(13.2),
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
                    g + m(16.8),
                    0x3A3A3A,
                    0x3A3A3A,
                );
            }
            buf.cuboid(
                hx - 0.28,
                hz - 0.28,
                hx + 0.28,
                hz + 0.28,
                g + m(16.8),
                g + m(18.0),
                0x2E2E2E,
                0x8A3A2A,
            );
            buf.cuboid(
                x + 1.1,
                z + 0.2,
                x + 1.85,
                z + 0.8,
                g,
                g + m(5.4),
                0x8F7E6A,
                0x4C4C4C,
            );
            buf.cuboid(
                x + 0.9,
                z + 1.15,
                x + 1.8,
                z + 1.85,
                g,
                g + m(3.0),
                0x4A403A,
                0x4A403A,
            );
            buf.cuboid(
                x + 1.05,
                z + 1.3,
                x + 1.65,
                z + 1.7,
                g + m(3.0),
                g + m(5.4),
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
                g + m(10.8),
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
                    g + m(26.4),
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
                g + m(4.2),
                0xE0782A,
                0xF0A040,
            );
            buf.cuboid(
                x + 1.8,
                z + 1.8,
                x + 2.7,
                z + 2.7,
                g,
                g + m(6.0),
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
                g + m(7.2),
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
                    g + m(7.2),
                    g + m(10.2),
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
                g + m(21.6),
                0x8A4A34,
                0x3A2A22,
            );
            buf.cuboid(
                x + 0.3,
                z + 2.2,
                x + 1.4,
                z + 2.8,
                g,
                g + m(4.2),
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
                g + m(6.0),
                0xC2B59B,
                0x5E6E7E,
            );
            buf.cuboid(
                x + 0.3,
                z + 0.88,
                x + 0.7,
                z + 0.92,
                g,
                g + m(3.6),
                0x3E5E8E,
                0x3E5E8E,
            );
        }
    }
}
