// Scene shaders. Colours arrive as linear RGB and lighting is done in linear
// space; the render target is an sRGB view, so the GPU encodes the result.

struct Globals {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    // The view's forward, right and up vectors: forward + right * x + up * y
    // points through the screen position (x, y) in -1..1.
    cam_forward: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    // xyz: towards the sun; w: exposure.
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    sky_ambient: vec4<f32>,
    ground_ambient: vec4<f32>,
    zenith: vec4<f32>,
    horizon: vec4<f32>,
    // x: fog start distance; y: 1 / fog range.
    fog: vec4<f32>,
    // World to shadow-map space.
    light_view_proj: mat4x4<f32>,
    // x: shadow strength 0..1; y: one shadow-map texel, in tiles.
    shadow: vec4<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;

// The shadow map: depth of the nearest surface as seen from the sun. Group 1,
// because the shadow pass itself (which writes the map) only uses group 0.
@group(1) @binding(0) var shadow_map: texture_depth_2d;
@group(1) @binding(1) var shadow_sampler: sampler_comparison;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) world: vec3<f32>,
};

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip = globals.view_proj * vec4<f32>(v.pos, 1.0);
    out.normal = v.normal;
    out.color = v.color;
    out.world = v.pos;
    return out;
}

// The shadow pass: just positions, seen from the sun. Depth is all it writes.
@vertex
fn vs_shadow(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
    return globals.light_view_proj * vec4<f32>(pos, 1.0);
}

// How much sunlight reaches `world` (1 = all, 0 = in full shadow).
//
// Look the point up in the shadow map: if something nearer the sun was
// recorded there, the point is in shadow. The point is first nudged out along
// its normal by a texel or so, otherwise a surface can shadow itself in
// stripes ("shadow acne"). Then 3x3 neighbouring lookups are averaged
// (percentage-closer filtering), each one already blending 2x2 texels in
// hardware, which softens the edges.
fn sun_visibility(world: vec3<f32>, n: vec3<f32>) -> f32 {
    if globals.shadow.x <= 0.0 {
        return 1.0;
    }
    let p = globals.light_view_proj * vec4<f32>(world + n * globals.shadow.y * 1.5, 1.0);
    let uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || p.z > 1.0 {
        return 1.0;
    }
    let texel = 1.0 / f32(textureDimensions(shadow_map).x);
    var lit = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let offset = vec2<f32>(f32(x), f32(y)) * texel;
            lit += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + offset, p.z);
        }
    }
    return mix(1.0, lit / 9.0, globals.shadow.x);
}

// Light reaching a surface with normal `n`: direct sun (times how much of it
// gets through, `sun_vis`), plus "hemisphere" ambient that fades from the warm
// ground bounce (facing down) to the cool sky (facing up). Shadows only take
// away the sun: shaded ground still gets the sky's light.
fn light(n: vec3<f32>, sun_vis: f32) -> vec3<f32> {
    let sun = max(dot(n, globals.sun_dir.xyz), 0.0) * sun_vis * globals.sun_color.rgb;
    let ambient = mix(globals.ground_ambient.rgb, globals.sky_ambient.rgb, n.y * 0.5 + 0.5);
    return sun + ambient;
}

// ACES filmic curve (Narkowicz's fit): squeezes any brightness into 0..1 with a
// soft shoulder instead of clipping, and adds a little contrast.
fn tonemap(c: vec3<f32>) -> vec3<f32> {
    let x = c * globals.sun_dir.w;
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3(0.0), vec3(1.0));
}

// The sky's colour looking along `dir` (a unit vector): haze at the horizon
// deepening to blue overhead, and a warm glow around the sun. Below the
// horizon it stays haze, so the fogged edge of the world blends into it.
fn sky(dir: vec3<f32>) -> vec3<f32> {
    let up = clamp(dir.y, 0.0, 1.0);
    var c = mix(globals.horizon.rgb, globals.zenith.rgb, pow(up, 0.6));
    let toward_sun = max(dot(dir, globals.sun_dir.xyz), 0.0);
    c += vec3<f32>(1.0, 0.85, 0.6) * (pow(toward_sun, 6.0) * 0.18 + pow(toward_sun, 200.0) * 0.6);
    return c;
}

// Distance fog: blends a finished (tone-mapped) colour into the sky behind it.
// Squared-exponential, so it stays clear up close and thickens smoothly.
fn fog_amount(world: vec3<f32>) -> f32 {
    let dist = distance(world, globals.camera_pos.xyz);
    let x = max(dist - globals.fog.x, 0.0) * globals.fog.y;
    return 1.0 - exp(-x * x);
}

fn fogged(c: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let dir = normalize(world - globals.camera_pos.xyz);
    return mix(c, sky(dir), fog_amount(world));
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let vis = sun_visibility(in.world, n);
    return vec4<f32>(fogged(tonemap(in.color * light(n, vis)), in.world), 1.0);
}

// Terrain: lit with the normal of the triangle itself rather than the smooth
// per-corner normal, so the ground shows its facets (the low-poly look).
// dpdx/dpdy give how the world position changes to the next pixel across and
// down; their cross product is perpendicular to the triangle. A little of the
// smooth normal stays in to soften it.
@fragment
fn fs_terrain(in: VertexOut) -> @location(0) vec4<f32> {
    let smooth_n = normalize(in.normal);
    var face = normalize(cross(dpdx(in.world), dpdy(in.world)));
    if dot(face, smooth_n) < 0.0 {
        face = -face;
    }
    let n = normalize(mix(face, smooth_n, 0.25));
    let vis = sun_visibility(in.world, face);
    return vec4<f32>(fogged(tonemap(in.color * light(n, vis)), in.world), 1.0);
}

@fragment
fn fs_water(in: VertexOut) -> @location(0) vec4<f32> {
    // Fogged water also turns opaque, so far-off seabed doesn't show through the haze.
    let f = fog_amount(in.world);
    return vec4<f32>(fogged(in.color, in.world), mix(0.55, 1.0, f));
}

// The sky: one triangle covering the screen, drawn first behind everything.
struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    var out: SkyOut;
    out.clip = vec4<f32>(p, 0.0, 1.0);
    out.ndc = p;
    return out;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let dir = normalize(globals.cam_forward.xyz + globals.cam_right.xyz * in.ndc.x + globals.cam_up.xyz * in.ndc.y);
    return vec4<f32>(sky(dir), 1.0);
}

// Hover highlight: a faint fill and a brighter outline.
@fragment
fn fs_fill(in: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 0.22);
}

@fragment
fn fs_line(in: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 0.95);
}

// Previews of what is about to be built: clearly see-through, a little brighter.
@fragment
fn fs_ghost(in: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    return vec4<f32>(fogged(tonemap(in.color * light(n, 1.0) * 1.2), in.world), 0.55);
}
