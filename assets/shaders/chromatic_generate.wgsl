// Generate per-texel chromatic channel offsets in compute.
struct Params {
    viewport: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> offsets: array<vec2<f32>>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    if (index >= width * height) { return; }
    let strength = u.params.x;
    var offset = vec2<f32>(strength, 0.0);
    if (u.params.y > 0.5) {
        offset = vec2<f32>(
            f32(index % width) / f32(width) - 0.5,
            f32(index / width) / f32(height) - 0.5) * strength;
    }
    offsets[index] = offset;
}
