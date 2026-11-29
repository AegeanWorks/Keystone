// Cull shadow casters into per-light virtual atlas counts.
struct Light {
    center: vec4<f32>,
    params: vec4<f32>,
};
struct Caster {
    low: vec4<f32>,
    high: vec4<f32>,
};
struct Params {
    light_count: u32,
    caster_count: u32,
    padding: vec2<u32>,
};

@group(0) @binding(0) var<storage, read> lights: array<Light>;
@group(0) @binding(1) var<storage, read> casters: array<Caster>;
@group(0) @binding(2) var<storage, read_write> counts: array<atomic<u32>>;
@group(0) @binding(3) var<uniform> params: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    if (index >= params.light_count) { return; }
    let light = lights[index];
    for (var caster = 0u; caster < params.caster_count; caster = caster + 1u) {
        let box_center = (casters[caster].low.xyz + casters[caster].high.xyz) * 0.5;
        if (distance(box_center, light.center.xyz) <= light.params.x) {
            atomicAdd(&counts[index], 1u);
        }
    }
}
