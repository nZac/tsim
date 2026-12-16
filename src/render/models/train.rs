//! Trains: a locomotive and its cars, each placed along the track by
//! `Train::car_poses` (so they bend round curves) and drawn as boxes.
//! Locomotive 18 m, cars 20 m, all 3 m wide, about 4 m high.

use super::vehicles::Pose;
use super::{MeshBuf, oriented_box};
use crate::render::units;
use crate::sim::Sim;
use crate::sim::rail::train::CarPose;
use crate::sim::vehicles::Vehicle;
use crate::world::World;

/// Wheels sit this far above the rail head.
const CLEARANCE_M: f32 = 0.45;
const WIDTH_M: f32 = 3.0;

/// Every car of train `v` at `alpha` of the way through the tick, in its
/// owner's colour. Returns the pose of the locomotive (for the selection
/// marker).
pub fn draw(buf: &mut MeshBuf, world: &World, sim: &Sim, v: &Vehicle, alpha: f32) -> Option<Pose> {
    let t = v.train.as_ref()?;
    let scale = world.scale();
    let color = sim.company(v.owner).color;
    let head = t.prev_head + (t.head - t.prev_head) * alpha;
    let mut first = None;
    for c in t.car_poses(scale, head) {
        let ground = world.mesh_height(c.pos[0], c.pos[1]) + units::m(scale, CLEARANCE_M);
        let pose = Pose {
            pos: c.pos,
            heading: c.heading,
            ground,
            color,
            scale,
        };
        car(buf, &c, &pose);
        first.get_or_insert(pose);
    }
    first
}

/// One car (or the locomotive) at a pose.
fn car(buf: &mut MeshBuf, c: &CarPose, p: &Pose) {
    let (g, hl, hw) = (p.ground, p.m(c.length_m / 2.0 - 0.3), p.m(WIDTH_M / 2.0));
    // Underframe and bogies.
    oriented_box(
        buf,
        p.pos,
        p.heading,
        hl,
        hw - p.m(0.2),
        g,
        g + p.m(0.6),
        0x25282B,
        0x25282B,
    );
    match c.kind {
        None => {
            // Locomotive: body in company colour, a cab at the front and a
            // darker roof.
            oriented_box(
                buf,
                p.pos,
                p.heading,
                hl,
                hw,
                g + p.m(0.6),
                g + p.m(3.3),
                p.color,
                0x3A3F45,
            );
            oriented_box(
                buf,
                p.ahead(c.length_m / 2.0 - 2.4),
                p.heading,
                p.m(1.7),
                hw + p.m(0.05),
                g + p.m(1.9),
                g + p.m(3.0),
                0x26303A,
                0x26303A,
            );
            oriented_box(
                buf,
                p.ahead(-2.0),
                p.heading,
                p.m(3.0),
                hw - p.m(0.5),
                g + p.m(3.3),
                g + p.m(3.9),
                0x4A4F55,
                0x5A5F66,
            );
        }
        Some(crate::sim::rail::CarKind::Coach) => {
            oriented_box(
                buf,
                p.pos,
                p.heading,
                hl,
                hw,
                g + p.m(0.6),
                g + p.m(3.7),
                0xC9CDD4,
                0x8A9098,
            );
            // Windows and the company's stripe.
            oriented_box(
                buf,
                p.pos,
                p.heading,
                hl - p.m(0.4),
                hw + p.m(0.04),
                g + p.m(2.0),
                g + p.m(3.1),
                0x26303A,
                0x26303A,
            );
            oriented_box(
                buf,
                p.pos,
                p.heading,
                hl + p.m(0.02),
                hw + p.m(0.06),
                g + p.m(1.2),
                g + p.m(1.7),
                p.color,
                p.color,
            );
        }
        Some(crate::sim::rail::CarKind::Wagon(cargo)) => {
            // An open wagon showing its load.
            let rim = g + p.m(2.6);
            oriented_box(
                buf,
                p.pos,
                p.heading,
                hl,
                hw,
                g + p.m(0.6),
                rim,
                0x6B4A38,
                0x4A3326,
            );
            if c.load > 0.0 {
                let top = g + p.m(1.0) + p.m(1.7) * c.load.min(1.0);
                let col = cargo.color();
                oriented_box(
                    buf,
                    p.pos,
                    p.heading,
                    hl - p.m(0.25),
                    hw - p.m(0.25),
                    g + p.m(1.0),
                    top,
                    col,
                    col,
                );
            }
        }
    }
}

/// A train as one box at a pose, for places that draw a vehicle in one piece.
pub fn model(buf: &mut MeshBuf, _v: &Vehicle, p: &Pose) {
    let pose = CarPose {
        kind: None,
        pos: p.pos,
        heading: p.heading,
        length_m: crate::sim::rail::train::LOCO_LEN_M,
        load: 0.0,
    };
    car(buf, &pose, p);
}
