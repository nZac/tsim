//! The world model and deterministic terrain generation.
//!
//! A world is a square grid of tiles. Heights live on tile *corners*, so a world
//! of `size` tiles has `(size + 1)^2` heights. Everything is derived from
//! `(seed, size_step, water_step)`: the same inputs always give the same world,
//! on any machine, which is what lets saves store only those parameters.

use std::time::{SystemTime, UNIX_EPOCH};

/// Selectable world sizes: label and tiles per side. All are multiples of the mesh chunk size.
pub const SIZES: [(&str, u32); 5] = [
    ("S", 64),
    ("M", 128),
    ("L", 256),
    ("XL", 512),
    ("2XL", 1024),
];
/// Selectable water coverage, in percent of the world.
pub const WATER_PCTS: [u32; 5] = [10, 30, 50, 70, 90];
pub const DEFAULT_SIZE_STEP: usize = 1;
pub const DEFAULT_WATER_STEP: usize = 1;

/// How a world's land is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terrain {
    /// Seeded fractal noise with a share of the world under water.
    Generated,
    /// Level ground with no water; the seed and water settings are unused.
    Flat,
}

/// Ground height of a flat world, above its (unused) sea level of zero.
const FLAT_HEIGHT: f32 = 5.0;

/// Vertical range of the terrain in tile units: heights span `0..=RELIEF`.
pub const RELIEF: f32 = 20.0;
/// Wavelength of the largest terrain features, in tiles. Fixed, so bigger worlds
/// hold more landscape rather than a stretched-out one.
const WAVELENGTH: f32 = 128.0;
const OCTAVES: u32 = 6;

/// How big a tile is on the ground.
///
/// Today's grid is `Scale::LEGACY`: 12 m per tile. That is what the drawn
/// world already implies: a road is 0.58 tiles wide (7 m, two 3.5 m lanes),
/// vehicles drive 0.14 tiles right of the centre line (1.7 m, the middle of a
/// lane), and a house fills most of a tile (a 10 m detached house on its plot).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Scale {
    pub metres_per_tile: f32,
}

impl Default for Scale {
    fn default() -> Self {
        Scale::LEGACY
    }
}

impl Scale {
    /// The scale of every world made so far.
    pub const LEGACY: Scale = Scale {
        metres_per_tile: 12.0,
    };

    /// `LEGACY`, for `#[serde(default = ..)]`.
    pub fn legacy() -> Scale {
        Scale::LEGACY
    }


    /// `tiles` tiles in metres.
    pub fn metres(self, tiles: f32) -> f32 {
        tiles * self.metres_per_tile
    }

    /// `metres` metres in tiles.
    pub fn tiles(self, metres: f32) -> f32 {
        metres / self.metres_per_tile
    }
}

/// Time compression (decision D5): vehicles have real speeds and the world
/// real distances, and movement is slowed by this one factor so trips take
/// game days, not game hours. A vehicle covers `real speed / TIME_SCALE` per
/// game hour. A placeholder until the scale track tunes it: 16 000 makes a
/// 48 km/h bus drive 0.25 legacy tiles an hour, the speed buses always had.
pub const TIME_SCALE: f32 = 16_000.0;

#[derive(Clone, Debug)]
pub struct World {
    pub id: u32,
    pub terrain: Terrain,
    pub seed: u64,
    pub size_step: usize,
    pub water_step: usize,
    /// Tiles per side.
    pub size: u32,
    /// Water surface height; terrain below it is underwater.
    pub sea_level: f32,
    /// How big a tile is on the ground (saved as `grid=`).
    scale: Scale,
    /// `(size + 1)^2` corner heights, row-major (`z * (size + 1) + x`).
    heights: Vec<f32>,
}

/// A fresh random seed, for new worlds.
pub fn random_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    splitmix64(nanos ^ 0xA5A5_5A5A_DEAD_BEEF)
}

impl World {
    /// How big a tile is on the ground.
    pub fn scale(&self) -> Scale {
        self.scale
    }

    /// The same world at another scale. Terrain does not depend on the scale
    /// yet; the scale track makes generation follow it.
    pub fn with_scale(mut self, scale: Scale) -> Self {
        self.scale = scale;
        self
    }

