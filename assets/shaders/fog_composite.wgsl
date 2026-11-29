// Composite the integrated fog field over a shaded background.
struct Params {
    viewport: vec4<f32>,
    ambient: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> integral: array<f32>;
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
    let coord = clamp(vec2<u32>(in.position.xy), vec2<u32>(0),
        vec2<u32>(u32(u.viewport.x) - 1u, u32(u.viewport.y) - 1u));
    let index = coord.y * u32(u.viewport.x) + coord.x;
    let density = integral[index];
    let base = vec3<f32>(0.08, 0.14, 0.22);
    return vec4<f32>(mix(base, u.ambient.rgb, density), 1.0);
}
