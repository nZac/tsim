//! Roads: decals that hug the terrain. Widths are tile fractions, so a road
//! always fills its tile's width whatever the world scale.

use super::{MeshBuf, drape};
use crate::sim::Sim;
use crate::sim::roads::{Dir, Tile};
use crate::world::World;

const ASPHALT: u32 = 0x4A4C52;
const KERB: u32 = 0xA7A69C;
const PAINT: u32 = 0xE9D46B;
/// Half widths of the pavement (kerb to kerb) and the asphalt.
const KERB_HALF: f32 = 0.36;
pub const ROAD_HALF: f32 = 0.29;

/// Rectangles (tile-relative, `[x0, z0, x1, z1]`) covering the middle of a tile
/// and the arms reaching out to each connected side, `half` wide either side of
/// the centre line.
fn road_rects(links: u8, half: f32) -> Vec<[f32; 4]> {
    let (a, b) = (0.5 - half, 0.5 + half);
    let mut out = vec![[a, a, b, b]];
    for d in Dir::ALL {
        if links & d.bit() != 0 {
            out.push(match d {
                Dir::N => [a, 0.0, b, a],
                Dir::S => [a, b, b, 1.0],
                Dir::W => [0.0, a, a, b],
                Dir::E => [b, a, 1.0, b],
            });
        }
    }
    out
}

/// One road tile: pavement, asphalt, and a dashed centre line on each arm.
pub fn road_tile(buf: &mut MeshBuf, world: &World, t: Tile, links: u8) {
    let (tx, tz) = (t.0 as f32, t.1 as f32);
    let offset = |r: [f32; 4]| [tx + r[0], tz + r[1], tx + r[2], tz + r[3]];
    for r in road_rects(links, KERB_HALF) {
        drape(buf, world, offset(r), 0.01, KERB);
    }
    for r in road_rects(links, ROAD_HALF) {
        drape(buf, world, offset(r), 0.02, ASPHALT);
    }
    let w = 0.025;
    for d in Dir::ALL {
        if links & d.bit() != 0 {
            let r = match d {
                Dir::N => [0.5 - w, 0.08, 0.5 + w, 0.36],
                Dir::S => [0.5 - w, 0.64, 0.5 + w, 0.92],
                Dir::W => [0.08, 0.5 - w, 0.36, 0.5 + w],
                Dir::E => [0.64, 0.5 - w, 0.92, 0.5 + w],
            };
            drape(buf, world, offset(r), 0.03, PAINT);
        }
    }
}

/// Layer: every road tile.
pub fn build(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    for (t, links, _) in sim.roads.tiles() {
        road_tile(buf, world, t, links);
    }
}

/// Whether a road tile runs north-south.
pub fn along_z(links: u8) -> bool {
    links & (Dir::N.bit() | Dir::S.bit()) != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::roads::l_path;

    #[test]
    fn roads_hug_the_terrain_and_cover_their_arms() {
        let w = World::generate_with_id(1, 7, 0, 0);
        let mut sim = Sim::new(&w, 0);
        let path = l_path((10, 10), (14, 12));
        sim.apply(&w, 0, &Command::BuildRoad { path }).unwrap();
        let mut m = MeshBuf::default();
        build(&w, &sim, &mut m);
        assert!(!m.vertices.is_empty());
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        for v in &m.vertices {
            let ground = w.mesh_height(v.pos[0], v.pos[2]);
            assert!(v.pos[1] > ground && v.pos[1] < ground + 0.1);
            assert!(v.normal[1] > 0.0, "faces up");
        }
        // The straight tile (11,10) reaches both its west and east edges.
        let on = |x: f32, z: f32| {
            m.vertices
                .iter()
                .any(|v| (v.pos[0] - x).abs() < 1e-4 && (v.pos[2] - z).abs() < 0.3)
        };
        assert!(on(11.0, 10.5) && on(12.0, 10.5));
    }
}
