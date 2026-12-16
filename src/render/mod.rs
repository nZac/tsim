pub mod camera;
pub mod gpu;
pub mod layers;
pub mod look;
pub mod math;
pub mod mesh;
pub mod models;
pub mod structures;

use crate::sim::Sim;
use crate::sim::roads::Tile;
use crate::world::World;
use camera::Camera;

/// Everything the renderer needs to draw an open world for one frame.
pub struct Frame<'a> {
    pub world: &'a World,
    pub camera: &'a Camera,
    pub sim: &'a Sim,
    /// The tile under the mouse, outlined.
    pub hover: Option<Tile>,
    /// Thickness of the hover outline (1.0 is the original).
    pub outline_width: f32,
    /// How dark sun shadows are, 0..1 (0 turns them off).
    pub shadows: f32,
    /// Tiles to tint (previews of building and bulldozing), with their colours.
    pub overlay: Vec<(Tile, u32)>,
    /// Translucent preview geometry beyond tile tints (e.g. a route), if any.
    pub ghost: Option<structures::MeshBuf>,
    /// Moving things (vehicles), rebuilt every frame.
    pub dynamic: Option<structures::MeshBuf>,
}
