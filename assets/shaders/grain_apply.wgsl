// Apply deterministic grain to a procedural source image.
struct Params {
    viewport: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> noise: array<f32>;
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
    let index = coord.y * width + coord.x;
    let grain = (noise[index] - 0.5) * u.params.x;
    let base = 0.5 + 0.2 * sin(f32(coord.x) * 0.1) * cos(f32(coord.y) * 0.1);
    var color = vec3<f32>(base) + vec3<f32>(grain);
    if (u.params.y < 0.5) {
        let offset = grain * 0.5;
        color = vec3<f32>(base + grain, base - offset, base + offset);
    }
    return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
