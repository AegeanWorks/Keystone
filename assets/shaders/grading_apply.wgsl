// Apply a grading LUT to a procedural HDR frame.
struct Params {
    settings: vec4<f32>,
    grade: vec4<f32>,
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
    let width = u32(u.settings.y);
    let height = u32(u.settings.z);
    let coord = clamp(vec2<u32>(in.position.xy), vec2<u32>(0),
        vec2<u32>(width - 1u, height - 1u));
    let base = vec3<f32>(
        0.5 + 0.4 * sin(f32(coord.x) * 0.08),
        0.5 + 0.4 * cos(f32(coord.y) * 0.09),
        0.5 + 0.4 * sin(f32(coord.x + coord.y) * 0.05));
    let bins = u32(u.settings.x);
    let ri = clamp(u32(base.x * f32(bins - 1u)), 0u, bins - 1u);
    let gi = clamp(u32(base.y * f32(bins - 1u)), 0u, bins - 1u);
    let bi = clamp(u32(base.z * f32(bins - 1u)), 0u, bins - 1u);
    let graded = vec3<f32>(lut[ri], lut[bins + gi], lut[2u * bins + bi]);
    let luminance = dot(graded, vec3<f32>(0.2126, 0.7152, 0.0722));
    return vec4<f32>(mix(vec3<f32>(luminance), graded, u.grade.w), 1.0);
}
