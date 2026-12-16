//! Offices by tier: a five-storey concrete block with ribbon windows, and a
//! glass office tower with a setback crown.

use super::MeshBuf;
use super::building::{self, Plot, fullness};
use crate::sim::Sim;
use crate::sim::towns::{House, Zone};
use crate::world::World;

/// Layer: every office.
pub fn build(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    building::each(world, sim, buf, Zone::Office, office);
}

const CONCRETE: [u32; 3] = [0xC9C4B8, 0xB5B1A8, 0xD3CEC2];
const GLASS: [u32; 3] = [0x5E7A94, 0x4F6E86, 0x6A8AA0];
const RIBBON: u32 = 0x344556;

/// An office, drawn by its tier.
pub fn office(buf: &mut MeshBuf, world: &World, sim: &Sim, h: &House) {
    let style = h.style as usize;
    if h.tier == 0 {
        let p = Plot::new(world, h.tile, 0.1);
        let floors = 4.0 + (style % 3) as f32;
        let top = p.hi + p.m(3.6 * floors);
        p.block(buf, top, CONCRETE[style % CONCRETE.len()], 0x7D7A74);
        p.windows(buf, p.hi, top, p.m(3.6), RIBBON);
        // Plant room on the roof.
        let i = p.m(2.0);
        buf.cuboid(
            p.x0 + i,
            p.z0 + i,
            p.x1 - i,
            p.z1 - i,
            top,
            top + p.m(2.0),
            0x9A968E,
            0x6E6B66,
        );
        return;
    }
    // Tower: narrower, taller the fuller it is, with a lighter frame.
    let p = Plot::new(world, h.tile, 0.16);
    let floors = 7.0 + (fullness(sim, h) * 3.0).round() + (style % 3) as f32;
    let top = p.hi + p.m(3.6 * floors);
    let glass = GLASS[style % GLASS.len()];
    p.block(buf, top, glass, 0x6E7680);
    p.windows(buf, p.hi, top, p.m(3.6), 0x9FB4C4);
    // A lobby plinth and a setback crown.
    let e = p.m(0.5);
    buf.cuboid(
        p.x0 - e,
        p.z0 - e,
        p.x1 + e,
        p.z1 + e,
        p.lo,
        p.hi + p.m(4.5),
        0xC8C2B6,
        0x9A958C,
    );
    let s = p.m(1.8);
    buf.cuboid(
        p.x0 + s,
        p.z0 + s,
        p.x1 - s,
        p.z1 - s,
        top,
        top + p.m(4.0),
        glass,
        0x59606A,
    );
}
