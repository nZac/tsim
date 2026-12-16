//! Builds terrain and water geometry. The world is cut into square chunks so
//! each can be culled when off screen and rebuilt on its own later.

use crate::world::World;
use bytemuck::{Pod, Zeroable};

/// Tiles per chunk side. World sizes are multiples of this.
pub const CHUNK: u32 = 32;
/// Depth of the bottom of the world's side walls below the lowest terrain (0), in metres.
const BASE_DEPTH_M: f32 = 36.0;
/// Reach of the baked ambient occlusion's horizon test, in metres.
const AO_REACH_M: f32 = 36.0;
/// Size of the colour patches that vary the grass and shift the bands, in metres.
const PATCH_M: f32 = 132.0;

/// Height of the bottom of the world's side walls, in tiles.
pub fn base_y(world: &World) -> f32 {
    -world.scale().tiles(BASE_DEPTH_M)
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    /// Ambient occlusion: how much of the sky's ambient light reaches this
    /// point, 1 in the open, less in hollows and at the foot of walls.
    pub ao: f32,
}

pub struct ChunkMesh {
    /// The grid of corners, the skirts (see `lod_indices`), then any walls.
    pub vertices: Vec<Vertex>,
    /// The surface at full detail (`SURFACE_INDICES` of them), then any walls.
    pub indices: Vec<u32>,
    /// A flat grid at sea level (indexed by `grid_indices`), present only if some
    /// terrain here is underwater. Its vertices carry the water's depth there,
    /// in metres, in `color[0]` instead of a colour: the water shader colours
    /// it by depth.
    pub water: Option<Vec<Vertex>>,
    /// Bounding box, for culling.
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// A colour written as `0xRRGGBB` (sRGB, as in any colour picker), converted to
/// the linear RGB the shaders light with.
pub fn rgb(c: u32) -> [f32; 3] {
    [
        srgb_to_linear((c >> 16) as u8),
        srgb_to_linear((c >> 8) as u8),
        srgb_to_linear(c as u8),
    ]
}

/// The exact sRGB decoding curve. sRGB spends more of its 256 steps on dark
/// tones, as eyes do; light adds up linearly, so lighting needs it undone.
pub fn srgb_to_linear(byte: u8) -> f32 {
    let c = byte as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn chunks_per_side(world: &World) -> u32 {
    world.size / CHUNK
}

/// Piecewise-linear colour ramp; `stops` are `(position, 0xRRGGBB)` in ascending order.
fn gradient(stops: &[(f32, u32)], t: f32) -> [f32; 3] {
    let t = t.clamp(stops[0].0, stops[stops.len() - 1].0);
    for pair in stops.windows(2) {
        let ((t0, c0), (t1, c1)) = (pair[0], pair[1]);
        if t <= t1 {
            let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
            let (a, b) = (rgb(c0), rgb(c1));
            return [
                a[0] + (b[0] - a[0]) * f,
                a[1] + (b[1] - a[1]) * f,
                a[2] + (b[2] - a[2]) * f,
            ];
        }
    }
    rgb(stops[stops.len() - 1].1)
}

/// Appends a convex polygon (as a triangle fan) with one flat normal.
fn push_poly(vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, points: &[Vertex]) {
    let base = vertices.len() as u32;
    vertices.extend_from_slice(points);
    for i in 1..points.len() as u32 - 1 {
        indices.extend([base, base + i, base + i + 1]);
    }
}

/// Closes the sides of the world so it reads as a solid block: earth from the base up to
/// the terrain, and a column of water wherever the terrain at the edge is below sea level.
/// Only the chunks on the world's border call this, for the edges they touch.
fn add_walls(world: &World, cx: u32, cz: u32, vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>) {
    let n = chunks_per_side(world);
    let size = world.size as i64;
    let sea = world.sea_level;
    let base = base_y(world);
    // (outward normal, fixed coordinate, whether the edge runs along z, is this chunk on it)
    let edges = [
        ([-1.0, 0.0, 0.0], 0, true, cx == 0),
        ([1.0, 0.0, 0.0], size, true, cx == n - 1),
        ([0.0, 0.0, -1.0], 0, false, cz == 0),
        ([0.0, 0.0, 1.0], size, false, cz == n - 1),
    ];
    for (normal, fixed, along_z, on_edge) in edges {
        if !on_edge {
            continue;
        }
        let start = if along_z { cz } else { cx } as i64 * CHUNK as i64;
        let point = |i: i64| if along_z { (fixed, i) } else { (i, fixed) };
        let vertex = |(x, z): (f32, f32), y: f32, color: u32| Vertex {
            pos: [x, y, z],
            normal,
            color: rgb(color),
            ao: 1.0,
        };
        for i in start..start + CHUNK as i64 {
            let (a, b) = (point(i), point(i + 1));
            let (h0, h1) = (world.corner(a.0, a.1), world.corner(b.0, b.1));
            let (pa, pb) = ((a.0 as f32, a.1 as f32), (b.0 as f32, b.1 as f32));

            // Earth: darker toward the bottom.
            let (top, bottom) = (0x7A5634, 0x3F2B1A);
            push_poly(
                vertices,
                indices,
                &[
                    vertex(pa, base, bottom),
                    vertex(pa, h0, top),
                    vertex(pb, h1, top),
                    vertex(pb, base, bottom),
                ],
            );

            // Water: the part between the terrain line and sea level, cut where the
            // terrain crosses it so it never overlaps the earth wall.
            let (wet_top, wet_bottom) = (0x3A82C4, 0x2A6FB0);
            let crossing = || {
                let t = (sea - h0) / (h1 - h0);
                (pa.0 + (pb.0 - pa.0) * t, pa.1 + (pb.1 - pa.1) * t)
            };
            match (h0 < sea, h1 < sea) {
                (true, true) => push_poly(
                    vertices,
                    indices,
                    &[
                        vertex(pa, h0, wet_bottom),
                        vertex(pa, sea, wet_top),
                        vertex(pb, sea, wet_top),
                        vertex(pb, h1, wet_bottom),
                    ],
                ),
                (true, false) => push_poly(
                    vertices,
                    indices,
                    &[
                        vertex(pa, h0, wet_bottom),
                        vertex(pa, sea, wet_top),
                        vertex(crossing(), sea, wet_top),
                    ],
                ),
                (false, true) => push_poly(
                    vertices,
                    indices,
                    &[
                        vertex(crossing(), sea, wet_top),
                        vertex(pb, sea, wet_top),
                        vertex(pb, h1, wet_bottom),
                    ],
                ),
                (false, false) => {}
            }
        }
    }
}

/// Seeds for the colour noise, mixed into the world seed so they never
/// line up with the noise that shaped the terrain.
const PATCH_SEED: u64 = 0x7E44_A1C3_0000_0001;
const SPECKLE_SEED: u64 = 0x7E44_A1C3_0000_0002;

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The colour of the ground at corner `(x, z)`, height `h`, with surface normal `n`.
///
/// Height picks the band (sand, meadow, forest, rock, snow). Then, so it doesn't
/// read as stripes: broad noise patches shift the bands and tint the grass, steep
/// slopes turn to bare rock whatever their height, and a per-corner speckle
/// varies the brightness a little. All of it comes from the world seed, so a
/// world always looks the same.
fn terrain_color(world: &World, x: i64, z: i64, h: f32, n: [f32; 3]) -> [f32; 3] {
    let sea = world.sea_level;
    let speckle = crate::world::lattice(world.seed ^ SPECKLE_SEED, x as i32, z as i32);
    if h <= sea {
        // Seabed: sandy shallows fading to deep blue.
        let depth = (sea - h) / sea.max(f32::EPSILON);
        let c = gradient(&[(0.0, 0xB5AC84), (0.15, 0x7C9A8E), (1.0, 0x1F3D56)], depth);
        return lerp3(c, [0.0; 3], (speckle - 0.5) * 0.08);
    }
    let k = world.scale().metres_per_tile / PATCH_M;
    let patch = crate::world::value_noise(world.seed ^ PATCH_SEED, x as f32 * k, z as f32 * k);
    let rel = (h - sea) / (world.relief() - sea).max(f32::EPSILON);
    let mut c = gradient(
        &[
            (0.0, 0xD9C99A),  // sand
            (0.03, 0xD9C99A), // sand
            (0.06, 0x6C9A4A), // fresh meadow by the shore
            (0.30, 0x56893F), // meadow
            (0.50, 0x3E6E37), // forest
            (0.66, 0x75705F), // bare rock
            (0.86, 0x948E80), // high rock
        ],
        rel + (patch - 0.5) * 0.08,
    );
    // Meadow patches: some drier and yellower, some lusher.
    let grass = smoothstep(0.05, 0.08, rel) * (1.0 - smoothstep(0.5, 0.62, rel));
    c = lerp3(
        c,
        rgb(0x8A9150),
        grass * smoothstep(0.55, 0.85, patch) * 0.5,
    );
    c = lerp3(
        c,
        rgb(0x3F7A3A),
        grass * (1.0 - smoothstep(0.15, 0.45, patch)) * 0.5,
    );
    // Steep ground is bare: dirt on gentle cliffs, rock on sheer ones.
    let slope = 1.0 - n[1];
    let rock = lerp3(rgb(0x7A6A55), rgb(0x857F72), smoothstep(0.2, 0.45, slope));
    c = lerp3(c, rock, smoothstep(0.10, 0.30, slope));
    // Snow settles on the highest ground, but not on steep faces.
    let snow =
        smoothstep(0.88, 0.95, rel + (patch - 0.5) * 0.06) * (1.0 - smoothstep(0.15, 0.3, slope));
    c = lerp3(c, rgb(0xEEF1F4), snow);
    // Per-corner speckle: about 5% brighter or darker.
    let k = 0.95 + 0.1 * speckle;
    [c[0] * k, c[1] * k, c[2] * k]
}

/// How open the sky is above corner `(x, z)` at height `h`, 0..1.
///
/// A cheap horizon test: in each of 8 directions, find the steepest rise
/// within `AO_REACH_M` metres, sampled at three distances whatever the grid.
/// The sine of that angle is how much of that side's
/// sky the ground around it hides. Flat or convex ground scores 1; a valley
/// floor or the foot of a cliff scores less. Baked once per corner.
pub fn terrain_ao(world: &World, x: i64, z: i64, h: f32) -> f32 {
    // Three samples out to the reach, so a finer grid costs no more.
    let stride = (world.scale().tiles(AO_REACH_M) / 3.0).round().max(1.0) as i64;
    const DIRS: [(i64, i64); 8] = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    let n = world.size as i64;
    let mut hidden = 0.0;
    for (dx, dz) in DIRS {
        let step = ((dx * dx + dz * dz) as f32).sqrt();
        let mut steepest: f32 = 0.0;
        for r in (1..=3).map(|k| k * stride) {
            let (px, pz) = (x + dx * r, z + dz * r);
            if px < 0 || pz < 0 || px > n || pz > n {
                break;
            }
            steepest = steepest.max((world.corner(px, pz) - h) / (r as f32 * step));
        }
        hidden += steepest / (1.0 + steepest * steepest).sqrt();
    }
    (1.0 - 1.4 * hidden / DIRS.len() as f32).clamp(0.25, 1.0)
}

/// Surface normal at a corner from the neighbouring heights (central differences).
fn normal(world: &World, x: i64, z: i64) -> [f32; 3] {
    let dx = (world.corner(x + 1, z) - world.corner(x - 1, z))
        / ((x + 1).min(world.size as i64) - (x - 1).max(0)) as f32;
    let dz = (world.corner(x, z + 1) - world.corner(x, z - 1))
        / ((z + 1).min(world.size as i64) - (z - 1).max(0)) as f32;
    let l = (dx * dx + 1.0 + dz * dz).sqrt();
    [-dx / l, 1.0 / l, -dz / l]
}

/// Indices of a chunk's full-detail surface; walls follow them.
pub const SURFACE_INDICES: u32 = CHUNK * CHUNK * 6;

/// Strides of the levels of detail: level `k` draws every `LOD_STRIDES[k]`th
/// corner, so far-off chunks cost a quarter, a sixteenth... of their triangles.
pub const LOD_STRIDES: [u32; 4] = [1, 2, 4, 8];
/// Each step down in detail starts this many tiles further from the eye.
const LOD_STEP_TILES: f32 = 160.0;
/// Index of the first skirt vertex: skirts follow the grid of corners.
const SKIRT_BASE: u32 = (CHUNK + 1) * (CHUNK + 1);

/// The level of detail (index into `LOD_STRIDES`) for a chunk whose nearest
/// point is `distance` tiles from the eye.
pub fn lod_for(distance: f32) -> usize {
    let level = (distance / LOD_STEP_TILES).max(1.0).log2().floor() as usize;
    level.min(LOD_STRIDES.len() - 1)
}

/// Indices for a chunk's surface at a level of detail, as `(indices,
/// surface)`: the first `surface` indices are the grid of corners at the
/// level's stride (also used for water), the rest the skirts, walls hanging
/// from the chunk's edges that hide the cracks where neighbours of
/// different detail meet.
pub fn lod_indices(level: usize) -> (Vec<u32>, u32) {
    let s = LOD_STRIDES[level];
    let side = CHUNK + 1;
    let corner = |i: u32, j: u32| j * side + i;
    let mut indices = Vec::new();
    for j in (0..CHUNK).step_by(s as usize) {
        for i in (0..CHUNK).step_by(s as usize) {
            let (a, b, c, d) = (
                corner(i, j),
                corner(i + s, j),
                corner(i, j + s),
                corner(i + s, j + s),
            );
            indices.extend([a, c, b, b, c, d]);
        }
    }
    let surface = indices.len() as u32;
    // Skirt vertex `SKIRT_BASE + e * side + k` hangs below edge `e`'s `k`th corner.
    for e in 0..4u32 {
        for k in (0..CHUNK).step_by(s as usize) {
            let (top0, top1) = skirt_edge_corner(e, k, s);
            let (bot0, bot1) = (SKIRT_BASE + e * side + k, SKIRT_BASE + e * side + k + s);
            // Both windings, so the skirt shows from either side.
            indices.extend([top0, bot0, top1, top1, bot0, bot1]);
            indices.extend([top0, top1, bot0, top1, bot1, bot0]);
        }
    }
    (indices, surface)
}

/// The corners at positions `k` and `k + s` along chunk edge `e` (north,
/// south, west, east).
fn skirt_edge_corner(e: u32, k: u32, s: u32) -> (u32, u32) {
    let side = CHUNK + 1;
    let at = |k: u32| match e {
        0 => k,
        1 => CHUNK * side + k,
        2 => k * side,
        _ => k * side + CHUNK,
    };
    (at(k), at(k + s))
}

/// Triangles for a chunk's (CHUNK + 1)^2 grid of corners, row by row. Each
/// tile's two triangles share the diagonal from its (x+1, z) to its (x, z+1) corner.
pub fn grid_indices() -> Vec<u32> {
    let side = CHUNK + 1;
    let mut indices = Vec::with_capacity((CHUNK * CHUNK * 6) as usize);
    for j in 0..CHUNK {
        for i in 0..CHUNK {
            let a = j * side + i;
            let (b, c, d) = (a + 1, a + side, a + side + 1);
            indices.extend([a, c, b, b, c, d]);
        }
    }
    indices
}

/// Every chunk of the world, row by row (`cz * n + cx`), built on all cores:
/// a 2XL world on the 6 m grid has 4096 of them.
pub fn build_chunks(world: &World) -> Vec<ChunkMesh> {
    let n = chunks_per_side(world);
    let all: Vec<(u32, u32)> = (0..n)
        .flat_map(|cz| (0..n).map(move |cx| (cx, cz)))
        .collect();
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get());
    let per = all.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let parts: Vec<_> = all
            .chunks(per)
            .map(|part| {
                s.spawn(move || {
                    part.iter()
                        .map(|&(cx, cz)| build_chunk(world, cx, cz))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|p| p.join().expect("chunk builder panicked"))
            .collect()
    })
}

pub fn build_chunk(world: &World, cx: u32, cz: u32) -> ChunkMesh {
    let side = CHUNK + 1;
    let (x0, z0) = ((cx * CHUNK) as i64, (cz * CHUNK) as i64);

    let mut vertices = Vec::with_capacity((side * side) as usize);
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for j in 0..side as i64 {
        for i in 0..side as i64 {
            let (x, z) = (x0 + i, z0 + j);
            let h = world.corner(x, z);
            lo = lo.min(h);
            hi = hi.max(h);
            let n = normal(world, x, z);
            vertices.push(Vertex {
                pos: [x as f32, h, z as f32],
                normal: n,
                color: terrain_color(world, x, z, h, n),
                ao: terrain_ao(world, x, z, h),
            });
        }
    }

    // Skirts: a copy of each edge's corners, dropped below the chunk's lowest
    // point (see `lod_indices`), in the order `skirt_edge_corner` walks them.
    let skirt_y = lo - 1.0;
    for e in 0..4u32 {
        for k in 0..side {
            let (top, _) = skirt_edge_corner(e, k, 0);
            let v = vertices[top as usize];
            vertices.push(Vertex {
                pos: [v.pos[0], skirt_y, v.pos[2]],
                ..v
            });
        }
    }
    debug_assert_eq!(vertices.len() as u32, SKIRT_BASE + 4 * side);

    let mut indices = grid_indices();

    // Chunks on the world's border also get side walls (appended after the surface).
    let last = chunks_per_side(world) - 1;
    let on_border = cx == 0 || cz == 0 || cx == last || cz == last;
    if on_border {
        add_walls(world, cx, cz, &mut vertices, &mut indices);
    }

    let sea = world.sea_level;
    let water = (lo < sea).then(|| {
        let mut w = Vec::with_capacity((side * side) as usize);
        for j in 0..side as i64 {
            for i in 0..side as i64 {
                let (x, z) = (x0 + i, z0 + j);
                w.push(Vertex {
                    pos: [x as f32, sea, z as f32],
                    normal: [0.0, 1.0, 0.0],
                    color: [
                        world.scale().metres((sea - world.corner(x, z)).max(0.0)),
                        0.0,
                        0.0,
                    ],
                    ao: 1.0,
                });
            }
        }
        w
    });
    let top = if water.is_some() { hi.max(sea) } else { hi };

    ChunkMesh {
        vertices,
        indices,
        water,
        min: [
            x0 as f32,
            if on_border {
                base_y(world)
            } else {
                skirt_y.min(sea)
            },
            z0 as f32,
        ],
        max: [(x0 + CHUNK as i64) as f32, top, (z0 + CHUNK as i64) as f32],
    }
}

/// Geometry for the hovered tile: a faint fill and a thicker outline hugging the surface.
pub struct Highlight {
    /// The tile's four corners as `[a, b, c, d]` = (x,z), (x+1,z), (x,z+1), (x+1,z+1).
    pub fill: [Vertex; 4],
    /// Four ribbons (one per edge) of four vertices each.
    pub line: [Vertex; 16],
}

/// Builds the highlight for `tile`. Its lift and line width scale with the camera
/// `distance` so it stays visible, and about as thick on screen, at any zoom.
/// `width` scales the outline thickness (1.0 is the original).
pub fn build_highlight(world: &World, tile: (u32, u32), distance: f32, width: f32) -> Highlight {
    let lift = 0.004 * distance + 0.03;
    let half = 0.5 * (0.004 * distance + 0.03) * width;
    let at = |x: f32, z: f32, color: u32| Vertex {
        pos: [x, world.surface_at(x, z) + lift, z],
        normal: [0.0, 1.0, 0.0],
        color: rgb(color),
        ao: 1.0,
    };
    let (x, z) = (tile.0 as f32, tile.1 as f32);

    let fill = [
        at(x, z, 0xFFFFFF),
        at(x + 1.0, z, 0xFFFFFF),
        at(x, z + 1.0, 0xFFFFFF),
        at(x + 1.0, z + 1.0, 0xFFFFFF),
    ];

    // Walk the outline a -> b -> d -> c and give each edge a ribbon, extended by `half`
    // at both ends so the corners join.
    let ring = [(x, z), (x + 1.0, z), (x + 1.0, z + 1.0), (x, z + 1.0)];
    let mut line = [fill[0]; 16];
    for i in 0..4 {
        let (p0, p1) = (ring[i], ring[(i + 1) % 4]);
        let (ex, ez) = (p1.0 - p0.0, p1.1 - p0.1); // unit length, axis aligned
        let (nx, nz) = (-ez * half, ex * half);
        let (p0, p1) = (
            (p0.0 - ex * half, p0.1 - ez * half),
            (p1.0 + ex * half, p1.1 + ez * half),
        );
        let c = 0xFFE070;
        line[i * 4] = at(p0.0 - nx, p0.1 - nz, c);
        line[i * 4 + 1] = at(p0.0 + nx, p0.1 + nz, c);
        line[i * 4 + 2] = at(p1.0 - nx, p1.1 - nz, c);
        line[i * 4 + 3] = at(p1.0 + nx, p1.1 + nz, c);
    }
    Highlight { fill, line }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 128-tile world: 4x4 chunks, so some are interior and some on the border.
    fn world() -> World {
        World::generate_with_id(1, 11, 1, 1)
    }

    #[test]
    fn highlight_sits_just_above_the_surface_around_the_tile() {
        let w = world();
        let h = build_highlight(&w, (10, 20), 50.0, 1.0);
        for v in h.fill {
            assert!(
                v.pos[1] > w.surface_at(v.pos[0], v.pos[2]),
                "lifted above the ground"
            );
            assert!(
                v.pos[1] < w.surface_at(v.pos[0], v.pos[2]) + 1.0,
                "but not floating"
            );
        }
        assert_eq!((h.fill[0].pos[0], h.fill[0].pos[2]), (10.0, 20.0));
        assert_eq!((h.fill[3].pos[0], h.fill[3].pos[2]), (11.0, 21.0));
        // Every outline vertex stays within a short distance of the tile.
        assert!(
            h.line
                .iter()
                .all(|v| (9.5..11.5).contains(&v.pos[0]) && (19.5..21.5).contains(&v.pos[2]))
        );
    }

    #[test]
    fn zero_width_outline_is_degenerate() {
        let h = build_highlight(&world(), (10, 20), 50.0, 0.0);
        for edge in h.line.chunks(4) {
            // Both sides of the ribbon coincide, so it covers no pixels.
            assert_eq!(edge[0].pos, edge[1].pos);
            assert_eq!(edge[2].pos, edge[3].pos);
        }
    }

    #[test]
    fn srgb_decoding_keeps_the_ends_and_darkens_the_middle() {
        assert_eq!(srgb_to_linear(0), 0.0);
        assert!((srgb_to_linear(255) - 1.0).abs() < 1e-6);
        // Mid-grey on screen is only about a fifth of white's light.
        assert!((srgb_to_linear(128) - 0.2158).abs() < 1e-3);
        assert_eq!(rgb(0xFF8000), [1.0, srgb_to_linear(0x80), 0.0]);
    }

    #[test]
    fn terrain_colours_are_repeatable_and_in_range() {
        let (a, b) = (build_chunk(&world(), 0, 0), build_chunk(&world(), 0, 0));
        for (va, vb) in a.vertices.iter().zip(&b.vertices) {
            assert_eq!(va.color, vb.color);
            assert!(
                va.color.iter().all(|&c| (0.0..=1.0).contains(&c)),
                "{:?}",
                va.color
            );
        }
        // Not one flat colour: the noise varies it.
        assert!(a.vertices.iter().any(|v| v.color != a.vertices[0].color));
    }

    #[test]
    fn water_records_its_depth_and_is_shallow_at_the_shore() {
        let w = world();
        let n = chunks_per_side(&w);
        let mut shore = false;
        for (cx, cz) in (0..n).flat_map(|cx| (0..n).map(move |cz| (cx, cz))) {
            let Some(water) = build_chunk(&w, cx, cz).water else {
                continue;
            };
            for v in &water {
                assert_eq!(v.pos[1], w.sea_level);
                let ground = w.corner(v.pos[0] as i64, v.pos[2] as i64);
                let metres = w.scale().metres((w.sea_level - ground).max(0.0));
                assert_eq!(v.color[0], metres);
                shore |= v.color[0] > 0.0 && v.color[0] < 6.0;
            }
        }
        assert!(shore, "some water should be shallow");
    }

    #[test]
    fn ambient_occlusion_is_open_on_flat_ground_and_closes_in_hollows() {
        let flat = World::flat(1, 0, 0);
        assert_eq!(terrain_ao(&flat, 10, 10, flat.corner(10, 10)), 1.0);
        let w = world();
        let mut darker = false;
        for z in 0..=w.size as i64 {
            for x in 0..=w.size as i64 {
                let h = w.corner(x, z);
                let ao = terrain_ao(&w, x, z, h);
                assert!((0.25..=1.0).contains(&ao));
                // Sunk a tile into the ground, a corner sees less sky.
                assert!(terrain_ao(&w, x, z, h - 1.0) <= ao);
                darker |= ao < 0.9;
            }
        }
        assert!(darker, "a hilly world has some hollows");
    }

    #[test]
    fn every_level_of_detail_covers_the_chunk_and_hangs_skirts() {
        let w = world();
        let m = build_chunk(&w, 1, 1);
        for (level, &s) in LOD_STRIDES.iter().enumerate() {
            let (indices, surface) = lod_indices(level);
            assert_eq!(surface, SURFACE_INDICES / (s * s), "stride {s}");
            assert!(indices.iter().all(|&i| (i as usize) < m.vertices.len()));
            // Skirts reach from the edge down below every corner of the chunk.
            let skirt = &indices[surface as usize..];
            assert!(skirt.iter().any(|&i| i >= SKIRT_BASE));
            let low = m.vertices[..SKIRT_BASE as usize]
                .iter()
                .map(|v| v.pos[1])
                .fold(f32::INFINITY, f32::min);
            assert!(
                m.vertices[SKIRT_BASE as usize..]
                    .iter()
                    .all(|v| v.pos[1] < low)
            );
        }
        assert_eq!(lod_for(0.0), 0);
        assert_eq!(lod_for(400.0), 1);
        assert_eq!(lod_for(1e6), LOD_STRIDES.len() - 1);
    }

    #[test]
    fn chunk_is_well_formed() {
        let w = world();
        let m = build_chunk(&w, 1, 1); // interior: surface only
        let side = (CHUNK + 1) as usize;
        assert_eq!(
            m.vertices.len(),
            side * side + 4 * side,
            "corners and skirts"
        );
        assert_eq!(m.indices.len(), SURFACE_INDICES as usize);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        assert!(
            m.vertices
                .iter()
                .all(|v| v.pos[1] >= m.min[1] && v.pos[1] <= m.max[1])
        );
    }

    #[test]
    fn border_chunks_get_side_walls_down_to_the_base() {
        let w = world();
        let surface = (SKIRT_BASE + 4 * (CHUNK + 1)) as usize;
        let size = w.size as f32;
        let n = chunks_per_side(&w);
        for (cx, cz) in [(0, 0), (n - 1, 1), (1, n - 1), (n - 1, n - 1)] {
            let m = build_chunk(&w, cx, cz);
            assert!(m.vertices.len() > surface, "chunk ({cx},{cz}) has walls");
            assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
            // Wall vertices lie on the world's outer boundary and reach the base.
            let walls = &m.vertices[surface..];
            assert!(
                walls
                    .iter()
                    .all(|v| [0.0, size].contains(&v.pos[0]) || [0.0, size].contains(&v.pos[2]))
            );
            assert!(walls.iter().any(|v| v.pos[1] == base_y(&w)));
            assert!(m.min[1] <= base_y(&w), "bounding box includes the walls");
            assert!(
                m.vertices
                    .iter()
                    .all(|v| v.pos[1] >= m.min[1] && v.pos[1] <= m.max[1])
            );
        }
    }

    #[test]
    fn walls_stay_within_the_world_height_range() {
        let w = world();
        let n = chunks_per_side(&w);
        let surface = ((CHUNK + 1) * (CHUNK + 1)) as usize;
        for cz in 0..n {
            for cx in 0..n {
                let m = build_chunk(&w, cx, cz);
                for v in m.vertices.iter().skip(surface) {
                    assert!(v.pos[1] >= base_y(&w) && v.pos[1] <= w.relief().max(w.sea_level));
                }
            }
        }
    }

    #[test]
    fn water_walls_exist_exactly_where_the_edge_is_underwater() {
        let w = world();
        let n = chunks_per_side(&w);
        let surface = ((CHUNK + 1) * (CHUNK + 1)) as usize;
        let water_blue = rgb(0x3A82C4);
        let mut underwater_edge = false;
        let mut found = false;
        for cz in 0..n {
            let m = build_chunk(&w, 0, cz); // chunks along the x = 0 edge
            for z in 0..=CHUNK {
                underwater_edge |= w.corner(0, (cz * CHUNK + z) as i64) < w.sea_level;
            }
            // Only the x = 0 wall counts here, not the z walls of the corner chunks.
            found |= m.vertices[surface..]
                .iter()
                .any(|v| v.pos[0] == 0.0 && v.color == water_blue);
        }
        assert_eq!(found, underwater_edge);
    }

    #[test]
    fn chunk_seams_share_normals_and_heights() {
        let w = world();
        let left = build_chunk(&w, 0, 0);
        let right = build_chunk(&w, 1, 0);
        let side = (CHUNK + 1) as usize;
        for j in 0..side {
            let l = left.vertices[j * side + CHUNK as usize];
            let r = right.vertices[j * side];
            assert_eq!(l.pos, r.pos);
            assert_eq!(l.normal, r.normal);
        }
    }

    #[test]
    fn normals_are_unit_and_point_up() {
        let w = world();
        for v in build_chunk(&w, 1, 1).vertices {
            let n = v.normal;
            assert!((n[0] * n[0] + n[1] * n[1] + n[2] * n[2] - 1.0).abs() < 1e-4);
            assert!(n[1] > 0.0);
        }
    }

    #[test]
    fn water_appears_only_where_terrain_dips_below_sea() {
        let w = world();
        let n = chunks_per_side(&w);
        let mut wet = 0;
        for cz in 0..n {
            for cx in 0..n {
                let m = build_chunk(&w, cx, cz);
                // Only the surface vertices count; side walls always reach below sea level.
                let surface = ((CHUNK + 1) * (CHUNK + 1)) as usize;
                assert_eq!(
                    m.water.is_some(),
                    m.vertices[..surface].iter().any(|v| v.pos[1] < w.sea_level)
                );
                wet += m.water.is_some() as u32;
            }
        }
        assert!(wet > 0, "a 30% water world should have some wet chunks");
    }
}
