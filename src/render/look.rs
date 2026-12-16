//! The look of the scene in one place: the sun, the ambient light, the sky and
//! the fog. These are linear RGB values. The light values are amounts of light,
//! not paint, so they can go above 1 and are added and multiplied like light.
//! Tune them here.
//!
//! Lengths are multiples of the camera distance or fixed metres (`_M`),
//! turned into tiles (render units, see `render::units`) with the camera's
//! scale.

use crate::render::camera::Camera;
use crate::render::math::{self, Mat4, normalize};
use bytemuck::{Pod, Zeroable};

/// The sun's height above the horizon, in degrees. Low enough that slopes facing
/// away from it fall into shade, so the relief reads.
pub const SUN_ELEVATION: f32 = 40.0;
/// The sun's compass direction, in degrees around the vertical axis.
pub const SUN_AZIMUTH: f32 = 35.0;
/// Warm, bright sunlight.
pub const SUN_COLOR: [f32; 3] = [1.45, 1.32, 1.10];
/// Ambient light from the sky, reaching faces that point up: cool blue.
pub const SKY_AMBIENT: [f32; 3] = [0.32, 0.39, 0.54];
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
/// ...and is mostly (63%) haze this many camera distances further on, plus `FOG_EXTRA_M`.
pub const FOG_RANGE: f32 = 1.5;
pub const FOG_EXTRA_M: f32 = 360.0;

/// How far from the eye, in tiles, the fog has all but hidden the ground
/// (99.9% haze, the same colour as the sky behind): nothing further needs
/// drawing.
pub fn fog_end(camera: &Camera) -> f32 {
    let d = camera.distance();
    d * FOG_START + 2.6 * (d * FOG_RANGE + camera.scale.tiles(FOG_EXTRA_M))
}

/// Shadow map resolution (texels per side).
pub const SHADOW_SIZE: u32 = 2048;
/// The shadow map covers this many camera distances around the look-at point,
/// plus `SHADOW_EXTRA_M`. Smaller is sharper; too small and shadows end
/// visibly at the edges of a wide view.
pub const SHADOW_REACH: f32 = 1.6;
pub const SHADOW_EXTRA_M: f32 = 96.0;
/// Room above and below the terrain in the sun's view, for tall buildings, in metres.
const SHADOW_DEPTH_M: f32 = 960.0;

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
    /// World to shadow-map space: the sun's view and orthographic projection.
    pub light_view_proj: Mat4,
    /// Shadow strength 0..1 (x) and the size of one shadow-map texel in tiles (y).
    pub shadow: [f32; 4],
    /// Seconds since the renderer started (x), for animating the water, and
    /// metres per tile (y), for sizing its waves.
    pub time: [f32; 4],
}

fn v4(v: [f32; 3], w: f32) -> [f32; 4] {
    [v[0], v[1], v[2], w]
}

/// The sun's view-projection for the shadow map, and the size of one of its
/// texels in tiles.
///
/// The sun is so far away that its rays are parallel, so this is an
/// orthographic box: square around the camera's look-at point, sized to what
/// the camera can see, and deep enough for the terrain and buildings. The box
/// is moved only in whole texels: if it slid smoothly with the camera, each
/// shadow edge would land on different texels from frame to frame and shimmer.
pub fn sun_view_proj(camera: &Camera, world_size: f32) -> (Mat4, f32) {
    let tiles = |metres: f32| camera.scale.tiles(metres);
    let radius = (camera.distance() * SHADOW_REACH + tiles(SHADOW_EXTRA_M)).min(world_size * 0.75);
    let texel = 2.0 * radius / SHADOW_SIZE as f32;
    // A fixed view (looking at the world's origin), so only the box moves.
    let s = sun_dir();
    let view = math::look_at([s[0], s[1], s[2]], [0.0; 3], [0.0, 1.0, 0.0]);
    let target = [camera.x, camera.focus_y, camera.y];
    let p = |row: usize| (0..3).map(|k| view[k][row] * target[k]).sum::<f32>() + view[3][row];
    let snap = |v: f32| (v / texel).round() * texel;
    let (cx, cy, cz) = (snap(p(0)), snap(p(1)), p(2));
    let depth = radius + tiles(SHADOW_DEPTH_M);
    let proj = math::orthographic(
        cx - radius,
        cx + radius,
        cy - radius,
        cy + radius,
        -cz - depth,
        -cz + depth,
    );
    (math::mul(&proj, &view), texel)
}

impl Globals {
    pub fn new(camera: &Camera, aspect: f32, world_size: f32, shadows: f32, time: f32) -> Self {
        let [f, r, u] = camera.basis(aspect);
        let d = camera.distance();
        let (light_view_proj, texel) = sun_view_proj(camera, world_size);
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
            fog: [
                d * FOG_START,
                1.0 / (d * FOG_RANGE + camera.scale.tiles(FOG_EXTRA_M)),
                0.0,
                0.0,
            ],
            light_view_proj,
            shadow: [shadows, texel, 0.0, 0.0],
            time: [time, camera.scale.metres_per_tile, 0.0, 0.0],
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
        // Two mat4 (64 bytes each) + thirteen vec4 (16 bytes each).
        assert_eq!(std::mem::size_of::<Globals>(), 2 * 64 + 13 * 16);
    }

    #[test]
    fn the_shadow_box_holds_the_view_and_snaps_to_texels() {
        let mut cam = Camera::centered(128, crate::world::Scale::LEGACY);
        let (m, texel) = sun_view_proj(&cam, 128.0);
        // The look-at point lands inside the box, near its middle and depth.
        let c = math::project(&m, [cam.x, cam.focus_y, cam.y]);
        assert!(c[0].abs() < 0.01 && c[1].abs() < 0.01, "{c:?}");
        assert!(c[2] > 0.1 && c[2] < 0.9, "{c:?}");
        // Points a building's height above and the terrain's floor below fit in depth.
        for y in [-5.0, cam.focus_y + 40.0] {
            let p = math::project(&m, [cam.x, y, cam.y]);
            assert!(p[2] > 0.0 && p[2] < 1.0, "{p:?}");
        }
        // After any pan the box has moved by whole texels: a fixed point lands at
        // the same spot within its texel.
        cam.x += 3.37;
        cam.y -= 1.91;
        let (m2, texel2) = sun_view_proj(&cam, 128.0);
        assert_eq!(texel, texel2);
        let half = SHADOW_SIZE as f32 / 2.0;
        let a = math::project(&m, [10.0, 3.0, 10.0]);
        let b = math::project(&m2, [10.0, 3.0, 10.0]);
        for i in 0..2 {
            let shift = (a[i] - b[i]) * half;
            assert!((shift - shift.round()).abs() < 0.02, "moved {shift} texels");
        }
    }
}
