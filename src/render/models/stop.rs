//! Stops: a painted bay on the kerb (decal) and a bus shelter or a truck
//! loading dock beside the road (solid).

use super::MeshBuf;
use super::drape;
use super::road::{ROAD_HALF, along_z};
use crate::sim::Sim;
use crate::sim::stations::{Station, StationKind};
use crate::world::World;

/// Layer: every stop's painted bay along the kerb, on the side the shelter stands.
pub fn bays(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    for st in &sim.stations {
        let (x, z) = (st.tile.0 as f32, st.tile.1 as f32);
        let color = sim.company(st.owner).color;
        let r = if along_z(sim.roads.links(st.tile)) {
            [
                x + 0.5 + ROAD_HALF - 0.1,
                z + 0.15,
                x + 0.5 + ROAD_HALF,
                z + 0.85,
            ]
        } else {
            [
                x + 0.15,
                z + 0.5 + ROAD_HALF - 0.1,
                x + 0.85,
                z + 0.5 + ROAD_HALF,
            ]
        };
        drape(buf, world, r, 0.035, color);
    }
}

/// Layer: every stop's shelter or dock.
pub fn shelters(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    for st in &sim.stations {
        shelter(buf, world, sim, st);
    }
}

/// A bus shelter beside the road with a sign in the owner's colour.
pub fn shelter(buf: &mut MeshBuf, world: &World, sim: &Sim, st: &Station) {
    let (x, z) = (st.tile.0 as f32, st.tile.1 as f32);
    let color = sim.company(st.owner).color;
    let ns = along_z(sim.roads.links(st.tile));
    // Shelter footprint on the kerb (east side of a north-south road, south side
    // of an east-west one).
    let (x0, z0, x1, z1) = if ns {
        (x + 0.84, z + 0.25, x + 1.0, z + 0.75)
    } else {
        (x + 0.25, z + 0.84, x + 0.75, z + 1.0)
    };
    let g = world.mesh_height((x0 + x1) / 2.0, (z0 + z1) / 2.0);
    if st.kind == StationKind::Truck {
        // A loading dock: a low concrete platform with crates in the owner's
        // colour, longer than a bus shelter.
        let (dx0, dz0, dx1, dz1) = if ns {
            (x + 0.82, z + 0.05, x + 1.0, z + 0.95)
        } else {
            (x + 0.05, z + 0.82, x + 0.95, z + 1.0)
        };
        buf.cuboid(dx0, dz0, dx1, dz1, g - 0.05, g + 0.1, 0x9A9A92, 0xB5B5AC);
        for k in 0..3 {
            let f = 0.15 + k as f32 * 0.3;
            let (cx, cz) = if ns {
                (x + 0.91, z + f + 0.1)
            } else {
                (x + f + 0.1, z + 0.91)
            };
            let top = g + 0.2 + (k % 2) as f32 * 0.08;
            buf.cuboid(
                cx - 0.06,
                cz - 0.06,
                cx + 0.06,
                cz + 0.06,
                g + 0.1,
                top,
                color,
                color,
            );
        }
        return;
    }
    buf.cuboid(x0, z0, x1, z1, g - 0.05, g + 0.3, 0xB8C4CC, color);
    // Sign: a post and a coloured plate.
    let (px, pz) = if ns {
        (x + 0.92, z + 0.18)
    } else {
        (x + 0.18, z + 0.92)
    };
    let pg = world.mesh_height(px, pz);
    buf.cuboid(
        px - 0.015,
        pz - 0.015,
        px + 0.015,
        pz + 0.015,
        pg - 0.05,
        pg + 0.5,
        0x444444,
        0x444444,
    );
    buf.cuboid(
        px - 0.08,
        pz - 0.08,
        px + 0.08,
        pz + 0.08,
        pg + 0.4,
        pg + 0.56,
        color,
        color,
    );
}
