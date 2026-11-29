// Apply adapted exposure to the luminance field.
struct Params {
    viewport: vec4<f32>,
    exposure: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> luminance: array<f32>;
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
    let lum = luminance[coord.y * width + coord.x];
    let adapted = clamp(lum * exp2(-u.exposure.y), 0.0, 1.0);
    return vec4<f32>(vec3<f32>(adapted), 1.0);
}
