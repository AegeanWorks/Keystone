// Present a sky with volumetric cloud coverage.
struct Params {
    viewport: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> density: array<f32>;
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
    let coverage = density[coord.y * width + coord.x];
    let t = f32(coord.y) / max(f32(height) - 1.0, 1.0);
    let sky = mix(vec3<f32>(0.55, 0.72, 0.92), vec3<f32>(0.15, 0.32, 0.68), t);
    let cloud = vec3<f32>(0.92, 0.94, 0.97);
    return vec4<f32>(mix(sky, cloud, coverage), 1.0);
}
