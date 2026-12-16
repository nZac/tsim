//! Geometry for what companies and towns build: roads (drawn as decals that hug
//! the terrain), and tile overlays for previews.

use crate::render::mesh::{Vertex, rgb};
use crate::sim::Sim;
use crate::sim::roads::{Dir, Tile};
use crate::world::World;

/// Indexed triangles.
#[derive(Default)]
pub struct MeshBuf {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshBuf {
    /// A convex polygon as a triangle fan.
    pub fn poly(&mut self, points: &[Vertex]) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(points);
        for i in 1..points.len() as u32 - 1 {
            self.indices.extend([base, base + i, base + i + 1]);
        }
    }

    /// A flat-shaded quad from four corners in order (counter-clockwise seen
    /// from the side it faces); the normal comes from the corners.
    pub fn quad(&mut self, p: [[f32; 3]; 4], color: [f32; 3]) {
        self.quad_ao(p, color, [1.0; 4]);
    }

    /// `quad` with an ambient-occlusion value per corner.
    pub fn quad_ao(&mut self, p: [[f32; 3]; 4], color: [f32; 3], ao: [f32; 4]) {
        let n = face_normal(p[0], p[1], p[2]);
        let v = |i: usize| Vertex {
            pos: p[i],
            normal: n,
            color,
            ao: ao[i],
        };
        self.poly(&[v(0), v(1), v(2), v(3)]);
    }

    /// A wall quad (corners: bottom, bottom, top, top) that darkens towards its
    /// foot, where the ground beside it hides half the sky. The darkening is a
    /// separate strip `FOOT` high, so a tall wall isn't dim all the way up.
    pub fn wall(&mut self, p: [[f32; 3]; 4], color: [f32; 3]) {
        const FOOT: f32 = 0.25;
        const FOOT_AO: f32 = 0.45;
        let height = p[3][1] - p[0][1];
        if height <= FOOT {
            self.quad_ao(p, color, [FOOT_AO, FOOT_AO, 1.0, 1.0]);
            return;
        }
        let t = FOOT / height;
        let up = |a: [f32; 3], b: [f32; 3]| {
            [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ]
        };
        let (m1, m2) = (up(p[1], p[2]), up(p[0], p[3]));
        self.quad_ao([p[0], p[1], m1, m2], color, [FOOT_AO, FOOT_AO, 1.0, 1.0]);
        self.quad([m2, m1, p[2], p[3]], color);
    }

    /// An axis-aligned box from `y0` up to `y1` over `[x0,x1] x [z0,z1]`, with a
    /// separate roof colour. No bottom face.
    #[allow(clippy::too_many_arguments)]
    pub fn cuboid(
        &mut self,
        x0: f32,
        z0: f32,
        x1: f32,
        z1: f32,
        y0: f32,
        y1: f32,
        wall: u32,
        roof: u32,
    ) {
        let (w, r) = (rgb(wall), rgb(roof));
        let dark = [w[0] * 0.82, w[1] * 0.82, w[2] * 0.82];
        self.quad([[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], r);
        self.wall([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], w);
        self.wall([[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], w);
        self.wall(
            [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
            dark,
        );
        self.wall(
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            dark,
        );
    }

    pub fn append_ref(&mut self, other: &MeshBuf) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }
}

fn face_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
    [n[0] / l, n[1] / l, n[2] / l]
}

/// Lays a rectangle `[x0,x1] x [z0,z1]` onto the terrain, `lift` above it, cut
/// into small cells so it follows the ground.
pub fn drape(buf: &mut MeshBuf, world: &World, r: [f32; 4], lift: f32, color: u32) {
    let [x0, z0, x1, z1] = r;
    let nx = ((x1 - x0) / 0.25).ceil().max(1.0) as usize;
    let nz = ((z1 - z0) / 0.25).ceil().max(1.0) as usize;
    let c = rgb(color);
    let at = |i: usize, j: usize| {
        let x = x0 + (x1 - x0) * i as f32 / nx as f32;
        let z = z0 + (z1 - z0) * j as f32 / nz as f32;
        [x, world.mesh_height(x, z) + lift, z]
    };
    for j in 0..nz {
        for i in 0..nx {
            buf.quad([at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)], c);
        }
    }
}

