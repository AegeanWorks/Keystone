// Generate screen-space ambient occlusion from scene depth.
struct Params {
    viewport: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> depth: array<f32>;
@group(0) @binding(1) var<storage, read_write> occlusion: array<f32>;
@group(0) @binding(2) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    if (index >= width * height) { return; }
    let x = i32(index % width);
    let y = i32(index / width);
    let center = depth[index];
    let radius = u.params.x;
    let intensity = u.params.y;
    let bias = u.params.z;
    var total = 0.0;
    for (var step = 1; step <= 3; step = step + 1) {
        let sample_radius = radius * f32(step) / 3.0;
        for (var angle = 0; angle < 4; angle = angle + 1) {
            let radians = f32(angle) * 1.5707963;
            let dx = i32(round(cos(radians) * sample_radius));
            let dy = i32(round(sin(radians) * sample_radius));
            let nx = clamp(x + dx, 0, i32(width) - 1);
            let ny = clamp(y + dy, 0, i32(height) - 1);
            let delta = depth[u32(ny) * width + u32(nx)] - center;
            let contribution = clamp((delta - bias) / max(radius, 0.001), 0.0, 1.0);
            total = total + contribution / f32(step);
        }
    }
    occlusion[index] = clamp(total / 12.0 * intensity, 0.0, 1.0);
}
