// Build a three-channel color-grading LUT in compute.
struct Params {
    settings: vec4<f32>,
    grade: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> lut: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let bins = u32(u.settings.x);
    if (index >= bins * 3u) { return; }
    let channel = index / bins;
    let bin = index % bins;
    let x = f32(bin) / f32(bins - 1u);
    let channel_lift = u.grade.x * (1.0 - f32(channel) * 0.5);
    let value = max((x + channel_lift) * u.grade.z, 0.0);
    lut[index] = clamp(pow(value, 1.0 / u.grade.y), 0.0, 1.0);
}
