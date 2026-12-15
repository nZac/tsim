//! Builds the 3D geometry for a world. Everything is flat-coloured triangles
//! with a normal for simple directional lighting.

use crate::world::World;
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
}

#[derive(Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

pub fn rgb(c: u32) -> [f32; 3] {
    [
        ((c >> 16) & 0xFF) as f32 / 255.0,
        ((c >> 8) & 0xFF) as f32 / 255.0,
        (c & 0xFF) as f32 / 255.0,
    ]
}

const TILE_A: u32 = 0x3C6E47;
const TILE_B: u32 = 0x356340;
const MARKER: u32 = 0xC0392B;
const TOWER: u32 = 0xE0B040;
const PILLAR: u32 = 0x4A78C2;

impl Mesh {
    fn quad(&mut self, corners: [[f32; 3]; 4], normal: [f32; 3], color: [f32; 3]) {
        let base = self.vertices.len() as u32;
        for pos in corners {
            self.vertices.push(Vertex { pos, normal, color });
        }
        self.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub fn add_box(&mut self, min: [f32; 3], max: [f32; 3], color: [f32; 3]) {
        let [x0, y0, z0] = min;
        let [x1, y1, z1] = max;
        self.quad(
            [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
            [0.0, 1.0, 0.0],
            color,
        );
        self.quad(
            [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
            [1.0, 0.0, 0.0],
            color,
        );
        self.quad(
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            [-1.0, 0.0, 0.0],
            color,
        );
        self.quad(
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [0.0, 0.0, 1.0],
            color,
        );
        self.quad(
            [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
            [0.0, 0.0, -1.0],
            color,
        );
    }
}

/// A checkered ground plane, a red marker tile at the origin corner, a yellow
/// tower in the middle and four blue pillars so orientation is easy to read.
pub fn build_world(world: &World) -> Mesh {
    let mut m = Mesh::default();
    let n = world.size as i32;
    for z in 0..n {
        for x in 0..n {
            let color = if x == 0 && z == 0 {
                MARKER
            } else if (x + z) % 2 == 0 {
                TILE_A
            } else {
                TILE_B
            };
            let (x0, z0) = (x as f32, z as f32);
            m.quad(
                [
                    [x0, 0.0, z0],
                    [x0, 0.0, z0 + 1.0],
                    [x0 + 1.0, 0.0, z0 + 1.0],
                    [x0 + 1.0, 0.0, z0],
                ],
                [0.0, 1.0, 0.0],
                rgb(color),
            );
        }
    }

    let c = (n / 2) as f32 + 0.5;
    m.add_box(
        [c - 0.35, 0.0, c - 0.35],
        [c + 0.35, 2.0, c + 0.35],
        rgb(TOWER),
    );
    let edge = (n - 5).max(4) as f32 + 0.5;
    for (px, pz) in [(4.5, 4.5), (edge, 4.5), (4.5, edge), (edge, edge)] {
        m.add_box(
            [px - 0.3, 0.0, pz - 0.3],
            [px + 0.3, 1.0, pz + 0.3],
            rgb(PILLAR),
        );
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_is_well_formed() {
        let world = World {
            id: 1,
            seed: 1,
            size: 32,
        };
        let m = build_world(&world);
        assert!(m.indices.len() % 3 == 0);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        // 1024 ground quads + (1 tower + 4 pillars) * 5 faces
        assert_eq!(m.vertices.len(), (1024 + 25) * 4);
    }
}
