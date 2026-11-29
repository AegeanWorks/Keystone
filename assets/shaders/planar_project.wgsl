// Project a planar reflection from shifted source coordinates.
struct Params {
    viewport: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> offsets: array<vec2<f32>>;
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
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    let coord = clamp(vec2<u32>(in.position.xy), vec2<u32>(0),
        vec2<u32>(width - 1u, height - 1u));
    let offset = offsets[coord.y * width + coord.x];
    let source = vec2<f32>(f32(coord.x), f32(coord.y))
        + vec2<f32>(offset.x * f32(width), offset.y * f32(height));
    let value = 0.5 + 0.4 * sin(source.x * 0.08) * cos(source.y * 0.09);
    return vec4<f32>(vec3<f32>(clamp(value, 0.0, 1.0)), 1.0);
}
