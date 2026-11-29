// Fixed-step GPU particle integration over storage-buffer particle slots.
struct Particle {
    position: vec4<f32>,
    velocity: vec4<f32>,
    life: vec4<f32>,
};
struct Params {
    dt: f32,
    tick: u32,
    capacity: u32,
    emitter_count: u32,
};

@group(0) @binding(0) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(1) var<uniform> params: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    if (index >= params.capacity) { return; }
    var particle = particles[index];
    if (particle.life.z < 0.5) { return; }
    particle.velocity.y = particle.velocity.y - 9.81 * params.dt;
    particle.position = particle.position + particle.velocity * params.dt;
    particle.life.x = particle.life.x + params.dt;
    if (particle.life.x >= particle.life.y) { particle.life.z = 0.0; }
    particles[index] = particle;
}
