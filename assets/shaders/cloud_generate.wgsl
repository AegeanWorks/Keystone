// Generate deterministic volumetric cloud density in compute.
struct Params {
    viewport: vec4<f32>,
    cloud: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> density: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    if (index >= width * height) { return; }
    let x = f32(index % width) / f32(width);
    let y = f32(index / width) / f32(height);
    let time = u.cloud.z;
    let raw = 0.5
        + 0.25 * sin(x * 3.0 + time) * cos(y * 2.0 - time)
        + 0.25 * sin(x * 7.0 - y * 5.0 + time * 0.5);
    density[index] = clamp((raw - (1.0 - u.cloud.x)) * u.cloud.y * 2.0, 0.0, 1.0);
}
