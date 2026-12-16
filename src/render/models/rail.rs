//! Rail track: a ballast bed (a decal), sleepers and two rails (solid), all
//! following the terrain. Each piece is a curve from one link's port (the
//! middle of a side, or a corner for diagonals) through the tile's centre to
//! the other's, so pieces meet their neighbours' smoothly. Track is a real
//! object, so its sizes are metres (`units::m`).

use super::MeshBuf;
use crate::render::mesh::rgb;
use crate::render::units::m;
use crate::sim::Sim;
use crate::sim::grid::Tile;
use crate::sim::rail::{Dir8, loose_links, pieces};
use crate::world::{Scale, World};
use std::collections::BTreeMap;

const SHOULDER: u32 = 0x6F6A61;
const BALLAST: u32 = 0x8E887E;
const SLEEPER: u32 = 0x4E3B2C;
const RAIL: u32 = 0xC9CDD4;
const BUFFER: u32 = 0xC23B2A;

/// Sizes in metres. Rails and sleepers are a little oversize so they read
/// from the usual camera distance.
const GAUGE_M: f32 = 1.435;
const RAIL_W_M: f32 = 0.3;
const RAIL_H_M: f32 = 0.25;
const SLEEPER_LEN_M: f32 = 2.8;
const SLEEPER_W_M: f32 = 0.4;
const SLEEPER_H_M: f32 = 0.18;
const SLEEPER_EVERY_M: f32 = 1.2;
const BALLAST_HALF_M: f32 = 1.8;
const SHOULDER_HALF_M: f32 = 2.4;

/// Decal lifts above the ground, in tiles (like roads'). Crossings sit on top
/// of the road's asphalt and paint.
const SHOULDER_LIFT: f32 = 0.012;
const BALLAST_LIFT: f32 = 0.018;
const CROSSING_LIFT: f32 = 0.035;

/// A sampled centre line: points and unit tangents, in tiles.
pub struct Spine {
    pub points: Vec<[f32; 2]>,
    pub tangents: Vec<[f32; 2]>,
}

/// Where a link leaves its tile, relative to the centre.
pub(super) fn port(d: Dir8) -> [f32; 2] {
    let (dx, dz) = d.offset();
    [dx as f32 * 0.5, dz as f32 * 0.5]
}

pub(super) fn norm(v: [f32; 2]) -> [f32; 2] {
    let l = (v[0] * v[0] + v[1] * v[1]).sqrt().max(1e-6);
    [v[0] / l, v[1] / l]
}

/// The centre line of a piece from link `a` to link `b` on tile `t`: a
/// quadratic curve from one port to the other with the centre as its control
/// point (a straight line for straight pieces).
pub fn piece_spine(t: Tile, a: Dir8, b: Dir8) -> Spine {
    let c = [t.0 as f32 + 0.5, t.1 as f32 + 0.5];
    let (pa, pb) = (port(a), port(b));
    let p0 = [c[0] + pa[0], c[1] + pa[1]];
    let p2 = [c[0] + pb[0], c[1] + pb[1]];
    let n = 12;
    let mut s = Spine {
        points: Vec::with_capacity(n + 1),
        tangents: Vec::with_capacity(n + 1),
    };
    for i in 0..=n {
        let u = i as f32 / n as f32;
        let (w0, w1, w2) = ((1.0 - u) * (1.0 - u), 2.0 * (1.0 - u) * u, u * u);
        s.points.push([
            w0 * p0[0] + w1 * c[0] + w2 * p2[0],
            w0 * p0[1] + w1 * c[1] + w2 * p2[1],
        ]);
        // d/du: 2(1-u)(c - p0) + 2u(p2 - c)
        s.tangents.push(norm([
            (1.0 - u) * (c[0] - p0[0]) + u * (p2[0] - c[0]),
            (1.0 - u) * (c[1] - p0[1]) + u * (p2[1] - c[1]),
        ]));
    }
    s
}

/// A straight centre line along link `d` of tile `t`, from `from` to `to`
/// (fractions of the way from the centre to the port).
pub(super) fn link_spine(t: Tile, d: Dir8, from: f32, to: f32) -> Spine {
    let c = [t.0 as f32 + 0.5, t.1 as f32 + 0.5];
    let p = port(d);
    let n = 6;
    Spine {
        points: (0..=n)
            .map(|i| {
                let u = from + (to - from) * i as f32 / n as f32;
                [c[0] + p[0] * u, c[1] + p[1] * u]
            })
            .collect(),
        tangents: vec![norm([p[0] * (to - from), p[1] * (to - from)]); n + 1],
    }
}

/// Left of a tangent, in the ground plane.
pub(super) fn left(t: [f32; 2]) -> [f32; 2] {
    [t[1], -t[0]]
}

fn ground(world: &World, p: [f32; 2], lift: f32) -> [f32; 3] {
    [p[0], world.mesh_height(p[0], p[1]) + lift, p[1]]
}

