// Deterministic analytic SSR ray results, one invocation per pixel.
struct Params {
    viewport: vec4<f32>,
    ssr: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> hits: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let count = u32(u.viewport.x * u.viewport.y);
    if (index >= count) { return; }
    let u_coord = f32(index % u32(u.viewport.x)) / u.viewport.x;
    let v_coord = f32(index / u32(u.viewport.x)) / u.viewport.y;
    let wave = 0.5 + 0.5 * sin(u_coord * 12.0 + v_coord * 8.0 + u.viewport.z * 0.5);
    let falloff = exp(-v_coord * 3.0);
    let keep = select(0.0, 1.0, wave <= u.ssr.y);
    hits[index] = max(u.viewport.w * falloff * wave * keep, 0.0);
}
