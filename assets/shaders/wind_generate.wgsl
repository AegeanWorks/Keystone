// Generate a deterministic wind vector field in compute.
struct Params {
    viewport: vec4<f32>,
    wind: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> vectors: array<vec2<f32>>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    if (index >= width * height) { return; }
    let time = u.wind.x;
    let strength = u.wind.y;
    let frequency = u.wind.z;
    let u_coord = f32(index % width) / f32(width) * frequency * 6.2831853;
    let v_coord = f32(index / width) / f32(height) * frequency * 6.2831853;
    vectors[index] = vec2<f32>(
        strength * (sin(u_coord + time) * 0.5 + cos(v_coord - time) * 0.3),
        strength * (cos(u_coord - time) * 0.4 + sin(v_coord + time) * 0.6));
}
