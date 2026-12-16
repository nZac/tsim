//! Rail platforms: a raised slab with a yellow edge on each side of every
//! platform tile's track, and a canopy in the owner's colour over the middle
//! of each run. Sizes are in metres (`units::m`); the track gauge is 1.435 m
//! so the edge stands 1.9 m from the centre line.

use super::MeshBuf;
use crate::render::units;
use crate::sim::Sim;
use crate::sim::rail::Dir8;
use crate::sim::stations::Platform;
use crate::world::World;

const SLAB_WALL: u32 = 0x8E8E86;
const SLAB_TOP: u32 = 0xB9B8AE;
const EDGE: u32 = 0xE8D24A;
const POST: u32 = 0x555555;

/// Layer: every rail station's platforms.
pub fn build(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    for st in sim.stations.iter().filter(|s| s.is_rail()) {
        let color = sim.company(st.owner).color;
        // Monorail platforms stand on the beam's level.
        let lift = match sim.station_track(st.id) {
            Some(k) if k.elevated() => super::monorail::lift(world.scale()),
            _ => 0.0,
        };
        for p in &st.platforms {
            platform(buf, world, p, color, lift);
        }
    }
}

/// One platform: both sides of its run.
fn platform(buf: &mut MeshBuf, world: &World, p: &Platform, roof: u32, lift: f32) {
    let m = |metres: f32| units::m(world.scale(), metres);
    let (near, far) = (m(1.9), m(4.0));
    let ew = p.dir == Dir8::E;
    // A box over `across` (offset from the centre line) and `along` (tile
    // fractions from the tile's own origin), mapped onto x and z.
    let rect = |t: (u32, u32), across: (f32, f32), along: (f32, f32)| {
        let (cx, cz) = (t.0 as f32 + 0.5, t.1 as f32 + 0.5);
        if ew {
            (
                t.0 as f32 + along.0,
                cz + across.0,
                t.0 as f32 + along.1,
                cz + across.1,
            )
        } else {
            (
                cx + across.0,
                t.1 as f32 + along.0,
                cx + across.1,
                t.1 as f32 + along.1,
            )
        }
    };
    for t in p.tiles() {
        for side in [-1.0f32, 1.0] {
            let across = if side < 0.0 {
                (-far, -near)
            } else {
                (near, far)
            };
            let (x0, z0, x1, z1) = rect(t, across, (0.0, 1.0));
            let (cx, cz) = ((x0 + x1) / 2.0, (z0 + z1) / 2.0);
            let g = world.mesh_height(cx, cz) + lift;
            let low = [(x0, z0), (x1, z0), (x0, z1), (x1, z1)]
                .iter()
                .map(|&(x, z)| world.mesh_height(x, z) + lift)
                .fold(g, f32::min);
            // A raised deck is a slab, not a mound.
            let thick = if lift > 0.0 { m(1.0) } else { m(0.4) };
            buf.cuboid(x0, z0, x1, z1, low - thick, g + m(0.9), SLAB_WALL, SLAB_TOP);
            // The yellow edge along the track side.
            let edge = if side < 0.0 {
                (-near - m(0.45), -near)
            } else {
                (near, near + m(0.45))
            };
            let (ex0, ez0, ex1, ez1) = rect(t, edge, (0.0, 1.0));
            buf.cuboid(ex0, ez0, ex1, ez1, g + m(0.8), g + m(0.92), EDGE, EDGE);
        }
    }
    // Canopy over the middle two thirds, on posts every other tile.
    let (a, b) = (p.len / 6, p.len - p.len / 6);
    for i in a..b {
        let t = p.tile(i);
        for side in [-1.0f32, 1.0] {
            let across = if side < 0.0 {
                (-far + m(0.3), -near - m(0.2))
            } else {
                (near + m(0.2), far - m(0.3))
            };
            let (x0, z0, x1, z1) = rect(t, across, (0.0, 1.0));
            let g = world.mesh_height((x0 + x1) / 2.0, (z0 + z1) / 2.0) + lift;
            buf.cuboid(x0, z0, x1, z1, g + m(3.6), g + m(3.9), roof, roof);
            if (i - a) % 2 == 0 {
                let c = if side < 0.0 { across.0 } else { across.1 } - side * m(0.2);
                let (px0, pz0, px1, pz1) = rect(
                    t,
                    (c - m(0.12), c + m(0.12)),
                    (0.5 - m(0.12), 0.5 + m(0.12)),
                );
                buf.cuboid(px0, pz0, px1, pz1, g + m(0.9), g + m(3.6), POST, POST);
            }
        }
    }
}
