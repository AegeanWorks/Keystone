// Draw compute-integrated particles as camera-facing quads.
struct Particle {
    position: vec4<f32>,
    velocity: vec4<f32>,
    life: vec4<f32>,
};
struct RenderParams {
    viewport: vec4<f32>,
};

@group(0) @binding(0) var<storage, read> particles: array<Particle>;
@group(0) @binding(1) var<uniform> u: RenderParams;

struct Varyings {
    @builtin(position) position: vec4<f32>,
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
    let ndc = particle.position.xy + corners[vertex % 6u] * 0.05;
    var out: Varyings;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.55, 0.2, 1.0);
}
