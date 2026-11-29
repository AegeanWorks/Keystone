// Analytic screen-space contact occlusion, one invocation per pixel.
struct Params {
    viewport: vec4<f32>,
    shadow: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> occlusion: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let count = u32(u.viewport.x * u.viewport.y);
    if (index >= count) { return; }
    let u_coord = f32(index % u32(u.viewport.x)) / u.viewport.x;
    let v_coord = f32(index / u32(u.viewport.x)) / u.viewport.y;
    let samples = u32(u.shadow.x);
    var total = 0.0;
    for (var sample = 0u; sample < samples; sample = sample + 1u) {
        let angle = f32(sample) * 2.399963 + u.viewport.z;
        let reach = u.shadow.y * (f32(sample) + 1.0) / f32(samples);
        let su = u_coord + cos(angle) * reach;
        let sv = v_coord + sin(angle) * reach;
        let occluder = max(0.5 + 0.5 * sin(su * 9.0) * cos(sv * 7.0), 0.0);
        total = total + occluder * (1.0 - f32(sample) / f32(samples));
    }
    let normalized = total / f32(samples);
    occlusion[index] = clamp(max(normalized - u.shadow.w, 0.0) * u.shadow.z, 0.0, 1.0);
}