const ASPHALT: u32 = 0x4A4C52;
const KERB: u32 = 0xA7A69C;
const PAINT: u32 = 0xE9D46B;
/// Half widths of the pavement (kerb to kerb) and the asphalt.
const KERB_HALF: f32 = 0.36;
const ROAD_HALF: f32 = 0.29;

/// Rectangles (tile-relative, `[x0, z0, x1, z1]`) covering the middle of a tile
/// and the arms reaching out to each connected side, `half` wide either side of
/// the centre line.
fn road_rects(links: u8, half: f32) -> Vec<[f32; 4]> {
    let (a, b) = (0.5 - half, 0.5 + half);
    let mut out = vec![[a, a, b, b]];
    for d in Dir::ALL {
        if links & d.bit() != 0 {
            out.push(match d {
                Dir::N => [a, 0.0, b, a],
                Dir::S => [a, b, b, 1.0],
                Dir::W => [0.0, a, a, b],
                Dir::E => [b, a, 1.0, b],
            });
        }
    }
    out
}

/// One road tile: pavement, asphalt, and a dashed centre line on each arm.
pub fn road_tile(buf: &mut MeshBuf, world: &World, t: Tile, links: u8) {
    let (tx, tz) = (t.0 as f32, t.1 as f32);
    let offset = |r: [f32; 4]| [tx + r[0], tz + r[1], tx + r[2], tz + r[3]];
    for r in road_rects(links, KERB_HALF) {
        drape(buf, world, offset(r), 0.01, KERB);
    }
    for r in road_rects(links, ROAD_HALF) {
        drape(buf, world, offset(r), 0.02, ASPHALT);
    }
    let w = 0.025;
    for d in Dir::ALL {
        if links & d.bit() != 0 {
            let r = match d {
                Dir::N => [0.5 - w, 0.08, 0.5 + w, 0.36],
                Dir::S => [0.5 - w, 0.64, 0.5 + w, 0.92],
                Dir::W => [0.08, 0.5 - w, 0.36, 0.5 + w],
                Dir::E => [0.64, 0.5 - w, 0.92, 0.5 + w],
            };
            drape(buf, world, offset(r), 0.03, PAINT);
        }
    }
}

/// Everything drawn on the ground: every road tile, and stops' kerb markings.
pub fn build_decals(world: &World, sim: &Sim) -> MeshBuf {
    let mut buf = MeshBuf::default();
    for ind in &sim.industries {
        super::industry::yard(&mut buf, world, ind);
    }
    for (t, links, _) in sim.roads.tiles() {
        road_tile(&mut buf, world, t, links);
    }
    for st in &sim.stations {
        let (x, z) = (st.tile.0 as f32, st.tile.1 as f32);
        let color = sim.company(st.owner).color;
        // A painted bay along the kerb, on the side the shelter stands.
        let r = if along_z(sim.roads.links(st.tile)) {
            [
                x + 0.5 + ROAD_HALF - 0.1,
                z + 0.15,
                x + 0.5 + ROAD_HALF,
                z + 0.85,
            ]
        } else {
            [
                x + 0.15,
                z + 0.5 + ROAD_HALF - 0.1,
                x + 0.85,
                z + 0.5 + ROAD_HALF,
            ]
        };
        drape(&mut buf, world, r, 0.035, color);
    }
    buf
}

/// Whether a road tile runs north-south.
fn along_z(links: u8) -> bool {
    links & (Dir::N.bit() | Dir::S.bit()) != 0
}

