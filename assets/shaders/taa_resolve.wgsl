// Resolve temporal history from a new frame.
struct Params {
    settings: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> current: array<f32>;
@group(0) @binding(1) var<storage, read_write> history: array<f32>;
@group(0) @binding(2) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    if (index >= u32(u.settings.x)) { return; }
    let blended = history[index] * u.settings.y + current[index] * (1.0 - u.settings.y);
    if (u.settings.z > 0.5) {
        history[index] = clamp(blended, 0.0, 1.0);
    } else {
        history[index] = blended;
    }
}
