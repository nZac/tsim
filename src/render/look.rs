//! The look of the scene in one place: the sun, the ambient light, the sky and
//! the fog. These are linear RGB values. The light values are amounts of light,
//! not paint, so they can go above 1 and are added and multiplied like light.
//! Tune them here.

use crate::render::camera::Camera;
use crate::render::math::{Mat4, normalize};
use bytemuck::{Pod, Zeroable};

/// The sun's height above the horizon, in degrees. Low enough that slopes facing
/// away from it fall into shade, so the relief reads.
pub const SUN_ELEVATION: f32 = 40.0;
/// The sun's compass direction, in degrees around the vertical axis.
pub const SUN_AZIMUTH: f32 = 35.0;
/// Warm, bright sunlight.
pub const SUN_COLOR: [f32; 3] = [1.45, 1.32, 1.10];
/// Ambient light from the sky, reaching faces that point up: cool blue.
pub const SKY_AMBIENT: [f32; 3] = [0.24, 0.30, 0.42];
/// Ambient light bounced off the ground, reaching faces that point down: warm and dim.
pub const GROUND_AMBIENT: [f32; 3] = [0.16, 0.14, 0.11];
/// Overall brightness before tone mapping.
pub const EXPOSURE: f32 = 0.8;

/// Sky straight up, as displayed (after tone mapping).
pub const ZENITH: [f32; 3] = [0.16, 0.33, 0.66];
/// Sky at the horizon: a pale haze. Distant ground fades into this.
pub const HORIZON: [f32; 3] = [0.62, 0.71, 0.80];
/// Background where nothing is drawn (before the sky pass, and in menus).
pub const CLEAR: [f32; 3] = HORIZON;

/// Fog starts this many camera distances from the eye...
pub const FOG_START: f32 = 0.7;
/// ...and is mostly (63%) haze this many camera distances further on, plus `FOG_EXTRA` tiles.
pub const FOG_RANGE: f32 = 1.5;
pub const FOG_EXTRA: f32 = 30.0;

/// Unit vector pointing from the ground towards the sun.
pub fn sun_dir() -> [f32; 3] {
    let (e, a) = (SUN_ELEVATION.to_radians(), SUN_AZIMUTH.to_radians());
    normalize([e.cos() * a.cos(), e.sin(), e.cos() * a.sin()])
}

/// The uniform block every scene shader reads (`Globals` in `shader.wgsl`).
/// Each field is padded to 16 bytes, as WGSL's uniform layout requires.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Globals {
    pub view_proj: Mat4,
    /// Camera position (xyz).
    pub camera_pos: [f32; 4],
    /// The view's forward, right and up vectors (see `Camera::basis`), for the sky.
    pub cam_forward: [f32; 4],
    pub cam_right: [f32; 4],
    pub cam_up: [f32; 4],
    /// Towards the sun (xyz) and the exposure (w).
    pub sun_dir: [f32; 4],
    pub sun_color: [f32; 4],
    pub sky_ambient: [f32; 4],
    pub ground_ambient: [f32; 4],
    pub zenith: [f32; 4],
    pub horizon: [f32; 4],
    /// Fog start distance (x) and 1 / fog range (y).
    pub fog: [f32; 4],
}

fn v4(v: [f32; 3], w: f32) -> [f32; 4] {
    [v[0], v[1], v[2], w]
}

impl Globals {
    pub fn new(camera: &Camera, aspect: f32) -> Self {
        let [f, r, u] = camera.basis(aspect);
        let d = camera.distance();
        Self {
            view_proj: camera.view_proj(aspect),
            camera_pos: v4(camera.eye(), 1.0),
            cam_forward: v4(f, 0.0),
            cam_right: v4(r, 0.0),
            cam_up: v4(u, 0.0),
            sun_dir: v4(sun_dir(), EXPOSURE),
            sun_color: v4(SUN_COLOR, 0.0),
            sky_ambient: v4(SKY_AMBIENT, 0.0),
            ground_ambient: v4(GROUND_AMBIENT, 0.0),
            zenith: v4(ZENITH, 0.0),
            horizon: v4(HORIZON, 0.0),
            // Scaled by the camera distance, so close-ups stay clear and wide
            // views get a sense of depth.
            fog: [d * FOG_START, 1.0 / (d * FOG_RANGE + FOG_EXTRA), 0.0, 0.0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sun_is_a_unit_vector_above_the_horizon() {
        let s = sun_dir();
        let len = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-5);
        assert!(s[1] > 0.0);
    }

    #[test]
    fn globals_match_the_wgsl_layout() {
        // mat4 (64 bytes) + eleven vec4 (16 bytes each).
        assert_eq!(std::mem::size_of::<Globals>(), 64 + 11 * 16);
    }
}