/// A flat strip `half` either side of the spine, on the ground.
pub(super) fn ribbon(
    buf: &mut MeshBuf,
    world: &World,
    s: &Spine,
    half: f32,
    lift: f32,
    color: u32,
) {
    let c = rgb(color);
    let side = |i: usize, k: f32| {
        let (p, l) = (s.points[i], left(s.tangents[i]));
        ground(
            world,
            [p[0] + l[0] * half * k, p[1] + l[1] * half * k],
            lift,
        )
    };
    for i in 0..s.points.len() - 1 {
        buf.quad(
            [
                side(i, 1.0),
                side(i, -1.0),
                side(i + 1, -1.0),
                side(i + 1, 1.0),
            ],
            c,
        );
    }
}

/// A box over four ground points (counter-clockwise seen from above), from
/// `y0` to `y1` above the ground at each corner: a top and four sides.
pub(super) fn ground_box(
    buf: &mut MeshBuf,
    world: &World,
    c: [[f32; 2]; 4],
    y0: f32,
    y1: f32,
    color: u32,
) {
    let col = rgb(color);
    let side = [col[0] * 0.8, col[1] * 0.8, col[2] * 0.8];
    let lo: Vec<_> = c.iter().map(|&p| ground(world, p, y0)).collect();
    let hi: Vec<_> = c.iter().map(|&p| ground(world, p, y1)).collect();
    buf.quad([hi[0], hi[1], hi[2], hi[3]], col);
    for i in 0..4 {
        let j = (i + 1) % 4;
        buf.quad([lo[i], lo[j], hi[j], hi[i]], side);
    }
}

/// The four corners of a rectangle centred on `p`, `along` long in direction
/// `t` and `across` wide, counter-clockwise seen from above (y up, so with
/// x east and z south that is clockwise on a map).
pub(super) fn rect(p: [f32; 2], t: [f32; 2], along: f32, across: f32) -> [[f32; 2]; 4] {
    let l = left(t);
    let (a, w) = (along / 2.0, across / 2.0);
    let at = |i: f32, j: f32| {
        [
            p[0] + t[0] * a * i + l[0] * w * j,
            p[1] + t[1] * a * i + l[1] * w * j,
        ]
    };
    [at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)]
}

