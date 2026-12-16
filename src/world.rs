//! The world model and deterministic terrain generation.
//!
//! A world is a square grid of tiles. Heights live on tile *corners*, so a world
//! of `size` tiles has `(size + 1)^2` heights. Everything is derived from
//! `(seed, size_step, water_step)`: the same inputs always give the same world,
//! on any machine, which is what lets saves store only those parameters.

use std::time::{SystemTime, UNIX_EPOCH};

/// Selectable world sizes: label and metres per side. The land is the same at
/// every scale; a finer grid puts more tiles on it. Each divides into whole
/// mesh chunks (32 tiles) at both `Scale::LEGACY` and `Scale::NEW`.
pub const SIZES: [(&str, u32); 5] = [
    ("S", 768),
    ("M", 1_536),
    ("L", 3_072),
    ("XL", 6_144),
    ("2XL", 12_288),
];
/// Selectable water coverage, in percent of the world.
pub const WATER_PCTS: [u32; 5] = [10, 30, 50, 70, 90];
/// New worlds default to L: 3 km a side.
pub const DEFAULT_SIZE_STEP: usize = 2;

/// Tiles per side of size step `step` at `scale`.
pub fn tiles_per_side(step: usize, scale: Scale) -> u32 {
    let metres = SIZES[step.min(SIZES.len() - 1)].1 as f32;
    (metres / scale.metres_per_tile).round() as u32
}

/// Whether size step `step` divides into whole 32-tile mesh chunks at `scale`
/// (true for `Scale::LEGACY` and `Scale::NEW`; saves with another `grid=`
/// must pass it).
pub fn grid_fits(step: usize, scale: Scale) -> bool {
    let tiles = SIZES[step.min(SIZES.len() - 1)].1 as f32 / scale.metres_per_tile;
    tiles.fract() == 0.0 && tiles >= 32.0 && (tiles as u32).is_multiple_of(32)
}

/// A size step's side as text, in kilometres ("3.1 KM", as the UI writes).
pub fn size_km(step: usize) -> String {
    format!(
        "{:.1} KM",
        SIZES[step.min(SIZES.len() - 1)].1 as f32 / 1000.0
    )
}
pub const DEFAULT_WATER_STEP: usize = 1;

/// How a world's land is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terrain {
    /// Seeded fractal noise with a share of the world under water.
    Generated,
    /// Level ground with no water; the seed and water settings are unused.
    Flat,
}

/// Ground height of a flat world in metres, above its (unused) sea level of zero.
const FLAT_HEIGHT_M: f32 = 60.0;

/// Vertical range of the terrain in metres: heights span `0..=RELIEF_M`
/// (`World::relief` gives it in tiles).
pub const RELIEF_M: f32 = 240.0;
/// Wavelength of the largest terrain features, in metres. Fixed, so bigger
/// worlds hold more landscape rather than a stretched-out one, and the noise
/// is sampled in metres, so a seed gives the same landscape at any scale.
const WAVELENGTH_M: f32 = 1_536.0;
const OCTAVES: u32 = 6;

