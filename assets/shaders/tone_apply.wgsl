// Apply a tone-mapping LUT to a procedural HDR image.
struct Params {
    settings: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> lut: array<f32>;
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
    let width = u32(u.params.y);
    let height = u32(u.params.z);
    let coord = clamp(vec2<u32>(in.position.xy), vec2<u32>(0),
        vec2<u32>(width - 1u, height - 1u));
    let hdr = 0.5 + 1.5 * abs(sin(f32(coord.x) * 0.07) * cos(f32(coord.y) * 0.05));
    let bins = u32(u.settings.x);
    let index = clamp(u32(hdr / 4.0 * f32(bins - 1u)), 0u, bins - 1u);
    let mapped = lut[index];
    return vec4<f32>(mapped * vec3<f32>(1.0, 0.92, 0.82), 1.0);
}