/// A bus shelter beside the road with a sign in the owner's colour.
pub fn shelter(buf: &mut MeshBuf, world: &World, sim: &Sim, st: &crate::sim::stations::Station) {
    let (x, z) = (st.tile.0 as f32, st.tile.1 as f32);
    let color = sim.company(st.owner).color;
    let ns = along_z(sim.roads.links(st.tile));
    // Shelter footprint on the kerb (east side of a north-south road, south side
    // of an east-west one).
    let (x0, z0, x1, z1) = if ns {
        (x + 0.84, z + 0.25, x + 1.0, z + 0.75)
    } else {
        (x + 0.25, z + 0.84, x + 0.75, z + 1.0)
    };
    let g = world.mesh_height((x0 + x1) / 2.0, (z0 + z1) / 2.0);
    if st.kind == crate::sim::stations::StationKind::Truck {
        // A loading dock: a low concrete platform with crates in the owner's
        // colour, longer than a bus shelter.
        let (dx0, dz0, dx1, dz1) = if ns {
            (x + 0.82, z + 0.05, x + 1.0, z + 0.95)
        } else {
            (x + 0.05, z + 0.82, x + 0.95, z + 1.0)
        };
        buf.cuboid(dx0, dz0, dx1, dz1, g - 0.05, g + 0.1, 0x9A9A92, 0xB5B5AC);
        for k in 0..3 {
            let f = 0.15 + k as f32 * 0.3;
            let (cx, cz) = if ns {
                (x + 0.91, z + f + 0.1)
            } else {
                (x + f + 0.1, z + 0.91)
            };
            let top = g + 0.2 + (k % 2) as f32 * 0.08;
            buf.cuboid(
                cx - 0.06,
                cz - 0.06,
                cx + 0.06,
                cz + 0.06,
                g + 0.1,
                top,
                color,
                color,
            );
        }
        return;
    }
    buf.cuboid(x0, z0, x1, z1, g - 0.05, g + 0.3, 0xB8C4CC, color);
    // Sign: a post and a coloured plate.
    let (px, pz) = if ns {
        (x + 0.92, z + 0.18)
    } else {
        (x + 0.18, z + 0.92)
    };
    let pg = world.mesh_height(px, pz);
    buf.cuboid(
        px - 0.015,
        pz - 0.015,
        px + 0.015,
        pz + 0.015,
        pg - 0.05,
        pg + 0.5,
        0x444444,
        0x444444,
    );
    buf.cuboid(
        px - 0.08,
        pz - 0.08,
        px + 0.08,
        pz + 0.08,
        pg + 0.4,
        pg + 0.56,
        color,
        color,
    );
}

const WALLS: [u32; 6] = [0xE8DCC4, 0xD9C9A8, 0xCFD8DC, 0xF2E3C6, 0xC9B79C, 0xE6D0C0];
const ROOFS: [u32; 4] = [0x9C4A3A, 0x7A3B2E, 0x5D5F66, 0x8A6A4A];
const BLOCK_WALLS: [u32; 3] = [0x9AA5B1, 0xB8BEC6, 0x8A9BAE];