    /// Generates a world with a fresh unique id.
    pub fn generate(seed: u64, size_step: usize, water_step: usize) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        Self::generate_with_id(
            (splitmix64(nanos) >> 32) as u32,
            seed,
            size_step,
            water_step,
        )
    }

    pub fn generate_with_id(id: u32, seed: u64, size_step: usize, water_step: usize) -> Self {
        let size_step = size_step.min(SIZES.len() - 1);
        let water_step = water_step.min(WATER_PCTS.len() - 1);
        let size = SIZES[size_step].1;
        let n = size as usize + 1;

        let mut heights = Vec::with_capacity(n * n);
        for z in 0..n {
            for x in 0..n {
                heights.push(fbm(seed, x as f32 / WAVELENGTH, z as f32 / WAVELENGTH));
            }
        }

        // Stretch to exactly 0..=RELIEF so the look doesn't depend on the seed.
        let min = heights.iter().copied().fold(f32::INFINITY, f32::min);
        let max = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let scale = RELIEF / (max - min).max(f32::EPSILON);
        for h in &mut heights {
            *h = (*h - min) * scale;
        }

        // Put the sea level at the height quantile that gives the requested water share.
        let mut sorted = heights.clone();
        let k = ((WATER_PCTS[water_step] as usize * sorted.len()) / 100).min(sorted.len() - 1);
        let sea_level = *sorted.select_nth_unstable_by(k, f32::total_cmp).1;

        Self {
            id,
            terrain: Terrain::Generated,
            seed,
            size_step,
            water_step,
            size,
            sea_level,
            scale: Scale::LEGACY,
            heights,
        }
    }

    /// A level world with no water.
    pub fn flat(id: u32, seed: u64, size_step: usize) -> Self {
        let size_step = size_step.min(SIZES.len() - 1);
        let size = SIZES[size_step].1;
        let n = size as usize + 1;
        Self {
            id,
            terrain: Terrain::Flat,
            seed,
            size_step,
            water_step: 0,
            size,
            sea_level: 0.0,
            scale: Scale::LEGACY,
            heights: vec![FLAT_HEIGHT; n * n],
        }
    }

    /// Like [`World::flat`], with a fresh unique id.
    pub fn flat_new(seed: u64, size_step: usize) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        Self::flat((splitmix64(nanos) >> 32) as u32, seed, size_step)
    }

    pub fn size_label(&self) -> &'static str {
        SIZES[self.size_step].0
    }

    pub fn water_pct(&self) -> u32 {
        match self.terrain {
            Terrain::Generated => WATER_PCTS[self.water_step],
            Terrain::Flat => 0,
        }
    }

    pub fn id_string(&self) -> String {
        format!("{:08X}", self.id)
    }

    /// Height at an integer corner, clamped to the world.
    pub fn corner(&self, x: i64, z: i64) -> f32 {
        let max = self.size as i64;
        let (x, z) = (x.clamp(0, max) as usize, z.clamp(0, max) as usize);
        self.heights[z * (self.size as usize + 1) + x]
    }

    /// Terrain height at a fractional position (bilinear between corners).
    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        let (x0, z0) = (x.floor(), z.floor());
        let (fx, fz) = (x - x0, z - z0);
        let (ix, iz) = (x0 as i64, z0 as i64);
        let top = self.corner(ix, iz) * (1.0 - fx) + self.corner(ix + 1, iz) * fx;
        let bottom = self.corner(ix, iz + 1) * (1.0 - fx) + self.corner(ix + 1, iz + 1) * fx;
        top * (1.0 - fz) + bottom * fz
    }

    /// Terrain height exactly on the rendered mesh, which splits each tile into the
    /// triangles (x,z)-(x,z+1)-(x+1,z) and (x+1,z)-(x,z+1)-(x+1,z+1).
    pub fn mesh_height(&self, x: f32, z: f32) -> f32 {
        let (x0, z0) = (x.floor(), z.floor());
        let (fx, fz) = (x - x0, z - z0);
        let (ix, iz) = (x0 as i64, z0 as i64);
        let a = self.corner(ix, iz);
        let b = self.corner(ix + 1, iz);
        let c = self.corner(ix, iz + 1);
        let d = self.corner(ix + 1, iz + 1);
        if fx + fz <= 1.0 {
            a + (b - a) * fx + (c - a) * fz
        } else {
            d + (c - d) * (1.0 - fx) + (b - d) * (1.0 - fz)
        }
    }

    /// The four corner heights of a tile: (x,z), (x+1,z), (x,z+1), (x+1,z+1).
    pub fn tile_corners(&self, x: u32, z: u32) -> [f32; 4] {
        let (x, z) = (x as i64, z as i64);
        [
            self.corner(x, z),
            self.corner(x + 1, z),
            self.corner(x, z + 1),
            self.corner(x + 1, z + 1),
        ]
    }

    /// Height difference across a tile's corners.
    pub fn tile_slope(&self, x: u32, z: u32) -> f32 {
        let c = self.tile_corners(x, z);
        let hi = c.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let lo = c.iter().copied().fold(f32::INFINITY, f32::min);
        hi - lo
    }

    /// Whether any part of the tile is under water.
    pub fn tile_is_wet(&self, x: u32, z: u32) -> bool {
        self.terrain == Terrain::Generated
            && self.tile_corners(x, z).iter().any(|&h| h < self.sea_level)
    }

    /// Whether a tile is inside the world.
    pub fn contains(&self, x: i64, z: i64) -> bool {
        x >= 0 && z >= 0 && x < self.size as i64 && z < self.size as i64
    }

    /// The visible surface height: terrain, or the water surface where terrain is below it.
    pub fn surface_at(&self, x: f32, z: f32) -> f32 {
        self.height_at(x, z).max(self.sea_level)
    }

    /// Where a ray first meets the surface (terrain or water) inside the world.
    /// Marches in steps that grow with distance, then bisects to refine the hit.
    pub fn raycast(&self, origin: [f32; 3], dir: [f32; 3], max_t: f32) -> Option<[f32; 3]> {
        let size = self.size as f32;
        let at = |t: f32| {
            [
                origin[0] + dir[0] * t,
                origin[1] + dir[1] * t,
                origin[2] + dir[2] * t,
            ]
        };
        let inside = |p: [f32; 3]| p[0] >= 0.0 && p[0] <= size && p[2] >= 0.0 && p[2] <= size;
        let below = |p: [f32; 3]| p[1] <= self.surface_at(p[0], p[2]);

        let (mut prev, mut t) = (0.0f32, 0.0f32);
        while t <= max_t {
            let p = at(t);
            if inside(p) && below(p) {
                let (mut lo, mut hi) = (prev, t);
                for _ in 0..20 {
                    let mid = (lo + hi) / 2.0;
                    let m = at(mid);
                    if inside(m) && below(m) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                let hit = at(hi);
                return inside(hit).then_some(hit);
            }
            prev = t;
            t += 0.25 + t * 0.005;
        }
        None
    }

    /// The tile containing a ground point, clamped to the world.
    pub fn tile_at(&self, x: f32, z: f32) -> (u32, u32) {
        let max = self.size as f32 - 1.0;
        (
            x.floor().clamp(0.0, max) as u32,
            z.floor().clamp(0.0, max) as u32,
        )
    }

    /// The dry-land point closest to the middle of the world, for placing the camera.
    pub fn land_near_centre(&self) -> (f32, f32) {
        let n = self.size as usize + 1;
        let c = self.size as f32 / 2.0;
        let mut best = (c, c);
        let mut best_d = f32::INFINITY;
        for z in 0..n {
            for x in 0..n {
                if self.heights[z * n + x] > self.sea_level {
                    let d = (x as f32 - c).powi(2) + (z as f32 - c).powi(2);
                    if d < best_d {
                        best_d = d;
                        best = (x as f32, z as f32);
                    }
                }
            }
        }
        best
    }

    #[cfg(test)]
    pub fn heights(&self) -> &[f32] {
        &self.heights
    }
}

