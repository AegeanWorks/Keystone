// Apply chromatic channel offsets to a procedural source image.
struct Params {
    viewport: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> offsets: array<vec2<f32>>;
@group(0) @binding(1) var<uniform> u: Params;

fn source(point: vec2<f32>) -> f32 {
    return 0.5 + 0.4 * sin(point.x * 0.12) * cos(point.y * 0.09);
}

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
    let offset = offsets[index];
    let point = vec2<f32>(f32(coord.x), f32(coord.y));
    let red = source(point + offset);
    let green = source(point);
    let blue = source(point - offset);
    return vec4<f32>(clamp(vec3<f32>(red, green, blue), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
