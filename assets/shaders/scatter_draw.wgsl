// Draw deterministic scatter points as instanced quads.
struct Params {
    viewport: vec4<f32>,
    world: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> points: array<vec2<f32>>;
@group(0) @binding(1) var<uniform> u: Params;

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
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0));
    let point = points[instance];
    let uv = point / u.world.xy;
    let center = uv * 2.0 - vec2<f32>(1.0);
    let offset = corners[vertex % 6u] * vec2<f32>(0.06, 0.09);
    var out: Varyings;
    out.position = vec4<f32>(center.x + offset.x, center.y - offset.y, 0.0, 1.0);
    out.shade = vec3<f32>(0.2, 0.55 + uv.y * 0.3, 0.25);
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    return vec4<f32>(in.shade, 1.0);
}
