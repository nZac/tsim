//! An orbit camera: it looks at a point on the ground from a distance, with a
//! yaw (rotation about the vertical axis) and a pitch (height above the ground).
//!
//! World axes: X and Z are the ground plane (tile coordinates), Y is up.
//! `x`/`y` below are the ground point as (X, Z).
//!
//! The zoom is in metres, not tiles: `distance_m` is `BASE_DISTANCE_M / zoom`
//! at any grid, so a saved zoom shows the same stretch of land whatever the
//! world's scale. `distance` gives it in tiles (render units, see
//! `render::units`) for the maths.

use crate::render::math::{self, Mat4};
use crate::world::Scale;
use std::f32::consts::FRAC_PI_2;

pub const FOV_Y: f32 = 0.785; // ~45 degrees
/// Eye-to-target distance at zoom 1, in metres.
pub const BASE_DISTANCE_M: f32 = 288.0;
/// Out to about 14 km, enough to see all of the biggest world.
pub const MIN_ZOOM: f32 = 0.02;
/// In to 36 m, close enough to see a bus's windows.
pub const MAX_ZOOM: f32 = 8.0;
/// Where a new game starts: about 600 m out, a whole town in view.
pub const DEFAULT_ZOOM: f32 = 0.5;
pub const MIN_PITCH: f32 = 0.15;
pub const MAX_PITCH: f32 = 1.45;
pub const DEFAULT_PITCH: f32 = 0.6;

#[derive(Clone, Debug)]
pub struct Camera {
    /// Look-at point on the ground (X, Z in tiles).
    pub x: f32,
    pub y: f32,
    /// Height of the look-at point above the ground plane (follows the terrain).
    pub focus_y: f32,
    pub zoom: f32,
    /// Target yaw in quarter turns.
    pub rot_steps: i32,
    /// Current (animated) yaw in radians.
    pub angle: f32,
    /// Angle above the ground plane in radians.
    pub pitch: f32,
    /// The world's metres per tile, turning the zoom into a distance in tiles.
    pub scale: Scale,
}

impl Camera {
    /// Looking at the middle of a world of `size` tiles at `scale`.
    pub fn centered(size: u32, scale: Scale) -> Self {
        let c = size as f32 / 2.0;
        Self {
            x: c,
            y: c,
            focus_y: 0.0,
            zoom: 1.0,
            rot_steps: 0,
            angle: 0.0,
            pitch: DEFAULT_PITCH,
            scale,
        }
    }

    pub fn target_angle(&self) -> f32 {
        self.rot_steps as f32 * FRAC_PI_2
    }

    /// Eye-to-target distance in tiles.
    pub fn distance(&self) -> f32 {
        self.scale.tiles(self.distance_m())
    }

    /// Eye-to-target distance in metres.
    pub fn distance_m(&self) -> f32 {
        BASE_DISTANCE_M / self.zoom
    }

    pub fn rotate(&mut self, steps: i32) {
        self.rot_steps += steps;
    }

    pub fn zoom_by(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    }

    /// Keeps the look-at point inside a world of `size` tiles.
    pub fn clamp_to(&mut self, size: u32) {
        self.x = self.x.clamp(0.0, size as f32);
        self.y = self.y.clamp(0.0, size as f32);
    }

    pub fn pitch_by(&mut self, delta: f32) {
        self.pitch = (self.pitch + delta).clamp(MIN_PITCH, MAX_PITCH);
    }

    /// Eases the animated yaw towards the target.
    pub fn update(&mut self, dt: f32) {
        let t = self.target_angle();
        let d = t - self.angle;
        if d.abs() < 0.001 {
            self.angle = t;
        } else {
            self.angle += d * (dt * 10.0).min(1.0);
        }
    }

    /// Pans along the ground by a screen-relative amount (right/down positive), in tiles.
    pub fn pan_screen(&mut self, right: f32, down: f32) {
        let (s, c) = self.angle.sin_cos();
        self.x += c * right + s * down;
        self.y += -s * right + c * down;
    }

    pub fn eye(&self) -> [f32; 3] {
        let (sa, ca) = self.angle.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let d = self.distance();
        [
            self.x + d * cp * sa,
            self.focus_y + d * sp,
            self.y + d * cp * ca,
        ]
    }

    /// The world-space ray through a point on screen, as `(origin, direction)`.
    /// `ndc_x` and `ndc_y` run -1..1 from left to right and bottom to top.
    pub fn ray(&self, ndc_x: f32, ndc_y: f32, aspect: f32) -> ([f32; 3], [f32; 3]) {
        let [f, right, up] = self.basis(aspect);
        let dir = [
            f[0] + right[0] * ndc_x + up[0] * ndc_y,
            f[1] + right[1] * ndc_x + up[1] * ndc_y,
            f[2] + right[2] * ndc_x + up[2] * ndc_y,
        ];
        (self.eye(), math::normalize(dir))
    }

