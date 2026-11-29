// Generate analytic sky luminance from scattering settings.
struct Params {
    viewport: vec4<f32>,
    sky: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> luminance: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    if (index >= width * height) { return; }
    let y = f32(index / width);
    let elevation = y / f32(height) * 1.2 - 0.1;
    let alignment = abs(elevation - u.sky.z);
    let scatter = u.sky.x * exp(-u.sky.y * alignment);
    let disc = exp(-pow((u.sky.z - elevation) * 8.0, 2.0)) * 0.6;
    luminance[index] = clamp(scatter * 0.5 + disc, 0.0, 1.0);
}
