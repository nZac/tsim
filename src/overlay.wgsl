// 2D overlay (menus, HUD): the CPU-drawn canvas shown as a fullscreen triangle.

@group(0) @binding(0) var overlay_tex: texture_2d<f32>;
@group(0) @binding(1) var overlay_samp: sampler;

struct OverlayOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_overlay(@builtin(vertex_index) i: u32) -> OverlayOut {
    // Covers the screen with one triangle: (-1,-1) (3,-1) (-1,3).
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: OverlayOut;
    out.clip = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2<f32>(p.x, 1.0 - p.y);
    return out;
}

@fragment
fn fs_overlay(in: OverlayOut) -> @location(0) vec4<f32> {
    return textureSample(overlay_tex, overlay_samp, in.uv);
}