    /// The view's forward unit vector, and its right and up vectors scaled so that
    /// `forward + right * ndc_x + up * ndc_y` points through that spot on screen.
    pub fn basis(&self, aspect: f32) -> [[f32; 3]; 3] {
        let f = math::normalize(math::sub([self.x, self.focus_y, self.y], self.eye()));
        let right = math::normalize(math::cross(f, [0.0, 1.0, 0.0]));
        let up = math::cross(right, f);
        let t = (FOV_Y / 2.0).tan();
        let scale = |v: [f32; 3], k: f32| [v[0] * k, v[1] * k, v[2] * k];
        [f, scale(right, aspect * t), scale(up, t)]
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = math::look_at(self.eye(), [self.x, self.focus_y, self.y], [0.0, 1.0, 0.0]);
        // Scale the clip planes with distance so depth precision holds from close-up to world view.
        let d = self.distance();
        let far = d * 2.0 + self.scale.tiles(36_000.0);
        let near = (d * 0.02).max(self.scale.tiles(1.2));
        let proj = math::perspective(FOV_Y, aspect, near, far);
        math::mul(&proj, &view)
    }

    /// Tiles per pixel at the look-at point, for turning mouse drags into pans.
    pub fn tiles_per_pixel(&self, view_height: f32) -> f32 {
        2.0 * self.distance() * (FOV_Y / 2.0).tan() / view_height.max(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ndc(cam: &Camera, x: f32, z: f32) -> (f32, f32) {
        let p = math::project(&cam.view_proj(16.0 / 9.0), [x, 0.0, z]);
        (p[0], p[1])
    }

    #[test]
    fn look_at_point_is_screen_centre() {
        let cam = Camera::centered(32, Scale::LEGACY);
        let (x, y) = ndc(&cam, 16.0, 16.0);
        assert!(x.abs() < 1e-4 && y.abs() < 1e-4);
    }

    #[test]
    fn quarter_turns_rotate_view_and_four_return() {
        let mut cam = Camera::centered(32, Scale::LEGACY);
        let before = ndc(&cam, 20.0, 16.0);
        cam.rotate(1);
        cam.angle = cam.target_angle();
        let after = ndc(&cam, 20.0, 16.0);
        assert!((before.0 - after.0).abs() > 0.05 || (before.1 - after.1).abs() > 0.05);
        cam.rotate(3);
        cam.angle = cam.target_angle();
        let full = ndc(&cam, 20.0, 16.0);
        assert!((before.0 - full.0).abs() < 1e-3 && (before.1 - full.1).abs() < 1e-3);
    }

    #[test]
    fn pan_right_moves_view_right() {
        for steps in 0..4 {
            let mut cam = Camera::centered(32, Scale::LEGACY);
            cam.rot_steps = steps;
            cam.angle = cam.target_angle();
            let p = (cam.x, cam.y);
            cam.pan_screen(1.0, 0.0);
            let (sx, sy) = ndc(&cam, p.0, p.1);
            assert!(sx < 0.0 && sy.abs() < 1e-3, "steps={steps} sx={sx} sy={sy}");
        }
    }

    #[test]
    fn pan_down_moves_view_toward_viewer() {
        let mut cam = Camera::centered(32, Scale::LEGACY);
        let p = (cam.x, cam.y);
        cam.pan_screen(0.0, 1.0);
        let (_, sy) = ndc(&cam, p.0, p.1);
        assert!(
            sy > 0.0,
            "old centre should now be above screen centre, got {sy}"
        );
    }

    #[test]
    fn centre_ray_points_at_the_look_at_point() {
        let mut cam = Camera::centered(32, Scale::LEGACY);
        cam.rot_steps = 1;
        cam.angle = cam.target_angle();
        let (o, d) = cam.ray(0.0, 0.0, 16.0 / 9.0);
        // Walk the ray to the ground height of the look-at point.
        let t = (cam.focus_y - o[1]) / d[1];
        let hit = [o[0] + d[0] * t, o[2] + d[2] * t];
        assert!((hit[0] - cam.x).abs() < 1e-3 && (hit[1] - cam.y).abs() < 1e-3);
    }

    #[test]
    fn rays_agree_with_the_projection() {
        // Projecting a point on a ray should land back at the pixel the ray came from.
        let cam = Camera::centered(32, Scale::LEGACY);
        let aspect = 16.0 / 9.0;
        for (nx, ny) in [(0.5, 0.3), (-0.7, -0.4), (0.9, 0.8)] {
            let (o, d) = cam.ray(nx, ny, aspect);
            let p = [o[0] + d[0] * 30.0, o[1] + d[1] * 30.0, o[2] + d[2] * 30.0];
            let ndc = math::project(&cam.view_proj(aspect), p);
            assert!(
                (ndc[0] - nx).abs() < 1e-3 && (ndc[1] - ny).abs() < 1e-3,
                "{ndc:?} vs {nx},{ny}"
            );
        }
    }

    #[test]
    fn higher_pitch_raises_the_eye() {
        let mut cam = Camera::centered(32, Scale::LEGACY);
        let low = cam.eye()[1];
        cam.pitch_by(0.5);
        assert!(cam.eye()[1] > low);
    }

    #[test]
    fn zoom_and_pitch_are_clamped() {
        let mut cam = Camera::centered(32, Scale::LEGACY);
        for _ in 0..100 {
            cam.zoom_by(2.0);
            cam.pitch_by(1.0);
        }
        assert_eq!(cam.zoom, MAX_ZOOM);
        assert_eq!(cam.pitch, MAX_PITCH);
    }

    #[test]
    fn a_zoom_is_the_same_distance_in_metres_at_any_scale() {
        let old = Camera::centered(64, Scale::LEGACY);
        let new = Camera::centered(128, Scale::NEW);
        assert_eq!(old.distance_m(), new.distance_m());
        assert_eq!(old.distance(), 24.0);
        assert_eq!(new.distance(), 48.0);
    }
}