/// Sleepers every `SLEEPER_EVERY_M` along the spine and two rails on top.
pub(super) fn sleepers_and_rails(
    buf: &mut MeshBuf,
    world: &World,
    scale: Scale,
    s: &Spine,
    base: f32,
    sleepers: bool,
) {
    let sleeper_top = base + m(scale, SLEEPER_H_M);
    if sleepers {
        let every = m(scale, SLEEPER_EVERY_M);
        let mut next = every / 2.0;
        let mut run = 0.0;
        for i in 0..s.points.len() - 1 {
            let (a, b) = (s.points[i], s.points[i + 1]);
            let seg = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            while next <= run + seg {
                let u = (next - run) / seg;
                let p = [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
                let c = rect(
                    p,
                    s.tangents[i],
                    m(scale, SLEEPER_W_M),
                    m(scale, SLEEPER_LEN_M),
                );
                ground_box(buf, world, c, base, sleeper_top, SLEEPER);
                next += every;
            }
            run += seg;
        }
    }
    let rail_top = if sleepers { sleeper_top } else { base } + m(scale, RAIL_H_M);
    let rail_base = if sleepers { sleeper_top } else { base };
    let (g, w) = (m(scale, GAUGE_M) / 2.0, m(scale, RAIL_W_M) / 2.0);
    for k in [-1.0, 1.0] {
        let off = |i: usize, d: f32| {
            let (p, l) = (s.points[i], left(s.tangents[i]));
            let o = k * g + d;
            [p[0] + l[0] * o, p[1] + l[1] * o]
        };
        for i in 0..s.points.len() - 1 {
            let c = [off(i, -w), off(i + 1, -w), off(i + 1, w), off(i, w)];
            ground_box(buf, world, c, rail_base, rail_top, RAIL);
        }
    }
}

/// One tile's track. `bed` draws the ballast (decal pass), otherwise the
/// sleepers, rails and buffer stops (solid pass). On a road (a level
/// crossing, always one straight piece) only the rails cross the roadway.
fn tile(
    buf: &mut MeshBuf,
    world: &World,
    scale: Scale,
    t: Tile,
    links: u8,
    on_road: bool,
    bed: bool,
) {
    let mut track: Vec<Spine> = Vec::new();
    let mut roadway: Vec<Spine> = Vec::new();
    let loose: Vec<Dir8> = loose_links(links).collect();
    for (a, b) in pieces(links) {
        if on_road {
            // The roadway is the middle KERB of the tile; outside it, track.
            const KERB: f32 = 0.36 / 0.5;
            track.push(link_spine(t, a, 1.0, KERB));
            roadway.push(link_spine(t, a, KERB, 0.0));
            roadway.push(link_spine(t, b, 0.0, KERB));
            track.push(link_spine(t, b, KERB, 1.0));
        } else {
            track.push(piece_spine(t, a, b));
        }
    }
    track.extend(loose.iter().map(|&d| link_spine(t, d, 0.0, 1.0)));
    for s in &track {
        if bed {
            ribbon(
                buf,
                world,
                s,
                m(scale, SHOULDER_HALF_M),
                SHOULDER_LIFT,
                SHOULDER,
            );
            ribbon(
                buf,
                world,
                s,
                m(scale, BALLAST_HALF_M),
                BALLAST_LIFT,
                BALLAST,
            );
        } else {
            sleepers_and_rails(buf, world, scale, s, BALLAST_LIFT, true);
        }
    }
    if bed {
        return;
    }
    for s in &roadway {
        sleepers_and_rails(buf, world, scale, s, CROSSING_LIFT, false);
    }
    // A buffer stop where track ends at the centre.
    let c = [t.0 as f32 + 0.5, t.1 as f32 + 0.5];
    for d in loose {
        let r = rect(c, norm(port(d)), m(scale, 0.8), m(scale, GAUGE_M + 1.0));
        ground_box(
            buf,
            world,
            r,
            BALLAST_LIFT,
            BALLAST_LIFT + m(scale, 1.2),
            BUFFER,
        );
    }
}

fn all_tiles(world: &World, sim: &Sim, buf: &mut MeshBuf, bed: bool) {
    for (t, k) in sim.rail.tiles().filter(|(_, k)| !k.kind.elevated()) {
        if k.kind == crate::sim::rail::TrackKind::Tram {
            super::tram::tile(buf, world, world.scale(), t, k.links, bed);
            continue;
        }
        tile(buf, world, world.scale(), t, k.links, sim.roads.has(t), bed);
    }
}

/// Layer: the ballast bed under every track tile.
pub fn beds(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    all_tiles(world, sim, buf, true);
}

/// Layer: sleepers, rails and buffer stops.
pub fn build(world: &World, sim: &Sim, buf: &mut MeshBuf) {
    all_tiles(world, sim, buf, false);
}

/// The build preview for track along `path`: each tile with the links it
/// would have once built, drawn whole.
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
        let road = sim.roads.has(t);
        tile(&mut buf, world, world.scale(), t, l, road, true);
        tile(&mut buf, world, world.scale(), t, l, road, false);
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::rail::TrackKind;

    #[test]
    fn track_hugs_the_terrain_and_meets_at_the_ports() {
        let w = World::generate_with_id(1, 42, 1, 1);
        let mut sim = Sim::new(&w, 0);
        // Any buildable gentle curve on this hilly world.
        let path = (2..w.size - 4)
            .flat_map(|z| (2..w.size - 4).map(move |x| (x, z)))
            .map(|(x, z)| vec![(x, z), (x + 1, z), (x + 2, z + 1), (x + 3, z + 1)])
            .find(|p| {
                let cmd = Command::BuildTrack {
                    path: p.clone(),
                    kind: TrackKind::Heavy,
                };
                sim.quote(&w, 0, &cmd).is_ok() && w.tile_slope(p[1].0, p[1].1) > 0.2
            })
            .expect("a curve on a slope");
        let cmd = Command::BuildTrack {
            path,
            kind: TrackKind::Heavy,
        };
        sim.apply(&w, 0, &cmd).unwrap();
        for f in [beds, build] {
            let mut m = MeshBuf::default();
            f(&w, &sim, &mut m);
            assert!(!m.vertices.is_empty());
            assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
            for v in &m.vertices {
                let g = w.mesh_height(v.pos[0], v.pos[2]);
                // Within 2.4 m of the ground at any grid.
                assert!(
                    v.pos[1] > g - 1e-3 && v.pos[1] < g + w.scale().tiles(2.4),
                    "{:?} vs {g}",
                    v.pos
                );
            }
        }
        // Spines of neighbouring pieces meet at the shared port, in line.
        let a = piece_spine((5, 5), Dir8::W, Dir8::NE);
        let b = piece_spine((6, 4), Dir8::SW, Dir8::E);
        let (ea, sb) = (*a.points.last().unwrap(), b.points[0]);
        assert!((ea[0] - sb[0]).abs() < 1e-5 && (ea[1] - sb[1]).abs() < 1e-5);
        assert_eq!((ea[0], ea[1]), (6.0, 5.0), "the shared corner");
        let (ta, tb) = (*a.tangents.last().unwrap(), b.tangents[0]);
        assert!((ta[0] - tb[0]).abs() < 1e-4 && (ta[1] - tb[1]).abs() < 1e-4);
    }

    #[test]
    fn the_ghost_shows_the_planned_links() {
        let w = World::flat(1, 1, 0);
        let sim = Sim::new(&w, 0);
        assert!(ghost(&w, &sim, &[(3, 3)]).vertices.is_empty());
        let g = ghost(&w, &sim, &[(3, 3), (4, 3), (5, 4)]);
        assert!(!g.vertices.is_empty());
    }
}
