//! Geometry for what companies and towns build: roads (drawn as decals that hug
//! the terrain), and tile overlays for previews.

use crate::render::mesh::{Vertex, rgb};
use crate::sim::Sim;
use crate::sim::roads::{Dir, Tile};
use crate::world::World;

/// Indexed triangles.
#[derive(Default)]
pub struct MeshBuf {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshBuf {
    /// A convex polygon as a triangle fan.
    pub fn poly(&mut self, points: &[Vertex]) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(points);
        for i in 1..points.len() as u32 - 1 {
            self.indices.extend([base, base + i, base + i + 1]);
        }
    }

    /// A flat-shaded quad from four corners in order (counter-clockwise seen
    /// from the side it faces); the normal comes from the corners.
    pub fn quad(&mut self, p: [[f32; 3]; 4], color: [f32; 3]) {
        let n = face_normal(p[0], p[1], p[2]);
        let v = |pos| Vertex {
            pos,
            normal: n,
            color,
        };
        self.poly(&[v(p[0]), v(p[1]), v(p[2]), v(p[3])]);
    }

    /// An axis-aligned box from `y0` up to `y1` over `[x0,x1] x [z0,z1]`, with a
    /// separate roof colour. No bottom face.
    #[allow(clippy::too_many_arguments)]
    pub fn cuboid(
        &mut self,
        x0: f32,
        z0: f32,
        x1: f32,
        z1: f32,
        y0: f32,
        y1: f32,
        wall: u32,
        roof: u32,
    ) {
        let (w, r) = (rgb(wall), rgb(roof));
        let dark = [w[0] * 0.82, w[1] * 0.82, w[2] * 0.82];
        self.quad([[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], r);
        self.quad([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], w);
        self.quad([[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], w);
        self.quad(
            [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
            dark,
        );
        self.quad(
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            dark,
        );
    }

    pub fn append_ref(&mut self, other: &MeshBuf) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }
}

fn face_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
    [n[0] / l, n[1] / l, n[2] / l]
}

/// Lays a rectangle `[x0,x1] x [z0,z1]` onto the terrain, `lift` above it, cut
/// into small cells so it follows the ground.
pub fn drape(buf: &mut MeshBuf, world: &World, r: [f32; 4], lift: f32, color: u32) {
    let [x0, z0, x1, z1] = r;
    let nx = ((x1 - x0) / 0.25).ceil().max(1.0) as usize;
    let nz = ((z1 - z0) / 0.25).ceil().max(1.0) as usize;
    let c = rgb(color);
    let at = |i: usize, j: usize| {
        let x = x0 + (x1 - x0) * i as f32 / nx as f32;
        let z = z0 + (z1 - z0) * j as f32 / nz as f32;
        [x, world.mesh_height(x, z) + lift, z]
    };
    for j in 0..nz {
        for i in 0..nx {
            buf.quad([at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)], c);
        }
    }
}

const ASPHALT: u32 = 0x4A4C52;
const KERB: u32 = 0xA7A69C;
const PAINT: u32 = 0xE9D46B;
/// Half widths of the pavement (kerb to kerb) and the asphalt.
const KERB_HALF: f32 = 0.36;
const ROAD_HALF: f32 = 0.29;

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

/// Everything drawn on the ground: every road tile.
pub fn build_decals(world: &World, sim: &Sim) -> MeshBuf {
    let mut buf = MeshBuf::default();
    for (t, links, _) in sim.roads.tiles() {
        road_tile(&mut buf, world, t, links);
    }
    buf
}

/// Translucent tile overlays (previews): each tile filled with its colour.
pub fn build_overlay(world: &World, tiles: &[(Tile, u32)]) -> MeshBuf {
    let mut buf = MeshBuf::default();
    for &((x, z), color) in tiles {
        let (x, z) = (x as f32, z as f32);
        drape(
            &mut buf,
            world,
            [x + 0.04, z + 0.04, x + 0.96, z + 0.96],
            0.05,
            color,
        );
    }
    buf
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
        let m = build_decals(&w, &sim);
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
    fn cuboid_faces_point_outwards() {
        let mut b = MeshBuf::default();
        b.cuboid(0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0xFFFFFF, 0xFF0000);
        let centre = [0.5, 0.5, 0.5];
        for q in b.vertices.chunks(4) {
            let mid = [
                (q[0].pos[0] + q[2].pos[0]) / 2.0 - centre[0],
                (q[0].pos[1] + q[2].pos[1]) / 2.0 - centre[1],
                (q[0].pos[2] + q[2].pos[2]) / 2.0 - centre[2],
            ];
            let n = q[0].normal;
            assert!(mid[0] * n[0] + mid[1] * n[1] + mid[2] * n[2] > 0.0);
        }
    }
}
