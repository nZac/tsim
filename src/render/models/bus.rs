//! A bus: a body in its company's colour with a band of windows and a light
//! roof. 7.2 m long, 2.5 m wide (a 1950 bus), 2.9 m tall.

use super::vehicles::Pose;
use super::{MeshBuf, oriented_box};
use crate::sim::vehicles::Vehicle;

pub fn model(buf: &mut MeshBuf, _v: &Vehicle, p: &Pose) {
    let (g, color) = (p.ground, p.color);
    let (hl, hw) = (p.m(3.6), p.m(1.25));
    // The roof is the company colour, lightened, so buses read from above.
    let ch = |shift: u32| {
        let c = (color >> shift) & 0xFF;
        c + (255 - c) * 2 / 5
    };
    let roof = (ch(16) << 16) | (ch(8) << 8) | ch(0);
    let body = (g + p.m(0.36), g + p.m(3.24));
    oriented_box(buf, p.pos, p.heading, hl, hw, body.0, body.1, color, roof);
    // A band of windows, just proud of the body.
    let proud = p.m(0.048);
    oriented_box(
        buf,
        p.pos,
        p.heading,
        hl + proud,
        hw + proud,
        g + p.m(1.92),
        g + p.m(2.88),
        0x26303A,
        0xE6E6E6,
    );
    // Wheels: dark blocks at the corners.
    for l in [-2.28, 2.28] {
        oriented_box(
            buf,
            p.ahead(l),
            p.heading,
            p.m(0.6),
            hw + p.m(0.12),
            g,
            g + p.m(0.84),
            0x1A1A1A,
            0x1A1A1A,
        );
    }
}
