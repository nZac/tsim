//! Homes by tier: detached cottages with pitched roofs, two-storey brick
//! terraces that run on into their neighbours along the street, and
//! flat-roofed apartment blocks with bands of windows.

use super::MeshBuf;
use super::building::{self, Plot, faces_z, fullness, street_side};
use crate::sim::Sim;
use crate::sim::roads::Dir;
use crate::sim::towns::{House, Zone};
use crate::world::World;

/// Layer: every home.
pub fn build(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    building::each(world, sim, buf, Zone::Residential, house);
}

const WALLS: [u32; 6] = [0xE8DCC4, 0xD9C9A8, 0xCFD8DC, 0xF2E3C6, 0xC9B79C, 0xE6D0C0];
const ROOFS: [u32; 4] = [0x9C4A3A, 0x7A3B2E, 0x5D5F66, 0x8A6A4A];
const BRICKS: [u32; 4] = [0xA0533E, 0x8E4A3A, 0xB5684C, 0x9A6B52];
const BLOCK_WALLS: [u32; 3] = [0x9AA5B1, 0xB8BEC6, 0x8A9BAE];
const WINDOW: u32 = 0x3E4C5E;

/// A home, drawn by its tier.
pub fn house(buf: &mut MeshBuf, world: &World, sim: &Sim, h: &House) {
    match h.tier {
        0 => cottage(buf, world, h),
        1 => terrace(buf, world, sim, h),
        _ => apartments(buf, world, sim, h),
    }
}

/// A detached cottage: a box with a pitched roof in its garden.
fn cottage(buf: &mut MeshBuf, world: &World, h: &House) {
    let style = h.style as usize;
    // A share of the plot left as garden, so neighbours don't touch.
    let p = Plot::new(world, h.tile, 0.16 + (style % 3) as f32 * 0.04);
    let eaves = p.hi + p.m(3.2) + (style % 2) as f32 * p.m(0.7);
    let ridge = eaves + p.m(2.6);
    let wall = WALLS[style % WALLS.len()];
    p.block(buf, eaves, wall, wall);
    let roof = ROOFS[(style / 8) % ROOFS.len()];
    p.pitched_roof(buf, eaves, ridge, style & 0x40 == 0, roof, wall);
}

/// The plot of a building that fills its width along the street: `fwd` from
/// the front, `back` from the back, `side` at the ends.
pub fn street_plot(
    world: &World,
    sim: &Sim,
    h: &House,
    side: f32,
    fwd: f32,
    back: f32,
) -> (Plot, Dir) {
    let front = street_side(sim, h.tile);
    let i = match front {
        Dir::S => [side, back, side, fwd],
        Dir::N => [side, fwd, side, back],
        Dir::E => [back, side, fwd, side],
        Dir::W => [fwd, side, back, side],
    };
    (Plot::inset(world, h.tile, i), front)
}

/// A terrace: a two-storey brick row filling the plot's width along the
/// street, so neighbours join into a row, with chimneys and front doors.
fn terrace(buf: &mut MeshBuf, world: &World, sim: &Sim, h: &House) {
    let style = h.style as usize;
    let (p, front) = street_plot(world, sim, h, 0.0, 0.1, 0.3);
    let along_x = faces_z(front);
    let eaves = p.hi + p.m(5.8 + (style % 2) as f32 * 0.6);
    let ridge = eaves + p.m(2.4);
    let brick = BRICKS[style % BRICKS.len()];
    p.block(buf, eaves, brick, brick);
    p.pitched_roof(
        buf,
        eaves,
        ridge,
        along_x,
        ROOFS[2 + (style / 8) % 2],
        brick,
    );
    p.windows(buf, p.hi, eaves, p.m(2.9), WINDOW);
    // Front doors.
    p.panel(buf, front, p.hi, p.hi + p.m(2.1), p.m(2.0), 0x3B2A22);
    // Chimney stacks on the ridge at both ends.
    let c = p.m(0.5);
    let top = ridge + p.m(1.0);
    if along_x {
        let zm = (p.z0 + p.z1) / 2.0;
        for x in [p.x0 + c, p.x1 - 2.0 * c] {
            buf.cuboid(
                x,
                zm - c / 2.0,
                x + c,
                zm + c / 2.0,
                eaves,
                top,
                brick,
                0x5A3A30,
            );
        }
    } else {
        let xm = (p.x0 + p.x1) / 2.0;
        for z in [p.z0 + c, p.z1 - 2.0 * c] {
            buf.cuboid(
                xm - c / 2.0,
                z,
                xm + c / 2.0,
                z + c,
                eaves,
                top,
                brick,
                0x5A3A30,
            );
        }
    }
}

/// An apartment block: four to eight storeys with a flat roof, taller when full.
fn apartments(buf: &mut MeshBuf, world: &World, sim: &Sim, h: &House) {
    let style = h.style as usize;
    let p = Plot::new(world, h.tile, 0.1);
    let floors = 4.0 + (fullness(sim, h) * 3.0).round() + (style % 2) as f32;
    let top = p.hi + p.m(3.0 * floors + 0.6);
    p.block(buf, top, BLOCK_WALLS[style % BLOCK_WALLS.len()], 0x6B7280);
    p.windows(buf, p.hi, top, p.m(3.0), WINDOW);
    // A stair tower on the roof.
    let s = p.m(2.4);
    let (cx, cz) = ((p.x0 + p.x1) / 2.0, (p.z0 + p.z1) / 2.0);
    let (x0, z0, x1, z1) = (cx - s / 2.0, cz - s / 2.0, cx + s / 2.0, cz + s / 2.0);
    buf.cuboid(x0, z0, x1, z1, top, top + p.m(2.4), 0x8A939C, 0x5F666E);
}
