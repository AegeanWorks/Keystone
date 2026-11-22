struct Params { light_mvp: mat4x4<f32> };
@group(0) @binding(0) var<uniform> params: Params;

@vertex
fn vs_main(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return params.light_mvp * vec4<f32>(position, 1.0);
}
