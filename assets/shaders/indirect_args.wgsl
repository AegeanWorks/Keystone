// Compact visible object indices into an indirect draw command on the GPU.
struct Params {
    count: u32,
    vertex_count: u32,
    padding: vec2<u32>,
};

@group(0) @binding(0) var<storage, read> visibility: array<u32>;
@group(0) @binding(1) var<storage, read_write> args: array<atomic<u32>>;
@group(0) @binding(2) var<storage, read_write> draw_list: array<u32>;
@group(0) @binding(3) var<uniform> params: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    if (index >= params.count) { return; }
    if (visibility[index] == 0u) { return; }
    let slot = atomicAdd(&args[1], 1u);
    draw_list[slot] = index;
}
