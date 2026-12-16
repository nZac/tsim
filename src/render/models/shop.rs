//! Shops by tier: a one-storey shop with a glass front and a striped awning,
//! and a three-storey high-street building with a shopfront below, offices
//! or flats above and a cornice.

use super::MeshBuf;
use super::building;
use super::house::street_plot;
use crate::sim::Sim;
use crate::sim::towns::{House, Zone};
use crate::world::World;

/// Layer: every shop.
pub fn build(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    building::each(world, sim, buf, Zone::Commercial, shop);
}

const WALLS: [u32; 5] = [0xE9E1D3, 0xD8C3A5, 0xC7D3D9, 0xEED9B6, 0xBFA58A];
const AWNINGS: [u32; 5] = [0xC2413A, 0x2F7D5B, 0x2F5D9E, 0xD9A521, 0x7A4E9C];
const GLASS: u32 = 0x5C7A8E;
const WINDOW: u32 = 0x3E4C5E;

/// A shop, drawn by its tier.
pub fn shop(buf: &mut MeshBuf, world: &World, sim: &Sim, h: &House) {
    let style = h.style as usize;
    let wall = WALLS[style % WALLS.len()];
    let awning = AWNINGS[(style / 5) % AWNINGS.len()];
    if h.tier == 0 {
        let (p, front) = street_plot(world, sim, h, 0.08, 0.08, 0.25);
        let top = p.hi + p.m(4.2);
        p.block(buf, top, wall, 0x8C8A86);
        p.panel(
            buf,
            front,
            p.hi + p.m(0.4),
            p.hi + p.m(2.8),
            p.m(0.8),
            GLASS,
        );
        p.awning(buf, front, p.hi + p.m(3.2), awning);
        // A sign board above the awning.
        p.panel(
            buf,
            front,
            p.hi + p.m(3.4),
            p.hi + p.m(4.0),
            p.m(1.0),
            awning,
        );
        return;
    }
    // High street: fills the width so neighbours make a continuous frontage.
    let (p, front) = street_plot(world, sim, h, 0.0, 0.04, 0.12);
    let floors = 3.0 + (style % 2) as f32;
    let top = p.hi + p.m(4.2 + 3.2 * (floors - 1.0));
    p.block(buf, top, wall, 0x77736C);
    p.windows(buf, p.hi + p.m(4.2), top, p.m(3.2), WINDOW);
    p.panel(
        buf,
        front,
        p.hi + p.m(0.4),
        p.hi + p.m(3.0),
        p.m(0.5),
        GLASS,
    );
    p.awning(buf, front, p.hi + p.m(3.4), awning);
    // A cornice: a slightly wider slab along the top.
    let e = p.m(0.25);
    buf.cuboid(
        p.x0 - e,
        p.z0 - e,
        p.x1 + e,
        p.z1 + e,
        top,
        top + p.m(0.6),
        0xD6D0C4,
        0xA39D92,
    );
}
