// Integrate analytic fog density along view rays, one invocation per pixel.
struct Params {
    viewport: vec4<f32>,
    fog: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> integral: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let count = u32(u.viewport.x * u.viewport.y);
    if (index >= count) { return; }
    let x = f32(index % u32(u.viewport.x));
    let y = f32(index / u32(u.viewport.x));
    let steps = u32(u.fog.z);
    let step_size = 1.0 / f32(steps);
    var accumulated = 0.0;
    for (var step = 0u; step < steps; step = step + 1u) {
        let depth = f32(step) * step_size;
        let wave = 0.5 + 0.5 * sin(x * 0.1 + u.viewport.z * 0.5 + depth * 2.0)
            * cos(y * 0.1 - u.viewport.z * 0.3);
        let local = u.viewport.w * wave * exp(-u.fog.y * depth);
        accumulated = accumulated + local * step_size;
    }
    integral[index] = clamp(accumulated, 0.0, 1.0);
}
