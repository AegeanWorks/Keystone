// Apply particle force fields in compute.
struct Field {
    center: vec4<f32>,
    params: vec4<f32>,
};
struct Params {
    count: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> fields: array<Field>;
@group(0) @binding(1) var<storage, read_write> particles: array<vec4<f32>>;
@group(0) @binding(2) var<uniform> params: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    if (index >= u32(params.count.y)) { return; }
    var particle = particles[index];
    var acceleration = vec3<f32>(0.0);
    for (var field = 0u; field < u32(params.count.x); field = field + 1u) {
        let entry = fields[field];
        let delta = entry.center.xyz - particle.xyz;
        let distance = length(delta);
        if (distance >= entry.params.x || distance < 1e-6) { continue; }
        let falloff = 1.0 - distance / entry.params.x;
        let direction = delta / distance;
        var force = direction;
        if (entry.params.z == 1.0) { force = -direction; }
        if (entry.params.z == 2.0) { force = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), direction)); }
        acceleration = acceleration + force * (entry.params.y * falloff);
    }
    particle = vec4<f32>(particle.xyz + acceleration * params.count.z, particle.w);
    particles[index] = particle;
}
