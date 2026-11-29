// Blend SMAA edges over a procedural image.
struct Params {
    settings: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> edges: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

struct Fullscreen {
    @builtin(position) position: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Fullscreen {
    let corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var out: Fullscreen;
    out.position = vec4<f32>(corners[index], 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(in: Fullscreen) -> @location(0) vec4<f32> {
    let width = u32(u.settings.x);
    let height = u32(u.settings.y);
    let coord = clamp(vec2<u32>(in.position.xy), vec2<u32>(0),
        vec2<u32>(width - 1u, height - 1u));
    let edge = edges[coord.y * width + coord.x];
    let base = 0.5 + 0.4 * sin(f32(coord.x) * 0.3) * cos(f32(coord.y) * 0.25);
    let value = mix(base, 0.5, edge * 0.6);
    return vec4<f32>(vec3<f32>(value), 1.0);
}
