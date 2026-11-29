// Draw force-accelerated particles.
struct Params {
    viewport: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> particles: array<vec4<f32>>;
@group(0) @binding(1) var<uniform> u: Params;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> Varyings {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0));
    let particle = particles[instance];
    let point = particle.xy + corners[vertex % 6u] * 0.05;
    var out: Varyings;
    out.position = vec4<f32>(point, 0.0, 1.0);
    out.color = vec3<f32>(0.2 + particle.w * 0.2, 0.7, 0.3);
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
