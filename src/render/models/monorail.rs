//! Monorail: a concrete beam carried on pillars, one at every tile centre,
//! 6 m above the ground (`ELEV_M`), following the terrain at that clearance.
//! The beam is drawn along the same pieces as heavy track (`piece_spine`), so
//! trains, which run along those pieces, ride it. Trains and platforms read
//! `lift` to stand on top of it. Sizes are metres (`units::m`).

use super::MeshBuf;
use super::rail::{Spine, ground_box, left, link_spine, piece_spine};
use crate::render::units::m;
use crate::sim::Sim;
use crate::sim::grid::Tile;
use crate::sim::rail::{Dir8, TrackKind, loose_links, pieces};
use crate::world::{Scale, World};
use std::collections::BTreeMap;

const BEAM: u32 = 0xB9B5AB;
const PILLAR: u32 = 0x8C8981;
const CAP: u32 = 0x6F6C66;

/// Height of the beam's top above the ground, metres.
pub const ELEV_M: f32 = 6.0;
const BEAM_W_M: f32 = 1.6;
const BEAM_H_M: f32 = 0.9;
const PILLAR_M: f32 = 1.1;

/// How far above the ground a monorail's beam top is, in tiles.
pub fn lift(scale: Scale) -> f32 {
    m(scale, ELEV_M)
}

/// The lift of whatever stands on track at `t`: the beam height if it is
/// monorail, else 0.
pub fn lift_at(world: &World, sim: &Sim, t: Tile) -> f32 {
    match sim.rail.get(t).map(|k| k.kind) {
        Some(TrackKind::Monorail) => lift(world.scale()),
        _ => 0.0,
    }
}

/// The beam along a spine.
fn beam(buf: &mut MeshBuf, world: &World, scale: Scale, s: &Spine) {
    let hw = m(scale, BEAM_W_M) / 2.0;
    let top = lift(scale);
    let bottom = top - m(scale, BEAM_H_M);
    let off = |i: usize, o: f32| {
        let (p, l) = (s.points[i], left(s.tangents[i]));
        [p[0] + l[0] * o, p[1] + l[1] * o]
    };
    for i in 0..s.points.len() - 1 {
        let c = [off(i, -hw), off(i + 1, -hw), off(i + 1, hw), off(i, hw)];
        ground_box(buf, world, c, bottom, top, BEAM);
    }
}

/// One tile: its pillar and the beam pieces over it.
fn tile(buf: &mut MeshBuf, world: &World, scale: Scale, t: Tile, links: u8) {
    let c = [t.0 as f32 + 0.5, t.1 as f32 + 0.5];
    let (hp, top) = (m(scale, PILLAR_M) / 2.0, lift(scale) - m(scale, BEAM_H_M));
    let g = world.mesh_height(c[0], c[1]);
    let low = [(-hp, -hp), (hp, -hp), (hp, hp), (-hp, hp)]
        .iter()
        .map(|&(dx, dz)| world.mesh_height(c[0] + dx, c[1] + dz))
        .fold(g, f32::min);
    buf.cuboid(
        c[0] - hp,
        c[1] - hp,
        c[0] + hp,
        c[1] + hp,
        low - m(scale, 0.4),
        g + top,
        PILLAR,
        PILLAR,
    );
    // A cap where the pillar meets the beam.
    let cp = hp * 1.7;
    buf.cuboid(
        c[0] - cp,
        c[1] - cp,
        c[0] + cp,
        c[1] + cp,
        g + top - m(scale, 0.3),
        g + top,
        CAP,
        CAP,
    );
    for (a, b) in pieces(links) {
        beam(buf, world, scale, &piece_spine(t, a, b));
    }
    for d in loose_links(links) {
        beam(buf, world, scale, &link_spine(t, d, 0.0, 1.0));
    }
}

/// Layer: pillars and beams of every monorail tile.
pub fn build(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    for (t, k) in sim.rail.tiles().filter(|(_, k)| k.kind.elevated()) {
        tile(buf, world, world.scale(), t, k.links);
    }
}

/// The build preview for monorail along `path`.
pub fn ghost(world: &World, sim: &Sim, path: &[Tile]) -> MeshBuf {
    let mut links: BTreeMap<Tile, u8> = BTreeMap::new();
    for w in path.windows(2) {
        if let Some(d) = Dir8::between(w[0], w[1]) {
            *links.entry(w[0]).or_insert(sim.rail.links(w[0])) |= d.bit();
            *links.entry(w[1]).or_insert(sim.rail.links(w[1])) |= d.opposite().bit();
        }
    }
    let mut buf = MeshBuf::default();
    for (&t, &l) in &links {
        tile(&mut buf, world, world.scale(), t, l);
    }
    buf
}
