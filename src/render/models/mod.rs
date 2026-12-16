//! Models: the geometry of everything companies and towns build, one file per
//! kind of thing. This file holds the mesh buffer and the shared shape helpers.
//!
//! Static models are drawn through the layer registry (`render::layers`);
//! vehicles through `vehicles::build`, once per frame.
//!
//! Units: positions are in tiles (render units are tiles). Per-tile pieces
//! such as road widths are tile fractions, so they shrink with the tile; real
//! objects (buildings, vehicles) are authored in metres through `units::m`.

pub mod building;
pub mod bus;
pub mod house;
pub mod industry;
pub mod monorail;
pub mod office;
pub mod platform;
pub mod preview;
pub mod rail;
pub mod road;
pub mod shop;
pub mod signal;
pub mod stop;
pub mod train;
pub mod tram;
pub mod truck;
pub mod vehicles;
pub mod works;

use crate::render::mesh::{Vertex, rgb};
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
        self.quad_ao(p, color, [1.0; 4]);
    }

    /// `quad` with an ambient-occlusion value per corner.
    pub fn quad_ao(&mut self, p: [[f32; 3]; 4], color: [f32; 3], ao: [f32; 4]) {
        let n = face_normal(p[0], p[1], p[2]);
        let v = |i: usize| Vertex {
            pos: p[i],
            normal: n,
            color,
            ao: ao[i],
        };
        self.poly(&[v(0), v(1), v(2), v(3)]);
    }

    /// A wall quad (corners: bottom, bottom, top, top) that darkens towards its
    /// foot, where the ground beside it hides half the sky. The darkening is a
    /// separate strip `FOOT` high (in tiles), so a tall wall isn't dim all the
    /// way up.
    pub fn wall(&mut self, p: [[f32; 3]; 4], color: [f32; 3]) {
        const FOOT: f32 = 0.25;
        const FOOT_AO: f32 = 0.45;
        let height = p[3][1] - p[0][1];
        if height <= FOOT {
            self.quad_ao(p, color, [FOOT_AO, FOOT_AO, 1.0, 1.0]);
            return;
        }
        let t = FOOT / height;
        let up = |a: [f32; 3], b: [f32; 3]| {
            [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ]
        };
        let (m1, m2) = (up(p[1], p[2]), up(p[0], p[3]));
        self.quad_ao([p[0], p[1], m1, m2], color, [FOOT_AO, FOOT_AO, 1.0, 1.0]);
        self.quad([m2, m1, p[2], p[3]], color);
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
        self.wall([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], w);
        self.wall([[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], w);
        self.wall(
            [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
            dark,
        );
        self.wall(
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

pub(crate) fn face_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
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
/// into cells of about 3 m (at most half a tile) so it follows the ground.
pub fn drape(buf: &mut MeshBuf, world: &World, r: [f32; 4], lift: f32, color: u32) {
    let [x0, z0, x1, z1] = r;
    let cell = world.scale().tiles(3.0).min(0.5);
    let nx = ((x1 - x0) / cell).ceil().max(1.0) as usize;
    let nz = ((z1 - z0) / cell).ceil().max(1.0) as usize;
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

/// A box turned to `heading` (radians, atan2 of z and x) standing on `y0`.
#[allow(clippy::too_many_arguments)]
pub fn oriented_box(
    buf: &mut MeshBuf,
    c: [f32; 2],
    heading: f32,
    half_len: f32,
    half_w: f32,
    y0: f32,
    y1: f32,
    wall: u32,
    roof: u32,
) {
    let (s, k) = heading.sin_cos();
    let at = |l: f32, w: f32, y: f32| [c[0] + k * l - s * w, y, c[1] + s * l + k * w];
    let (hl, hw) = (half_len, half_w);
    let (w, r) = (rgb(wall), rgb(roof));
    let dark = [w[0] * 0.8, w[1] * 0.8, w[2] * 0.8];
    // Corners: front/back (l = +/-), right/left (w = +/-).
    let (fr0, fl0, br0, bl0) = (
        at(hl, hw, y0),
        at(hl, -hw, y0),
        at(-hl, hw, y0),
        at(-hl, -hw, y0),
    );
    let (fr1, fl1, br1, bl1) = (
        at(hl, hw, y1),
        at(hl, -hw, y1),
        at(-hl, hw, y1),
        at(-hl, -hw, y1),
    );
    buf.quad([bl1, br1, fr1, fl1], r);
    buf.quad([fl0, fr0, fr1, fl1], dark);
    buf.quad([br0, bl0, bl1, br1], dark);
    buf.quad([fr0, br0, br1, fr1], w);
    buf.quad([bl0, fl0, fl1, bl1], w);
}

#[cfg(test)]
mod tests {
    use super::*;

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
