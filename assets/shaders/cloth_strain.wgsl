// Compute cloth edge strain from simulated node positions.
struct Params {
    grid: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> nodes: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> strain: array<f32>;
@group(0) @binding(2) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let cols = u32(u.grid.x);
    let rows = u32(u.grid.y);
    if (index >= cols * rows) { return; }
    let x = index % cols;
    let y = index / cols;
    let current = nodes[index].xyz;
    strain[index] = clamp(abs(current.z) * 1000.0, 0.0, 1.0);
}