/// A house: a box with a pitched roof; busy central tiles get taller flat-roofed blocks.
pub fn house(buf: &mut MeshBuf, world: &World, h: &crate::sim::towns::House) {
    let (x, z) = (h.tile.0 as f32, h.tile.1 as f32);
    let c = world.tile_corners(h.tile.0, h.tile.1);
    let lo = c.iter().copied().fold(f32::INFINITY, f32::min) - 0.05;
    let hi = c.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let style = h.style as usize;
    let inset = 0.12 + (style % 3) as f32 * 0.04;
    let (x0, z0, x1, z1) = (x + inset, z + inset, x + 1.0 - inset, z + 1.0 - inset);
    let pop = h.population as f32;
    if pop >= 36.0 {
        let top = hi + 0.5 + pop / 40.0 * (0.8 + (style % 4) as f32 * 0.15);
        let wall = BLOCK_WALLS[style % BLOCK_WALLS.len()];
        buf.cuboid(x0, z0, x1, z1, lo, top, wall, 0x6B7280);
        // A band of windows on each floor-ish.
        let mut y = hi + 0.25;
        while y < top - 0.15 {
            let win = rgb(0x3E4C5E);
            let e = 0.005;
            buf.quad(
                [
                    [x0 + 0.05, y, z1 + e],
                    [x1 - 0.05, y, z1 + e],
                    [x1 - 0.05, y + 0.08, z1 + e],
                    [x0 + 0.05, y + 0.08, z1 + e],
                ],
                win,
            );
            buf.quad(
                [
                    [x1 - 0.05, y, z0 - e],
                    [x0 + 0.05, y, z0 - e],
                    [x0 + 0.05, y + 0.08, z0 - e],
                    [x1 - 0.05, y + 0.08, z0 - e],
                ],
                win,
            );
            buf.quad(
                [
                    [x1 + e, y, z1 - 0.05],
                    [x1 + e, y, z0 + 0.05],
                    [x1 + e, y + 0.08, z0 + 0.05],
                    [x1 + e, y + 0.08, z1 - 0.05],
                ],
                win,
            );
            buf.quad(
                [
                    [x0 - e, y, z0 + 0.05],
                    [x0 - e, y, z1 - 0.05],
                    [x0 - e, y + 0.08, z1 - 0.05],
                    [x0 - e, y + 0.08, z0 + 0.05],
                ],
                win,
            );
            y += 0.3;
        }
        return;
    }
    let eaves = hi + 0.28 + pop / 36.0 * 0.25 + (style % 2) as f32 * 0.06;
    let ridge = eaves + 0.22;
    let wall = WALLS[style % WALLS.len()];
    let roof = rgb(ROOFS[(style / 8) % ROOFS.len()]);
    buf.cuboid(x0, z0, x1, z1, lo, eaves, wall, wall);
    let o = 0.04; // overhang
    let w = rgb(wall);
    if style & 0x40 == 0 {
        // Ridge along x: slopes face north and south.
        let zm = (z0 + z1) / 2.0;
        buf.quad(
            [
                [x0 - o, eaves, z0 - o],
                [x0 - o, ridge, zm],
                [x1 + o, ridge, zm],
                [x1 + o, eaves, z0 - o],
            ],
            roof,
        );
        buf.quad(
            [
                [x1 + o, eaves, z1 + o],
                [x1 + o, ridge, zm],
                [x0 - o, ridge, zm],
                [x0 - o, eaves, z1 + o],
            ],
            roof,
        );
        buf.poly(&gable([x0, eaves, z0], [x0, eaves, z1], [x0, ridge, zm], w));
        buf.poly(&gable([x1, eaves, z1], [x1, eaves, z0], [x1, ridge, zm], w));
    } else {
        let xm = (x0 + x1) / 2.0;
        buf.quad(
            [
                [x0 - o, eaves, z1 + o],
                [xm, ridge, z1 + o],
                [xm, ridge, z0 - o],
                [x0 - o, eaves, z0 - o],
            ],
            roof,
        );
        buf.quad(
            [
                [x1 + o, eaves, z0 - o],
                [xm, ridge, z0 - o],
                [xm, ridge, z1 + o],
                [x1 + o, eaves, z1 + o],
            ],
            roof,
        );
        buf.poly(&gable([x1, eaves, z0], [x0, eaves, z0], [xm, ridge, z0], w));
        buf.poly(&gable([x0, eaves, z1], [x1, eaves, z1], [xm, ridge, z1], w));
    }
}

/// A triangular gable end.
fn gable(a: [f32; 3], b: [f32; 3], top: [f32; 3], color: [f32; 3]) -> [Vertex; 3] {
    let n = face_normal(a, b, top);
    [a, b, top].map(|pos| Vertex {
        pos,
        normal: n,
        color,
        ao: 1.0,
    })
}

