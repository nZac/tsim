//! Roads: decals that hug the terrain.
//!
//! Widths are real (metres) but never wider than the tile: a road is a
//! 7 m carriageway (two 3.5 m lanes) with a pavement to 4.3 m either side of
//! the centre where the tile has room for it (the 12 m legacy grid). On the
//! 6 m grid a road tile is all road: a 5.5 m carriageway (two 2.75 m lanes,
//! as on many 1950s roads) between 0.25 m kerbs at the tile's edges; the
//! plots beside it keep their own verge.

use super::{MeshBuf, drape};
use crate::render::units;
use crate::sim::Sim;
use crate::sim::roads::{Dir, Tile};
use crate::world::{Scale, World};

const ASPHALT: u32 = 0x4A4C52;
const KERB: u32 = 0xA7A69C;
const PAINT: u32 = 0xE9D46B;
/// Half widths, in metres, of the pavement (kerb to kerb) and the asphalt,
/// where the tile has room.
const KERB_HALF_M: f32 = 4.3;
const ROAD_HALF_M: f32 = 3.5;
/// The narrowest kerb kept between the asphalt and the tile's edge.
const KERB_MIN_M: f32 = 0.25;
/// Half the width of the centre line's dashes, and a dash's length.
const PAINT_HALF_M: f32 = 0.2;
const DASH_M: f32 = 3.0;

/// Half widths of the pavement and the asphalt, in tiles, at `scale`.
pub fn half_widths(scale: Scale) -> (f32, f32) {
    let m = |metres: f32| units::m(scale, metres);
    let kerb = m(KERB_HALF_M).min(0.5);
    let road = m(ROAD_HALF_M).min(kerb - m(KERB_MIN_M));
    (kerb, road)
}

/// Half the width of the asphalt in tiles (where kerbs and stop bays start).
pub fn road_half(scale: Scale) -> f32 {
    half_widths(scale).1
}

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
    // A road as wide as the tile has no arms beyond its middle.
    out.retain(|r| r[2] > r[0] && r[3] > r[1]);
    out
}

/// One road tile: pavement, asphalt, and a dashed centre line on each arm.
pub fn road_tile(buf: &mut MeshBuf, world: &World, t: Tile, links: u8) {
    let (tx, tz) = (t.0 as f32, t.1 as f32);
    let offset = |r: [f32; 4]| [tx + r[0], tz + r[1], tx + r[2], tz + r[3]];
    let (kerb, road) = half_widths(world.scale());
    for r in road_rects(links, kerb) {
        drape(buf, world, offset(r), 0.01, KERB);
    }
    for r in road_rects(links, road) {
        drape(buf, world, offset(r), 0.02, ASPHALT);
    }
    // Centre-line dashes sit across the tile's edges, half on each side, so
    // a straight run reads as a 3 m dash every tile and junctions stay clear.
    let w = units::m(world.scale(), PAINT_HALF_M);
    let l = units::m(world.scale(), DASH_M / 2.0).min(0.25);
    for d in Dir::ALL {
        if links & d.bit() != 0 {
            let r = match d {
                Dir::N => [0.5 - w, 0.0, 0.5 + w, l],
                Dir::S => [0.5 - w, 1.0 - l, 0.5 + w, 1.0],
                Dir::W => [0.0, 0.5 - w, l, 0.5 + w],
                Dir::E => [1.0 - l, 0.5 - w, 1.0, 0.5 + w],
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

    #[test]
    fn roads_fit_their_tile_at_every_scale() {
        // The legacy grid keeps the look roads always had.
        let (kerb, road) = half_widths(Scale::LEGACY);
        assert!((kerb - 0.358).abs() < 0.01 && (road - 0.29).abs() < 0.01);
        // On the 6 m grid the road fills the tile: 5.5 m of asphalt, 0.25 m kerbs.
        let (kerb, road) = half_widths(Scale::NEW);
        assert_eq!(kerb, 0.5);
        assert!((Scale::NEW.metres(road * 2.0) - 5.5).abs() < 1e-4);
        // A bus (2.5 m wide) in its lane stays on the road.
        let lane = Scale::NEW.tiles(crate::sim::vehicles::LANE_OFFSET_M);
        assert!(lane + Scale::NEW.tiles(1.25) <= kerb);
    }
}