// ---- noise ----

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// A pseudo-random value in `[0, 1)` for an integer lattice point.
pub fn lattice(seed: u64, x: i32, y: i32) -> f32 {
    let h = splitmix64(
        seed ^ (x as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (y as u32 as u64)
                .wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
                .rotate_left(29),
    );
    (h >> 40) as f32 / (1u32 << 24) as f32
}

fn quintic(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Smooth value noise: bilinear interpolation of lattice values.
pub fn value_noise(seed: u64, x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (quintic(x - x0), quintic(y - y0));
    let (ix, iy) = (x0 as i32, y0 as i32);
    let a = lattice(seed, ix, iy);
    let b = lattice(seed, ix + 1, iy);
    let c = lattice(seed, ix, iy + 1);
    let d = lattice(seed, ix + 1, iy + 1);
    let top = a + (b - a) * fx;
    let bottom = c + (d - c) * fx;
    top + (bottom - top) * fy
}

/// Fractal noise: several octaves of value noise, each finer and fainter.
fn fbm(seed: u64, x: f32, y: f32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
    for octave in 0..OCTAVES {
        // A different lattice per octave avoids the octaves lining up.
        let s = splitmix64(seed.wrapping_add(octave as u64 * 0x1234_5679));
        sum += amp * value_noise(s, x * freq, y * freq);
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_scale_converts_both_ways() {
        let w = World::flat(1, 1, 0);
        let s = w.scale();
        assert_eq!(s, Scale::LEGACY);
        assert_eq!(s.metres(2.0), 24.0);
        assert_eq!(s.tiles(s.metres(3.5)), 3.5);
        // A 48 km/h bus under TIME_SCALE drives today's 0.25 tiles an hour.
        let per_hour = s.tiles(48_000.0 / TIME_SCALE);
        assert_eq!(per_hour, 0.25);
        let fine = w.with_scale(Scale {
            metres_per_tile: 6.0,
        });
        assert_eq!(fine.scale().tiles(12.0), 2.0);
    }

    #[test]
    fn same_inputs_same_world() {
        let a = World::generate_with_id(1, 42, 0, 1);
        let b = World::generate_with_id(2, 42, 0, 1);
        assert_eq!(a.heights(), b.heights());
        assert_eq!(a.sea_level, b.sea_level);
    }

    #[test]
    fn different_seeds_differ() {
        let a = World::generate_with_id(1, 42, 0, 1);
        let b = World::generate_with_id(1, 43, 0, 1);
        assert_ne!(a.heights(), b.heights());
    }

    #[test]
    fn heights_span_the_relief() {
        let w = World::generate_with_id(1, 7, 0, 1);
        let min = w.heights().iter().copied().fold(f32::INFINITY, f32::min);
        let max = w
            .heights()
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        assert_eq!(min, 0.0);
        assert!((max - RELIEF).abs() < 1e-3);
        assert_eq!(w.heights().len(), 65 * 65);
    }

    #[test]
    fn water_share_matches_every_step() {
        for (step, pct) in WATER_PCTS.iter().enumerate() {
            let w = World::generate_with_id(1, 99, 0, step);
            let below = w.heights().iter().filter(|&&h| h < w.sea_level).count();
            let share = below as f32 / w.heights().len() as f32 * 100.0;
            assert!(
                (share - *pct as f32).abs() < 1.0,
                "step {step}: wanted {pct}%, got {share:.1}%"
            );
        }
    }

    #[test]
    fn terrain_is_continuous() {
        let w = World::generate_with_id(1, 5, 0, 1);
        // Neighbouring corners should differ gently, not like white noise.
        let mut worst = 0.0f32;
        for z in 0..64 {
            for x in 0..64 {
                worst = worst.max((w.corner(x, z) - w.corner(x + 1, z)).abs());
            }
        }
        assert!(worst < RELIEF / 4.0, "steepest step {worst}");
    }

    #[test]
    fn ray_straight_down_hits_the_tile_below() {
        let w = World::generate_with_id(1, 3, 0, 1);
        let hit = w
            .raycast([10.5, 100.0, 20.5], [0.0, -1.0, 0.0], 200.0)
            .expect("hit");
        assert!((hit[0] - 10.5).abs() < 1e-3 && (hit[2] - 20.5).abs() < 1e-3);
        assert!((hit[1] - w.surface_at(10.5, 20.5)).abs() < 0.01);
        assert_eq!(w.tile_at(hit[0], hit[2]), (10, 20));
    }

    #[test]
    fn rays_that_leave_the_world_miss() {
        let w = World::generate_with_id(1, 3, 0, 1);
        assert!(
            w.raycast([-50.0, 100.0, 20.0], [0.0, -1.0, 0.0], 400.0)
                .is_none()
        );
        assert!(
            w.raycast([10.0, 100.0, 10.0], [0.0, 1.0, 0.0], 400.0)
                .is_none()
        );
    }

    #[test]
    fn slanted_ray_hits_where_the_surface_is() {
        let w = World::generate_with_id(1, 3, 0, 1);
        let d: [f32; 3] = [0.3, -0.8, 0.35];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let d = [d[0] / len, d[1] / len, d[2] / len];
        let hit = w.raycast([5.0, 40.0, 5.0], d, 500.0).expect("hit");
        assert!(
            (hit[1] - w.surface_at(hit[0], hit[2])).abs() < 0.05,
            "ended on the surface"
        );
    }

    #[test]
    fn camera_start_is_on_land_even_in_a_watery_world() {
        for step in 0..WATER_PCTS.len() {
            let w = World::generate_with_id(1, 3, 0, step);
            let (x, z) = w.land_near_centre();
            assert!(w.height_at(x, z) > w.sea_level, "water step {step}");
        }
    }

    #[test]
    fn mesh_height_follows_the_two_triangles() {
        let w = World::generate_with_id(1, 5, 0, 1);
        let c = w.tile_corners(10, 20);
        assert_eq!(w.mesh_height(10.0, 20.0), c[0]);
        assert!((w.mesh_height(11.0 - 1e-6, 20.0) - c[1]).abs() < 1e-3);
        // On the diagonal, the height is the average of the diagonal's ends.
        assert!((w.mesh_height(10.5, 20.5) - (c[1] + c[2]) / 2.0).abs() < 1e-4);
    }

    #[test]
    fn height_at_matches_corners() {
        let w = World::generate_with_id(1, 5, 0, 1);
        assert_eq!(w.height_at(10.0, 20.0), w.corner(10, 20));
        let mid = w.height_at(10.5, 20.0);
        let (a, b) = (w.corner(10, 20), w.corner(11, 20));
        assert!((mid - (a + b) / 2.0).abs() < 1e-4);
    }
}