/// Everything that stands up: buildings.
pub fn build_solids(world: &World, sim: &Sim) -> MeshBuf {
    let mut buf = MeshBuf::default();
    for h in &sim.houses {
        house(&mut buf, world, h);
    }
    for ind in &sim.industries {
        super::industry::buildings(&mut buf, world, ind);
    }
    for st in &sim.stations {
        shelter(&mut buf, world, sim, st);
    }
    buf
}

/// A box turned to `heading` (radians, atan2 of z and x) standing on `y0`.
#[allow(clippy::too_many_arguments)]
pub fn oriented_box(
    buf: &mut MeshBuf,
    c: [f32; 2],
    heading: f32,
    half_len: f32,
    half_w: f32,
    y0: f32,
    y1: f32,
    wall: u32,
    roof: u32,
) {
    let (s, k) = heading.sin_cos();
    let at = |l: f32, w: f32, y: f32| [c[0] + k * l - s * w, y, c[1] + s * l + k * w];
    let (hl, hw) = (half_len, half_w);
    let (w, r) = (rgb(wall), rgb(roof));
    let dark = [w[0] * 0.8, w[1] * 0.8, w[2] * 0.8];
    // Corners: front/back (l = +/-), right/left (w = +/-).
    let (fr0, fl0, br0, bl0) = (
        at(hl, hw, y0),
        at(hl, -hw, y0),
        at(-hl, hw, y0),
        at(-hl, -hw, y0),
    );
    let (fr1, fl1, br1, bl1) = (
        at(hl, hw, y1),
        at(hl, -hw, y1),
        at(-hl, hw, y1),
        at(-hl, -hw, y1),
    );
    buf.quad([bl1, br1, fr1, fl1], r);
    buf.quad([fl0, fr0, fr1, fl1], dark);
    buf.quad([br0, bl0, bl1, br1], dark);
    buf.quad([fr0, br0, br1, fr1], w);
    buf.quad([bl0, fl0, fl1, bl1], w);
}

/// A bus at `pos` facing `heading`, in its company's colour.
pub fn bus(
    buf: &mut MeshBuf,
    world: &World,
    pos: [f32; 2],
    heading: f32,
    color: u32,
    selected: bool,
) {
    let g = world.mesh_height(pos[0], pos[1]) + 0.03;
    let (hl, hw) = (0.3, 0.12);
    // The roof is the company colour, lightened, so buses read from above.
    let ch = |shift: u32| {
        let c = (color >> shift) & 0xFF;
        c + (255 - c) * 2 / 5
    };
    let roof = (ch(16) << 16) | (ch(8) << 8) | ch(0);
    oriented_box(buf, pos, heading, hl, hw, g + 0.03, g + 0.27, color, roof);
    // A band of windows, just proud of the body.
    oriented_box(
        buf,
        pos,
        heading,
        hl + 0.004,
        hw + 0.004,
        g + 0.16,
        g + 0.24,
        0x26303A,
        0xE6E6E6,
    );
    // Wheels: dark blocks at the corners.
    for l in [-0.19, 0.19] {
        oriented_box(
            buf,
            [pos[0] + heading.cos() * l, pos[1] + heading.sin() * l],
            heading,
            0.05,
            hw + 0.01,
            g,
            g + 0.07,
            0x1A1A1A,
            0x1A1A1A,
        );
    }
    if selected {
        oriented_box(
            buf,
            pos,
            heading,
            0.05,
            0.05,
            g + 0.4,
            g + 0.5,
            0xFFD24A,
            0xFFD24A,
        );
    }
}

