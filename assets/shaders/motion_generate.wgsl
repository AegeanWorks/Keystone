// Generate screen-space motion vectors in compute.
struct Params {
    viewport: vec4<f32>,
    camera: vec4<f32>,
    scale: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> vectors: array<vec2<f32>>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let count = u32(u.viewport.x * u.viewport.y);
    if (index >= count) { return; }
    let x = f32(index % u32(u.viewport.x));
    let y = f32(index / u32(u.viewport.x));
    let u_coord = x / u.viewport.x;
    let parallax = sin(u_coord * 6.2831853 + u.camera.z * 0.2) * u.scale.x;
    vectors[index] = vec2<f32>(u.camera.x * u.scale.y + parallax,
        u.camera.y * u.scale.y + parallax * 0.5);
}