/// How big a tile is on the ground.
///
/// New worlds use `Scale::NEW`, 6 m per tile: a road tile holds a 5.5 m
/// carriageway (two 2.75 m lanes) between 0.25 m kerbs, and a house plot is
/// a 6 m terrace frontage. Worlds made before it use `Scale::LEGACY`, 12 m per
/// tile (a 7 m road with pavements, a detached house per plot); saves record
/// which in `grid=`.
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

    /// The grid of new worlds: twice as many tiles per side as `LEGACY` over
    /// the same land.
    pub const NEW: Scale = Scale {
        metres_per_tile: 6.0,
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

    /// Vertical range of generated terrain, in tiles (`RELIEF_M` at this scale).
    pub fn relief(&self) -> f32 {
        self.scale.tiles(RELIEF_M)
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

    /// A generated world on the grid of new worlds (`Scale::NEW`).
    pub fn generate_with_id(id: u32, seed: u64, size_step: usize, water_step: usize) -> Self {
        Self::generate_at(id, seed, size_step, water_step, Scale::NEW)
    }

    /// A generated world at `scale`. The noise is sampled in metres, so the
    /// same seed and size give the same landscape at any scale, only with
    /// more or fewer tiles. `Scale::LEGACY` reproduces older worlds exactly.
    pub fn generate_at(
        id: u32,
        seed: u64,
        size_step: usize,
        water_step: usize,
        scale: Scale,
    ) -> Self {
        let size_step = size_step.min(SIZES.len() - 1);
        let water_step = water_step.min(WATER_PCTS.len() - 1);
        let size = tiles_per_side(size_step, scale);
        let n = size as usize + 1;

        // Tiles to wavelengths. Both scales make this a power of two, so a
        // legacy world samples exactly the points it always did.
        let k = scale.metres_per_tile / WAVELENGTH_M;
        let mut heights = Vec::with_capacity(n * n);
        for z in 0..n {
            for x in 0..n {
                heights.push(fbm(seed, x as f32 * k, z as f32 * k));
            }
        }

        // Stretch to exactly 0..=relief so the look doesn't depend on the seed.
        let min = heights.iter().copied().fold(f32::INFINITY, f32::min);
        let max = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let stretch = scale.tiles(RELIEF_M) / (max - min).max(f32::EPSILON);
        for h in &mut heights {
            *h = (*h - min) * stretch;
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
            scale,
            heights,
        }
    }

    /// A level world with no water, on the grid of new worlds.
    pub fn flat(id: u32, seed: u64, size_step: usize) -> Self {
        Self::flat_at(id, seed, size_step, Scale::NEW)
    }

    /// A level world with no water at `scale`.
    pub fn flat_at(id: u32, seed: u64, size_step: usize, scale: Scale) -> Self {
        let size_step = size_step.min(SIZES.len() - 1);
        let size = tiles_per_side(size_step, scale);
        let n = size as usize + 1;
        Self {
            id,
            terrain: Terrain::Flat,
            seed,
            size_step,
            water_step: 0,
            size,
            sea_level: 0.0,
            scale,
            heights: vec![scale.tiles(FLAT_HEIGHT_M); n * n],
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
        let w = World::flat_at(1, 1, 0, Scale::LEGACY);
        let s = w.scale();
        assert_eq!(s, Scale::LEGACY);
        assert_eq!(s.metres(2.0), 24.0);
        assert_eq!(s.tiles(s.metres(3.5)), 3.5);
        // A 48 km/h bus under TIME_SCALE drives 0.25 legacy tiles an hour.
        let per_hour = s.tiles(48_000.0 / TIME_SCALE);
        assert_eq!(per_hour, 0.25);
        let fine = World::flat(1, 1, 0);
        assert_eq!(fine.scale(), Scale::NEW);
        assert_eq!(fine.scale().tiles(12.0), 2.0);
    }

    #[test]
    fn sizes_are_the_same_land_at_every_scale() {
        let legacy: Vec<u32> = (0..SIZES.len())
            .map(|s| tiles_per_side(s, Scale::LEGACY))
            .collect();
        assert_eq!(
            legacy,
            [64, 128, 256, 512, 1024],
            "old saves keep their size"
        );
        for (step, old) in legacy.iter().enumerate() {
            let fine = tiles_per_side(step, Scale::NEW);
            assert_eq!(fine, old * 2);
            assert_eq!(fine % 32, 0, "whole mesh chunks");
            assert_eq!(World::flat(1, 1, step).size, fine);
        }
        assert_eq!(size_km(DEFAULT_SIZE_STEP), "3.1 KM");
    }

    #[test]
    fn legacy_worlds_regenerate_as_before() {
        // The formula every save before the finer grid was made with.
        let w = World::generate_at(1, 42, 0, 1, Scale::LEGACY);
        assert_eq!(w.size, 64);
        let raw: Vec<f32> = (0..65)
            .flat_map(|z| (0..65).map(move |x| fbm(42, x as f32 / 128.0, z as f32 / 128.0)))
            .collect();
        let min = raw.iter().copied().fold(f32::INFINITY, f32::min);
        let max = raw.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let k = 20.0 / (max - min);
        let old: Vec<f32> = raw.iter().map(|h| (h - min) * k).collect();
        assert_eq!(w.heights(), &old[..]);
        assert_eq!(w.relief(), 20.0);
    }

    #[test]
    fn a_seed_gives_the_same_landscape_on_the_finer_grid() {
        let old = World::generate_at(1, 42, 1, 1, Scale::LEGACY);
        let new = World::generate_with_id(1, 42, 1, 1);
        assert_eq!(new.size, old.size * 2);
        // Every legacy corner is a fine corner at twice the index; heights in
        // metres agree to within a few metres (the stretch to the relief sees
        // a few more samples), and land and sea mostly agree.
        let (mut worst, mut same_side, mut n) = (0.0f32, 0, 0);
        for z in 0..=old.size as i64 {
            for x in 0..=old.size as i64 {
                let a = old.scale().metres(old.corner(x, z));
                let b = new.scale().metres(new.corner(2 * x, 2 * z));
                worst = worst.max((a - b).abs());
                same_side += ((a < old.scale().metres(old.sea_level))
                    == (b < new.scale().metres(new.sea_level))) as u32;
                n += 1;
            }
        }
        assert!(worst < 10.0, "heights differ by up to {worst} m");
        assert!(same_side as f32 / n as f32 > 0.97);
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
        assert!((max - w.relief()).abs() < 1e-3);
        assert_eq!(w.heights().len(), 129 * 129);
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
        assert!(worst < w.relief() / 8.0, "steepest step {worst}");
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
