// Visualize cloth strain as a heatmap.
struct Params {
    viewport: vec4<f32>,
    grid: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> strain: array<f32>;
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
    let cols = u32(u.grid.x);
    let rows = u32(u.grid.y);
    let coord = clamp(vec2<u32>(in.position.xy), vec2<u32>(0),
        vec2<u32>(width - 1u, height - 1u));
    let cx = clamp(u32(f32(coord.x) * f32(cols) / f32(width)), 0u, cols - 1u);
    let cy = clamp(u32(f32(coord.y) * f32(rows) / f32(height)), 0u, rows - 1u);
    let value = strain[cy * cols + cx];
    let cool = vec3<f32>(0.15, 0.45, 0.75);
    let hot = vec3<f32>(0.95, 0.55, 0.2);
    return vec4<f32>(mix(cool, hot, value), 1.0);
}
