//! World-to-render units, in one place.
//!
//! Render units are tiles: one tile is 1.0 along X and Z, and heights use the
//! same unit. Real objects (buildings, vehicles) are authored in metres and
//! converted here with the world's scale, so a finer grid (fewer metres per
//! tile) changes only `World::scale()`. Per-tile pieces (road widths, plot
//! insets, decal lifts) stay tile fractions, because they should shrink with
//! the tile.

use crate::world::Scale;

/// `metres` in render units (tiles) at `scale`.
pub fn m(scale: Scale, metres: f32) -> f32 {
    scale.tiles(metres)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metres_follow_the_scale() {
        assert!((m(Scale::LEGACY, 12.0) - 1.0).abs() < 1e-6);
        let fine = Scale {
            metres_per_tile: 6.0,
        };
        assert!((m(fine, 3.0) - 0.5).abs() < 1e-6);
    }
}
