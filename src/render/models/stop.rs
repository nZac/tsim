//! Stops: a painted bay on the kerb (decal) and a bus shelter or a truck
//! loading dock beside the road (solid).
//!
//! The shelter stands just off the asphalt. Where the tile has a pavement
//! (the 12 m legacy grid) it fits on it; on the 6 m grid, where the road
//! fills the tile, it is shallower and reaches a little way into the plot
//! beside, which houses leave as garden.

use super::MeshBuf;
use super::drape;
use super::road::{along_z, road_half};
use crate::render::units;
use crate::sim::Sim;
use crate::sim::stations::{Station, StationKind};
use crate::world::World;

/// Layer: every stop's painted bay along the kerb, on the side the shelter stands.
pub fn bays(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    for st in sim.stations.iter().filter(|s| !s.is_rail()) {
        let (x, z) = (st.tile.0 as f32, st.tile.1 as f32);
        let color = sim.company(st.owner).color;
        let (outer, inner) = (
            0.5 + road_half(world.scale()),
            0.5 + road_half(world.scale()) - units::m(world.scale(), 1.2),
        );
        let r = if along_z(sim.roads.links(st.tile)) {
            [x + inner, z + 0.15, x + outer, z + 0.85]
        } else {
            [x + 0.15, z + inner, x + 0.85, z + outer]
        };
        drape(buf, world, r, 0.035, color);
    }
}

/// Layer: every stop's shelter or dock.
pub fn shelters(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    for st in sim.stations.iter().filter(|s| !s.is_rail()) {
        shelter(buf, world, sim, st);
    }
}

/// A bus shelter beside the road with a sign in the owner's colour, or a truck
/// loading dock. Sizes are in metres, kept off the asphalt and within reach
/// of the tile (see the module notes).
pub fn shelter(buf: &mut MeshBuf, world: &World, sim: &Sim, st: &Station) {
    let m = |metres: f32| units::m(world.scale(), metres);
    let (x, z) = (st.tile.0 as f32, st.tile.1 as f32);
    let color = sim.company(st.owner).color;
    let ns = along_z(sim.roads.links(st.tile));
    // Across the road, from the tile's centre: from just off the asphalt out to
    // 1.5 m beyond it, or to 0.6 m past the tile's edge, whichever is nearer.
    let near = 0.5 + road_half(world.scale()) + m(0.1);
    let far = (near + m(1.5)).min(1.0 + m(0.6));
    // Along the road, a 6 m shelter (or half a tile, if less) and a dock twice that.
    let half = m(3.0).min(0.25);
    let dock_half = (2.0 * half).min(0.45);
    // A footprint on the east side of a north-south road, the south side of an
    // east-west one: `across` and `along` are ranges in tile fractions.
    let rect = |across: (f32, f32), along: (f32, f32)| {
        if ns {
            (x + across.0, z + along.0, x + across.1, z + along.1)
        } else {
            (x + along.0, z + across.0, x + along.1, z + across.1)
        }
    };
    let (x0, z0, x1, z1) = rect((near, far), (0.5 - half, 0.5 + half));
    let g = world.mesh_height((x0 + x1) / 2.0, (z0 + z1) / 2.0);
    if st.kind == StationKind::Truck {
        // A loading dock: a low concrete platform with crates in the owner's
        // colour, longer than a bus shelter.
        let (dx0, dz0, dx1, dz1) = rect((near, far), (0.5 - dock_half, 0.5 + dock_half));
        buf.cuboid(
            dx0,
            dz0,
            dx1,
            dz1,
            g - m(0.6),
            g + m(1.2),
            0x9A9A92,
            0xB5B5AC,
        );
        let mid = (near + far) / 2.0;
        let crate_half = m(0.72).min((far - near) / 2.0);
        for k in 0..3 {
            let f = 0.5 + (k as f32 - 1.0) * dock_half * 0.6;
            let (cx, cz) = if ns {
                (x + mid, z + f)
            } else {
                (x + f, z + mid)
            };
            let top = g + m(2.4) + (k % 2) as f32 * m(0.96);
            let half = crate_half;
            buf.cuboid(
                cx - half,
                cz - half,
                cx + half,
                cz + half,
                g + m(1.2),
                top,
                color,
                color,
            );
        }
        return;
    }
    buf.cuboid(x0, z0, x1, z1, g - m(0.6), g + m(3.6), 0xB8C4CC, color);
    // Sign: a post just beyond the shelter's end, and a coloured plate.
    let post = (near + far) / 2.0;
    let along = 0.5 - half - m(0.6);
    let (px, pz) = if ns {
        (x + post, z + along)
    } else {
        (x + along, z + post)
    };
    let pg = world.mesh_height(px, pz);
    buf.cuboid(
        px - m(0.18),
        pz - m(0.18),
        px + m(0.18),
        pz + m(0.18),
        pg - m(0.6),
        pg + m(6.0),
        0x444444,
        0x444444,
    );
    let plate = m(0.96).min(0.12);
    buf.cuboid(
        px - plate,
        pz - plate,
        px + plate,
        pz + plate,
        pg + m(4.8),
        pg + m(6.72),
        color,
        color,
    );
}
