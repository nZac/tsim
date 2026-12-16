//! Previews: translucent tile tints for building and bulldozing.

use super::{MeshBuf, drape};
use crate::sim::roads::Tile;
use crate::world::World;

/// Translucent tile overlays (previews): each tile filled with its colour.
pub fn tiles(world: &World, tiles: &[(Tile, u32)]) -> MeshBuf {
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
