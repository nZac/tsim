//! Camera: position, zoom and rotation, plus the isometric projection.

use std::f32::consts::FRAC_PI_2;

pub const TILE_W: f32 = 64.0;
pub const TILE_H: f32 = 32.0;
pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 4.0;

#[derive(Clone, Debug)]
pub struct Camera {
    /// Look-at point in tile coordinates.
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    /// Target rotation in quarter turns.
    pub rot_steps: i32,
    /// Current (animated) rotation in radians.
    pub angle: f32,
}

impl Camera {
    pub fn centered(size: u32) -> Self {
        let c = size as f32 / 2.0;
        Self {
            x: c,
            y: c,
            zoom: 1.0,
            rot_steps: 0,
            angle: 0.0,
        }
    }

    pub fn target_angle(&self) -> f32 {
        self.rot_steps as f32 * FRAC_PI_2
    }

    pub fn rotate(&mut self, steps: i32) {
        self.rot_steps += steps;
    }

    pub fn zoom_by(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    }

    /// Eases the animated angle towards the target.
    pub fn update(&mut self, dt: f32) {
        let t = self.target_angle();
        let d = t - self.angle;
        if d.abs() < 0.001 {
            self.angle = t;
        } else {
            self.angle += d * (dt * 10.0).min(1.0);
        }
    }

    /// Pans by a screen-relative direction (right/down are positive) in tiles.
    pub fn pan_screen(&mut self, right: f32, down: f32) {
        // Screen right is world (1,-1), screen down is world (1,1), in rotated space.
        let rx = right + down;
        let ry = down - right;
        let (s, c) = self.angle.sin_cos();
        self.x += c * rx + s * ry;
        self.y += -s * rx + c * ry;
    }

    /// Projects a world point (tile units) to screen offset from the screen centre.
    pub fn project(&self, wx: f32, wy: f32) -> (f32, f32) {
        let (dx, dy) = (wx - self.x, wy - self.y);
        let (s, c) = self.angle.sin_cos();
        let rx = c * dx - s * dy;
        let ry = s * dx + c * dy;
        (
            (rx - ry) * TILE_W / 2.0 * self.zoom,
            (rx + ry) * TILE_H / 2.0 * self.zoom,
        )
    }

    /// Depth for painter's ordering: larger is nearer the viewer.
    pub fn depth(&self, wx: f32, wy: f32) -> f32 {
        self.project(wx, wy).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centre_projects_to_origin() {
        let cam = Camera::centered(32);
        assert_eq!(cam.project(16.0, 16.0), (0.0, 0.0));
    }

    #[test]
    fn quarter_turn_rotates_projection() {
        let mut cam = Camera::centered(32);
        let before = cam.project(20.0, 16.0);
        cam.rotate(1);
        cam.angle = cam.target_angle();
        let after = cam.project(20.0, 16.0);
        assert!((before.0 - after.0).abs() > 1.0 || (before.1 - after.1).abs() > 1.0);
        cam.rotate(3);
        cam.angle = cam.target_angle();
        let full = cam.project(20.0, 16.0);
        assert!((before.0 - full.0).abs() < 0.01 && (before.1 - full.1).abs() < 0.01);
    }

    #[test]
    fn pan_right_moves_view_right() {
        for steps in 0..4 {
            let mut cam = Camera::centered(32);
            cam.rot_steps = steps;
            cam.angle = cam.target_angle();
            let p = (cam.x, cam.y);
            cam.pan_screen(1.0, 0.0);
            // The old look-at point should now appear left of centre.
            let (sx, sy) = cam.project(p.0, p.1);
            assert!(sx < 0.0 && sy.abs() < 0.01, "steps={steps} sx={sx} sy={sy}");
        }
    }

    #[test]
    fn zoom_is_clamped() {
        let mut cam = Camera::centered(32);
        for _ in 0..100 {
            cam.zoom_by(2.0);
        }
        assert_eq!(cam.zoom, MAX_ZOOM);
    }
}
