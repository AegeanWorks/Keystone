// Generate a rotated light-cookie attenuation field in compute.
struct Params {
    viewport: vec4<f32>,
    cookie: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> attenuation: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    if (index >= width * height) { return; }
    let scale = u.cookie.x;
    let rotation = u.cookie.y;
    let u_coord = f32(index % width) / f32(width) - 0.5;
    let v_coord = f32(index / width) / f32(height) - 0.5;
    let rotated_x = u_coord * cos(rotation) - v_coord * sin(rotation);
    let rotated_y = u_coord * sin(rotation) + v_coord * cos(rotation);
    let radial = 1.0 - min(length(vec2<f32>(rotated_x, rotated_y)), 1.0);
    let pattern = 0.6 + 0.4 * cos(rotated_x * scale * 6.2831853)
        * cos(rotated_y * scale * 6.2831853);
    attenuation[index] = clamp(radial * pattern, 0.0, 1.0);
}
