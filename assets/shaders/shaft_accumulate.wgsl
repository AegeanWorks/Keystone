// Accumulate screen-space light shafts in compute.
struct Params {
    viewport: vec4<f32>,
    shaft: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> shafts: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

fn occlusion(u: f32, v: f32) -> f32 {
    return 0.5 + 0.5 * sin(u * 9.0) * cos(v * 7.0);
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    if (index >= width * height) { return; }
    let x = f32(index % width) / f32(width);
    let y = f32(index / width) / f32(height);
    let dx = (u.shaft.z - x) / 8.0;
    let dy = (u.shaft.w - y) / 8.0;
    var total = 0.0;
    var weight = 1.0;
    for (var step = 0; step < 8; step = step + 1) {
        let sx = clamp(x + dx * f32(step), 0.0, 1.0);
        let sy = clamp(y + dy * f32(step), 0.0, 1.0);
        total = total + occlusion(sx, sy) * weight;
        weight = weight * u.shaft.y;
    }
    shafts[index] = clamp(total / 8.0 * u.shaft.x, 0.0, 1.0);
}