/// A truck at `pos` facing `heading`: a cab in its company's colour and an
/// open box showing its load.
#[allow(clippy::too_many_arguments)]
pub fn truck(
    buf: &mut MeshBuf,
    world: &World,
    pos: [f32; 2],
    heading: f32,
    color: u32,
    load: u32,
    full: f32,
    selected: bool,
) {
    let g = world.mesh_height(pos[0], pos[1]) + 0.03;
    let (c, s) = (heading.cos(), heading.sin());
    let at = |l: f32| [pos[0] + c * l, pos[1] + s * l];
    let hw = 0.12;
    // Cab at the front, windscreen, then the bed.
    oriented_box(
        buf,
        at(0.2),
        heading,
        0.08,
        hw,
        g + 0.03,
        g + 0.25,
        color,
        color,
    );
    oriented_box(
        buf,
        at(0.24),
        heading,
        0.045,
        hw + 0.004,
        g + 0.15,
        g + 0.23,
        0x26303A,
        0x26303A,
    );
    oriented_box(
        buf,
        at(-0.08),
        heading,
        0.2,
        hw,
        g + 0.03,
        g + 0.12,
        0x4A4A4A,
        0x5A5A5A,
    );
    if full > 0.0 {
        let top = g + 0.12 + 0.13 * full.min(1.0);
        oriented_box(
            buf,
            at(-0.08),
            heading,
            0.18,
            hw - 0.02,
            g + 0.12,
            top,
            load,
            load,
        );
    }
    for l in [-0.2, 0.18] {
        oriented_box(
            buf,
            at(l),
            heading,
            0.05,
            hw + 0.01,
            g,
            g + 0.07,
            0x1A1A1A,
            0x1A1A1A,
        );
    }
    if selected {
        oriented_box(
            buf,
            pos,
            heading,
            0.05,
            0.05,
            g + 0.4,
            g + 0.5,
            0xFFD24A,
            0xFFD24A,
        );
    }
}

/// Translucent tile overlays (previews): each tile filled with its colour.
pub fn build_overlay(world: &World, tiles: &[(Tile, u32)]) -> MeshBuf {
    let mut buf = MeshBuf::default();
    for &((x, z), color) in tiles {
        let (x, z) = (x as f32, z as f32);
        drape(
            &mut buf,
            world,
            [x + 0.04, z + 0.04, x + 0.96, z + 0.96],
            0.05,
            color,
        );
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::roads::l_path;

    #[test]
    fn roads_hug_the_terrain_and_cover_their_arms() {
        let w = World::generate_with_id(1, 7, 0, 0);
        let mut sim = Sim::new(&w, 0);
        let path = l_path((10, 10), (14, 12));
        sim.apply(&w, 0, &Command::BuildRoad { path }).unwrap();
        let m = build_decals(&w, &sim);
        assert!(!m.vertices.is_empty());
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        for v in &m.vertices {
            let ground = w.mesh_height(v.pos[0], v.pos[2]);
            assert!(v.pos[1] > ground && v.pos[1] < ground + 0.1);
            assert!(v.normal[1] > 0.0, "faces up");
        }
        // The straight tile (11,10) reaches both its west and east edges.
        let on = |x: f32, z: f32| {
            m.vertices
                .iter()
                .any(|v| (v.pos[0] - x).abs() < 1e-4 && (v.pos[2] - z).abs() < 0.3)
        };
        assert!(on(11.0, 10.5) && on(12.0, 10.5));
    }

    #[test]
    fn cuboid_faces_point_outwards() {
        let mut b = MeshBuf::default();
        b.cuboid(0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0xFFFFFF, 0xFF0000);
        let centre = [0.5, 0.5, 0.5];
        for q in b.vertices.chunks(4) {
            let mid = [
                (q[0].pos[0] + q[2].pos[0]) / 2.0 - centre[0],
                (q[0].pos[1] + q[2].pos[1]) / 2.0 - centre[1],
                (q[0].pos[2] + q[2].pos[2]) / 2.0 - centre[2],
            ];
            let n = q[0].normal;
            assert!(mid[0] * n[0] + mid[1] * n[1] + mid[2] * n[2] > 0.0);
        }
    }
}
