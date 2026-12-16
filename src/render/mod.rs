pub mod camera;
pub mod gpu;
pub mod layers;
pub mod look;
pub mod math;
pub mod mesh;
pub mod models;
pub mod structures;
pub mod units;

use crate::sim::Sim;
use crate::sim::roads::Tile;
use crate::sim::vehicles::VehicleId;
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
    pub ghost: Option<models::MeshBuf>,
    /// How far through the current tick vehicles are drawn (0..1).
    pub alpha: f32,
    /// The vehicle to mark as selected, if any.
    pub selected_vehicle: Option<VehicleId>,
}
