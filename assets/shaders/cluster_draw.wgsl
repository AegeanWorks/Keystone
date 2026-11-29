// Draw cluster tiles colored by their GPU-selected LOD.
struct Cluster {
    center: vec4<f32>,
    info: vec4<f32>,
};
struct Params {
    viewport: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> clusters: array<Cluster>;
@group(0) @binding(1) var<storage, read> levels: array<u32>;
@group(0) @binding(2) var<uniform> u: Params;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) shade: vec3<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> Varyings {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0));
    let cluster = clusters[instance];
    let level = levels[instance];
    let size = 0.08 * pow(2.0, f32(level));
    let point = cluster.center.xz + corners[vertex % 6u] * size;
    let ndc = point / u.viewport.xy * 2.0 - vec2<f32>(1.0);
    var out: Varyings;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.shade = vec3<f32>(0.2 + f32(level) * 0.2, 0.6 - f32(level) * 0.1, 0.3);
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    return vec4<f32>(in.shade, 1.0);
}
