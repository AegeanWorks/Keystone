// Generate planar reflection UV offsets in compute.
struct Params {
    viewport: vec4<f32>,
    plane: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> offsets: array<vec2<f32>>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    if (index >= width * height) { return; }
    let x = f32(index % width) / f32(width);
    let y = f32(index / width) / f32(height);
    let distance = u.plane.x - y;
    let distortion = 1.0 + u.plane.y * 0.25 * sin(x * 12.5663706);
    offsets[index] = vec2<f32>(distance * 0.5 * distortion,
        distance * 0.25 * cos(y * 6.2831853));
}
