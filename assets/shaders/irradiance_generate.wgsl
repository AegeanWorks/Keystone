// Generate irradiance volume samples in compute.
struct Params {
    grid: vec4<f32>,
    volume: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> samples: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let cols = u32(u.grid.x);
    let rows = u32(u.grid.y);
    if (index >= cols * rows) { return; }
    let x = f32(index % cols) / f32(cols) * u.volume.x;
    let y = f32(index / cols) / f32(rows) * u.volume.x;
    let ambient = 0.5 + 0.25 * sin(x) + 0.25 * cos(y);
    samples[index] = clamp(ambient * u.volume.y, 0.0, 1.0);
}
