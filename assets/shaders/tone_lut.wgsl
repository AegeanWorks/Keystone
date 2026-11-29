// Build a filmic tone-mapping LUT in compute.
struct Params {
    settings: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> lut: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let bins = u32(u.settings.x);
    if (index >= bins) { return; }
    let key = u.settings.y;
    let gamma = u.settings.z;
    let curve = u32(u.settings.w);
    let exposure = u.params.x;
    let hdr = f32(index) / f32(bins - 1u) * 4.0;
    let value = hdr * exposure * key;
    var mapped = 0.0;
    if (curve == 0u) {
        mapped = value / (1.0 + value);
    } else if (curve == 1u) {
        mapped = value * (2.51 * value + 0.03) / (value * (2.43 * value + 0.59) + 0.14);
    } else {
        mapped = value * (0.6 * value + 0.2) / (value * (0.9 * value + 0.3) + 0.15);
    }
    lut[index] = clamp(pow(max(mapped, 0.0), 1.0 / gamma), 0.0, 1.0);
}
