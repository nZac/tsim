//! Industry lots by tier: a workshop with a sawtooth roof and a roller door
//! on the street, and a works with a big shed, a brick chimney and a tank.

use super::MeshBuf;
use super::building::{self, Plot, faces_z, street_side};
use crate::render::mesh::rgb;
use crate::sim::Sim;
use crate::sim::towns::{House, Zone};
use crate::world::World;

/// Layer: every workshop and works.
pub fn build(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    building::each(world, sim, buf, Zone::Industrial, works);
}

const CLADDING: [u32; 3] = [0x9AA0A6, 0xA89F8C, 0x8F9C94];
const ROOF: u32 = 0x6B7178;
const BRICK: u32 = 0x8B4A3A;

/// A workshop or works, drawn by its tier.
pub fn works(buf: &mut MeshBuf, world: &World, sim: &Sim, h: &House) {
    let style = h.style as usize;
    let wall = CLADDING[style % CLADDING.len()];
    let front = street_side(sim, h.tile);
    let p = Plot::new(world, h.tile, if h.tier == 0 { 0.12 } else { 0.05 });
    let eaves = p.hi + p.m(if h.tier == 0 { 4.0 } else { 6.5 });
    p.block(buf, eaves, wall, ROOF);
    sawtooth(
        buf,
        &p,
        eaves,
        p.m(1.8),
        if h.tier == 0 { 3 } else { 4 },
        faces_z(front),
    );
    // A roller door on the street.
    p.panel(buf, front, p.hi, p.hi + p.m(3.4), p.m(2.5), 0x56595E);
    if h.tier == 0 {
        return;
    }
    // A brick chimney in one corner and a tank in another.
    let c = p.m(1.2);
    let top = eaves + p.m(12.0);
    buf.cuboid(
        p.x1 - 2.0 * c,
        p.z0 + c,
        p.x1 - c,
        p.z0 + 2.0 * c,
        eaves,
        top,
        BRICK,
        0x3A2A24,
    );
    let t = p.m(2.6);
    buf.cuboid(
        p.x0 + c,
        p.z1 - c - t,
        p.x0 + c + t,
        p.z1 - c,
        eaves,
        eaves + p.m(3.0),
        0xB7BCC2,
        0x8E949A,
    );
}

/// A sawtooth roof of `teeth` ridges across the plot, the steep (glazed)
/// faces all pointing the same way.
fn sawtooth(buf: &mut MeshBuf, p: &Plot, base: f32, rise: f32, teeth: u32, along_x: bool) {
    let (roof, glass) = (rgb(ROOF), rgb(0x7F96A8));
    for k in 0..teeth {
        let f0 = k as f32 / teeth as f32;
        let f1 = (k + 1) as f32 / teeth as f32;
        let top = base + rise;
        if along_x {
            let (z0, z1) = (p.z0 + (p.z1 - p.z0) * f0, p.z0 + (p.z1 - p.z0) * f1);
            // Sloping roof up from z0 to z1, glazed vertical face at z1.
            buf.quad(
                [
                    [p.x0, base, z0],
                    [p.x0, top, z1],
                    [p.x1, top, z1],
                    [p.x1, base, z0],
                ],
                roof,
            );
            buf.quad(
                [
                    [p.x0, base, z1],
                    [p.x1, base, z1],
                    [p.x1, top, z1],
                    [p.x0, top, z1],
                ],
                glass,
            );
        } else {
            let (x0, x1) = (p.x0 + (p.x1 - p.x0) * f0, p.x0 + (p.x1 - p.x0) * f1);
            buf.quad(
                [
                    [x0, base, p.z1],
                    [x1, top, p.z1],
                    [x1, top, p.z0],
                    [x0, base, p.z0],
                ],
                roof,
            );
            buf.quad(
                [
                    [x1, base, p.z1],
                    [x1, base, p.z0],
                    [x1, top, p.z0],
                    [x1, top, p.z1],
                ],
                glass,
            );
        }
    }
}
