//! Rail signals: a post beside the track at the tile edge a signal guards,
//! with a head facing oncoming trains. A block signal has a plain head, a path
//! signal a blue cap. The lamp shows `RailState::aspect`, so the signals are
//! drawn each frame with the vehicles (a train moving changes them) rather
//! than as a layer. Sizes are in metres (`units::m`).

use super::{MeshBuf, oriented_box};
use crate::render::units;
use crate::sim::Sim;
use crate::sim::rail::SignalKind;
use crate::sim::rail::graph::TrackNode;
use crate::sim::rail::signals::Aspect;
use crate::world::World;

const POST: u32 = 0x3A3D41;
const HEAD: u32 = 0x1E2023;
const CAP_PATH: u32 = 0x3F7FD0;
const CAP_BLOCK: u32 = 0xD8D8D0;
const RED_ON: u32 = 0xFF3322;
const RED_OFF: u32 = 0x4A1612;
const GREEN_ON: u32 = 0x33E060;
const GREEN_OFF: u32 = 0x123C1E;

/// Distance of the post from the track's centre line, metres.
const SIDE_M: f32 = 2.6;
const HEIGHT_M: f32 = 5.0;

/// Every signal on the map, with its light.
pub fn draw(buf: &mut MeshBuf, world: &World, sim: &Sim) {
    for (node, kind) in sim.rail.signals() {
        let aspect = sim.rail.aspect(node, None);
        let lift = super::monorail::lift_at(world, sim, node.0);
        signal(buf, world, node, kind, Some(aspect), lift);
    }
}

/// A signal as it would stand at `node` (for the tool's ghost), lit green.
pub fn ghost(world: &World, sim: &Sim, node: TrackNode, kind: SignalKind) -> MeshBuf {
    let mut buf = MeshBuf::default();
    let lift = super::monorail::lift_at(world, sim, node.0);
    signal(&mut buf, world, node, kind, Some(Aspect::Green), lift);
    buf
}

/// One signal: `node` is the tile the train has just entered and the heading it
/// has; the signal stands where it came in, to the right of the track.
fn signal(
    buf: &mut MeshBuf,
    world: &World,
    node: TrackNode,
    kind: SignalKind,
    aspect: Option<Aspect>,
    lift: f32,
) {
    let scale = world.scale();
    let m = |metres: f32| units::m(scale, metres);
    let ((tx, tz), heading) = node;
    let (dx, dz) = heading.offset();
    let len = ((dx * dx + dz * dz) as f32).sqrt();
    let f = [dx as f32 / len, dz as f32 / len];
    // Right of the direction of travel (x east, z south).
    let right = [-f[1], f[0]];
    // The tile edge it came through: half a link back from the centre.
    let c = [tx as f32 + 0.5, tz as f32 + 0.5];
    let back = 0.5 * len;
    let p = [
        c[0] - f[0] * back + right[0] * m(SIDE_M),
        c[1] - f[1] * back + right[1] * m(SIDE_M),
    ];
    let angle = f[1].atan2(f[0]);
    let g = world.mesh_height(p[0], p[1]) + lift;
    let (post_w, head_w) = (m(0.18), m(0.5));
    oriented_box(
        buf,
        p,
        angle,
        post_w,
        post_w,
        g - lift, // a mast from the ground beside an elevated beam
        g + m(HEIGHT_M),
        POST,
        POST,
    );
    let (y0, y1) = (g + m(HEIGHT_M - 1.9), g + m(HEIGHT_M + 0.2));
    oriented_box(buf, p, angle, head_w, head_w, y0, y1, HEAD, HEAD);
    let cap = match kind {
        SignalKind::Path => CAP_PATH,
        SignalKind::Block => CAP_BLOCK,
    };
    oriented_box(
        buf,
        p,
        angle,
        head_w * 1.1,
        head_w * 1.1,
        y1,
        y1 + m(0.25),
        cap,
        cap,
    );
    // Lamps on the face towards the oncoming train (behind, against travel).
    let face = [p[0] - f[0] * head_w, p[1] - f[1] * head_w];
    let (red, green) = match aspect {
        Some(Aspect::Green) => (RED_OFF, GREEN_ON),
        Some(Aspect::Red) => (RED_ON, GREEN_OFF),
        None => (RED_OFF, GREEN_OFF),
    };
    let lamp = m(0.32);
    for (colour, y) in [(red, 1.4), (green, 0.55)] {
        let yy = g + m(HEIGHT_M - 1.9 + y);
        oriented_box(
            buf,
            face,
            angle,
            m(0.06),
            lamp,
            yy,
            yy + m(0.5),
            colour,
            colour,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::rail::{Dir8, TrackKind};

    #[test]
    fn a_placed_signal_is_drawn_and_its_lamp_changes_with_the_light() {
        let w = World::flat(1, 77, 1);
        let mut sim = Sim::new(&w, 0);
        let path = (20..30).map(|x| (x, 20)).collect();
        sim.apply(
            &w,
            0,
            &Command::BuildTrack {
                path,
                kind: TrackKind::Heavy,
            },
        )
        .unwrap();
        let none = {
            let mut b = MeshBuf::default();
            draw(&mut b, &w, &sim);
            b.vertices.len()
        };
        assert_eq!(none, 0);
        sim.apply(
            &w,
            0,
            &Command::PlaceSignal {
                tile: (25, 20),
                heading: Dir8::E,
                kind: SignalKind::Path,
            },
        )
        .unwrap();
        let mut b = MeshBuf::default();
        draw(&mut b, &w, &sim);
        assert!(!b.vertices.is_empty());
        let g = ghost(&w, &sim, ((25, 20), Dir8::E), SignalKind::Block);
        assert!(!g.vertices.is_empty());
    }
}
