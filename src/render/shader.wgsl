struct Globals {
    view_proj: mat4x4<f32>,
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
};

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip = globals.view_proj * vec4<f32>(v.pos, 1.0);
    out.normal = v.normal;
    out.color = v.color;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let light = normalize(vec3<f32>(0.4, 0.8, 0.3));
    let diffuse = max(dot(normalize(in.normal), light), 0.0);
    return vec4<f32>(in.color * (0.45 + 0.55 * diffuse), 1.0);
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

// Previews of what is about to be built: clearly see-through.
@fragment
fn fs_ghost(in: VertexOut) -> @location(0) vec4<f32> {
    let light = normalize(vec3<f32>(0.4, 0.8, 0.3));
    let diffuse = max(dot(normalize(in.normal), light), 0.0);
    return vec4<f32>(in.color * (0.6 + 0.4 * diffuse), 0.55);
}
