@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var points = array<vec2<f32>, 3>(
        vec2<f32>(-0.6, -0.6), vec2<f32>(0.6, -0.6), vec2<f32>(0.0, 0.6));
    return vec4<f32>(points[index], 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.35, 0.2, 1.0);
}
