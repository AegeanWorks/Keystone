// Generate scene luminance for auto exposure in compute.
struct Params {
    viewport: vec4<f32>,
    exposure: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> luminance: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    if (index >= width * height) { return; }
    let x = f32(index % width);
    let y = f32(index / width);
    luminance[index] = 0.5 + 0.45 * sin(x * 0.11 + u.exposure.x) * cos(y * 0.09);
}
