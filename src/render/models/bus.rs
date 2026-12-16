//! A bus: a box in its company's colour with a band of windows and a light roof.

use super::{MeshBuf, oriented_box};
use crate::world::World;

/// A bus at `pos` facing `heading`, in its company's colour.
pub fn bus(
    buf: &mut MeshBuf,
    world: &World,
    pos: [f32; 2],
    heading: f32,
    color: u32,
    selected: bool,
) {
    let g = world.mesh_height(pos[0], pos[1]) + 0.03;
    let (hl, hw) = (0.3, 0.12);
    // The roof is the company colour, lightened, so buses read from above.
    let ch = |shift: u32| {
        let c = (color >> shift) & 0xFF;
        c + (255 - c) * 2 / 5
    };
    let roof = (ch(16) << 16) | (ch(8) << 8) | ch(0);
    oriented_box(buf, pos, heading, hl, hw, g + 0.03, g + 0.27, color, roof);
    // A band of windows, just proud of the body.
    oriented_box(
        buf,
        pos,
        heading,
        hl + 0.004,
        hw + 0.004,
        g + 0.16,
        g + 0.24,
        0x26303A,
        0xE6E6E6,
    );
    // Wheels: dark blocks at the corners.
    for l in [-0.19, 0.19] {
        oriented_box(
            buf,
            [pos[0] + heading.cos() * l, pos[1] + heading.sin() * l],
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
