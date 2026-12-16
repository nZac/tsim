// Scene shaders. Colours arrive as linear RGB and lighting is done in linear
// space; the render target is an sRGB view, so the GPU encodes the result.

struct Globals {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    // xyz: towards the sun; w: exposure.
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    sky_ambient: vec4<f32>,
    ground_ambient: vec4<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;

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

// Light reaching a surface with normal `n`: direct sun, plus "hemisphere"
// ambient that fades from the warm ground bounce (facing down) to the cool sky
// (facing up).
fn light(n: vec3<f32>) -> vec3<f32> {
    let sun = max(dot(n, globals.sun_dir.xyz), 0.0) * globals.sun_color.rgb;
    let ambient = mix(globals.ground_ambient.rgb, globals.sky_ambient.rgb, n.y * 0.5 + 0.5);
    return sun + ambient;
}

// ACES filmic curve (Narkowicz's fit): squeezes any brightness into 0..1 with a
// soft shoulder instead of clipping, and adds a little contrast.
fn tonemap(c: vec3<f32>) -> vec3<f32> {
    let x = c * globals.sun_dir.w;
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3(0.0), vec3(1.0));
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    return vec4<f32>(tonemap(in.color * light(n)), 1.0);
}

@fragment
fn fs_water(in: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 0.55);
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
    return vec4<f32>(tonemap(in.color * light(n) * 1.2), 0.55);
}
