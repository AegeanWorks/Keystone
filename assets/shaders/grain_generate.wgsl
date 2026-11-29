// Generate deterministic grain noise in compute.
struct Params {
    viewport: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> noise: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    if (index >= width * height) { return; }
    let seed = u32(u.params.z);
    var state = seed ^ (index * 747796405u + 2891336453u);
    state = state * 1664525u + 1013904223u;
    noise[index] = f32(state >> 8u) / 16777216.0;
}
