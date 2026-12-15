//! Builds terrain and water geometry. The world is cut into square chunks so
//! each can be culled when off screen and rebuilt on its own later.

use crate::world::{RELIEF, World};
use bytemuck::{Pod, Zeroable};

/// Tiles per chunk side. World sizes are multiples of this.
pub const CHUNK: u32 = 32;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
}

pub struct ChunkMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// A flat quad at sea level, present only if some terrain here is underwater.
    pub water: Option<[Vertex; 4]>,
    /// Bounding box, for culling.
    pub min: [f32; 3],
    pub max: [f32; 3],
}

pub fn rgb(c: u32) -> [f32; 3] {
    [
        ((c >> 16) & 0xFF) as f32 / 255.0,
        ((c >> 8) & 0xFF) as f32 / 255.0,
        (c & 0xFF) as f32 / 255.0,
    ]
}

pub fn chunks_per_side(world: &World) -> u32 {
    world.size / CHUNK
}

/// Piecewise-linear colour ramp; `stops` are `(position, 0xRRGGBB)` in ascending order.
fn gradient(stops: &[(f32, u32)], t: f32) -> [f32; 3] {
    let t = t.clamp(stops[0].0, stops[stops.len() - 1].0);
    for pair in stops.windows(2) {
        let ((t0, c0), (t1, c1)) = (pair[0], pair[1]);
        if t <= t1 {
            let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
            let (a, b) = (rgb(c0), rgb(c1));
            return [
                a[0] + (b[0] - a[0]) * f,
                a[1] + (b[1] - a[1]) * f,
                a[2] + (b[2] - a[2]) * f,
            ];
        }
    }
    rgb(stops[stops.len() - 1].1)
}

fn terrain_color(world: &World, h: f32) -> [f32; 3] {
    let sea = world.sea_level;
    if h <= sea {
        // Seabed: sandy shallows fading to deep blue.
        let depth = (sea - h) / sea.max(f32::EPSILON);
        gradient(&[(0.0, 0xA39F7C), (0.2, 0x6F8F8E), (1.0, 0x1F3D56)], depth)
    } else {
        let rel = (h - sea) / (RELIEF - sea).max(f32::EPSILON);
        gradient(
            &[
                (0.0, 0xD6C58F),
                (0.04, 0xD6C58F),
                (0.09, 0x4F8A47),
                (0.45, 0x2F6A3A),
                (0.62, 0x6F6A5C),
                (0.85, 0x8A857A),
                (0.95, 0xF0F3F6),
                (1.0, 0xFFFFFF),
            ],
            rel,
        )
    }
}

/// Surface normal at a corner from the neighbouring heights (central differences).
fn normal(world: &World, x: i64, z: i64) -> [f32; 3] {
    let dx = (world.corner(x + 1, z) - world.corner(x - 1, z))
        / ((x + 1).min(world.size as i64) - (x - 1).max(0)) as f32;
    let dz = (world.corner(x, z + 1) - world.corner(x, z - 1))
        / ((z + 1).min(world.size as i64) - (z - 1).max(0)) as f32;
    let l = (dx * dx + 1.0 + dz * dz).sqrt();
    [-dx / l, 1.0 / l, -dz / l]
}

pub fn build_chunk(world: &World, cx: u32, cz: u32) -> ChunkMesh {
    let side = CHUNK + 1;
    let (x0, z0) = ((cx * CHUNK) as i64, (cz * CHUNK) as i64);

    let mut vertices = Vec::with_capacity((side * side) as usize);
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for j in 0..side as i64 {
        for i in 0..side as i64 {
            let (x, z) = (x0 + i, z0 + j);
            let h = world.corner(x, z);
            lo = lo.min(h);
            hi = hi.max(h);
            vertices.push(Vertex {
                pos: [x as f32, h, z as f32],
                normal: normal(world, x, z),
                color: terrain_color(world, h),
            });
        }
    }

    let mut indices = Vec::with_capacity((CHUNK * CHUNK * 6) as usize);
    for j in 0..CHUNK {
        for i in 0..CHUNK {
            let a = j * side + i;
            let (b, c, d) = (a + 1, a + side, a + side + 1);
            indices.extend([a, c, b, b, c, d]);
        }
    }

    let sea = world.sea_level;
    let water = (lo < sea).then(|| {
        let v = |x: i64, z: i64| Vertex {
            pos: [x as f32, sea, z as f32],
            normal: [0.0, 1.0, 0.0],
            color: rgb(0x2A6FB0),
        };
        let c = CHUNK as i64;
        [v(x0, z0), v(x0, z0 + c), v(x0 + c, z0 + c), v(x0 + c, z0)]
    });
    let top = if water.is_some() { hi.max(sea) } else { hi };

    ChunkMesh {
        vertices,
        indices,
        water,
        min: [x0 as f32, lo.min(sea), z0 as f32],
        max: [(x0 + CHUNK as i64) as f32, top, (z0 + CHUNK as i64) as f32],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        World::generate_with_id(1, 11, 0, 1)
    }

    #[test]
    fn chunk_is_well_formed() {
        let w = world();
        let m = build_chunk(&w, 0, 0);
        let side = (CHUNK + 1) as usize;
        assert_eq!(m.vertices.len(), side * side);
        assert_eq!(m.indices.len(), (CHUNK * CHUNK * 6) as usize);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        assert!(
            m.vertices
                .iter()
                .all(|v| v.pos[1] >= m.min[1] && v.pos[1] <= m.max[1])
        );
    }

    #[test]
    fn chunk_seams_share_normals_and_heights() {
        let w = world();
        let left = build_chunk(&w, 0, 0);
        let right = build_chunk(&w, 1, 0);
        let side = (CHUNK + 1) as usize;
        for j in 0..side {
            let l = left.vertices[j * side + CHUNK as usize];
            let r = right.vertices[j * side];
            assert_eq!(l.pos, r.pos);
            assert_eq!(l.normal, r.normal);
        }
    }

    #[test]
    fn normals_are_unit_and_point_up() {
        let w = world();
        for v in build_chunk(&w, 1, 1).vertices {
            let n = v.normal;
            assert!((n[0] * n[0] + n[1] * n[1] + n[2] * n[2] - 1.0).abs() < 1e-4);
            assert!(n[1] > 0.0);
        }
    }

    #[test]
    fn water_appears_only_where_terrain_dips_below_sea() {
        let w = world();
        let n = chunks_per_side(&w);
        let mut wet = 0;
        for cz in 0..n {
            for cx in 0..n {
                let m = build_chunk(&w, cx, cz);
                assert_eq!(
                    m.water.is_some(),
                    m.vertices.iter().any(|v| v.pos[1] < w.sea_level)
                );
                wet += m.water.is_some() as u32;
            }
        }
        assert!(wet > 0, "a 30% water world should have some wet chunks");
    }
}
