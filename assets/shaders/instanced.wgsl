// Instanced draw: one cube mesh, one model matrix per instance.
struct Uniforms {
    view_projection: mat4x4<f32>,
    light_dir: vec4<f32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
};

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) col0: vec4<f32>,
    @location(4) col1: vec4<f32>,
    @location(5) col2: vec4<f32>,
    @location(6) col3: vec4<f32>,
) -> Varyings {
    let model = mat4x4<f32>(col0, col1, col2, col3);
    var out: Varyings;
    out.position = u.view_projection * model * vec4<f32>(position, 1.0);
    out.normal = normalize((model * vec4<f32>(normal, 0.0)).xyz);
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    let ndl = max(dot(normalize(in.normal), -normalize(u.light_dir.xyz)), 0.0);
    return vec4<f32>(u.color.rgb * (0.15 + 0.85 * ndl), 1.0);
}
