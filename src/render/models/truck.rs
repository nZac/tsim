//! A truck: a cab in its company's colour and an open bed showing its load.

use super::{MeshBuf, oriented_box};
use crate::world::World;

/// A truck at `pos` facing `heading`: a cab in its company's colour and an
/// open box showing its load.
#[allow(clippy::too_many_arguments)]
pub fn truck(
    buf: &mut MeshBuf,
    world: &World,
    pos: [f32; 2],
    heading: f32,
    color: u32,
    load: u32,
    full: f32,
    selected: bool,
) {
    let g = world.mesh_height(pos[0], pos[1]) + 0.03;
    let (c, s) = (heading.cos(), heading.sin());
    let at = |l: f32| [pos[0] + c * l, pos[1] + s * l];
    let hw = 0.12;
    // Cab at the front, windscreen, then the bed.
    oriented_box(
        buf,
        at(0.2),
        heading,
        0.08,
        hw,
        g + 0.03,
        g + 0.25,
        color,
        color,
    );
    oriented_box(
        buf,
        at(0.24),
        heading,
        0.045,
        hw + 0.004,
        g + 0.15,
        g + 0.23,
        0x26303A,
        0x26303A,
    );
    oriented_box(
        buf,
        at(-0.08),
        heading,
        0.2,
        hw,
        g + 0.03,
        g + 0.12,
        0x4A4A4A,
        0x5A5A5A,
    );
    if full > 0.0 {
        let top = g + 0.12 + 0.13 * full.min(1.0);
        oriented_box(
            buf,
            at(-0.08),
            heading,
            0.18,
            hw - 0.02,
            g + 0.12,
            top,
            load,
            load,
        );
    }
    for l in [-0.2, 0.18] {
        oriented_box(
            buf,
            at(l),
            heading,
            0.05,
            hw + 0.01,
            g,
            g + 0.07,
            0x1A1A1A,
            0x1A1A1A,
        );
    }
    if selected {
        oriented_box(
            buf,
            pos,
            heading,
            0.05,
            0.05,
            g + 0.4,
            g + 0.5,
            0xFFD24A,
            0xFFD24A,
        );
    }
}
