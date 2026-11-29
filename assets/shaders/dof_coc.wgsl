// Compute circle-of-confusion from scene depth.
struct Params {
    viewport: vec4<f32>,
    focus: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> depth: array<f32>;
@group(0) @binding(1) var<storage, read_write> coc: array<f32>;
@group(0) @binding(2) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    if (index >= u32(u.viewport.x * u.viewport.y)) { return; }
    let distance = depth[index];
    let blur = u.focus.y * abs(distance - u.focus.x) / max(distance, 0.01) * u.focus.z;
    coc[index] = clamp(blur, 0.0, 1.0);
}
