//! Turns the camera a save holds into the render camera and back. The save
//! stores plain numbers; the render camera's limits are applied here.

use crate::render::camera::{Camera, MAX_PITCH, MAX_ZOOM, MIN_PITCH, MIN_ZOOM};
use crate::save::CameraState;
use crate::world::World;

/// The render camera for a saved one, clamped to the camera's limits and the
/// world.
pub(super) fn from_save(c: CameraState, world: &World) -> Camera {
    let size = world.size;
    let mut camera = Camera::centered(size, world.scale());
    camera.x = c.x;
    camera.y = c.y;
    camera.zoom = c.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    camera.rot_steps = c.rot;
    if let Some(p) = c.pitch {
        camera.pitch = p.clamp(MIN_PITCH, MAX_PITCH);
    }
    camera.angle = camera.target_angle();
    camera.clamp_to(size);
    camera
}

/// What a save stores of the camera.
pub(super) fn to_save(c: &Camera) -> CameraState {
    CameraState {
        x: c.x,
        y: c.y,
        zoom: c.zoom,
        rot: c.rot_steps.rem_euclid(4),
        pitch: Some(c.pitch),
    }
}
