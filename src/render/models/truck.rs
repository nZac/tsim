//! A truck: a cab in its company's colour and an open bed showing its load.
//! 7.2 m long, 2.5 m wide.

use super::vehicles::Pose;
use super::{MeshBuf, oriented_box};
use crate::sim::vehicles::{Carries, Vehicle};

pub fn model(buf: &mut MeshBuf, v: &Vehicle, p: &Pose) {
    let (g, color) = (p.ground, p.color);
    let hw = p.m(1.25);
    // Cab at the front, windscreen, then the bed.
    oriented_box(
        buf,
        p.ahead(2.4),
        p.heading,
        p.m(0.96),
        hw,
        g + p.m(0.36),
        g + p.m(3.0),
        color,
        color,
    );
    oriented_box(
        buf,
        p.ahead(2.88),
        p.heading,
        p.m(0.54),
        hw + p.m(0.048),
        g + p.m(1.8),
        g + p.m(2.76),
        0x26303A,
        0x26303A,
    );
    let bed_top = g + p.m(1.44);
    oriented_box(
        buf,
        p.ahead(-0.96),
        p.heading,
        p.m(2.4),
        hw,
        g + p.m(0.36),
        bed_top,
        0x4A4A4A,
        0x5A5A5A,
    );
    let full = v.passengers() as f32 / v.capacity as f32;
    if let (Carries::Cargo(cargo), true) = (v.carries(), full > 0.0) {
        let top = bed_top + p.m(1.56) * full.min(1.0);
        let load = cargo.color();
        oriented_box(
            buf,
            p.ahead(-0.96),
            p.heading,
            p.m(2.16),
            hw - p.m(0.24),
            bed_top,
            top,
            load,
            load,
        );
    }
    for l in [-2.4, 2.16] {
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
