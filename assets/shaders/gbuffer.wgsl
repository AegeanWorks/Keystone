// G-buffer geometry pass: albedo and encoded world normal as two targets.
struct Uniforms {
    mvp: mat4x4<f32>,
    model: mat4x4<f32>,
    albedo: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> Varyings {
    var out: Varyings;
    out.position = u.mvp * vec4<f32>(position, 1.0);
    out.normal = normalize((u.model * vec4<f32>(normal, 0.0)).xyz);
    return out;
}

struct Targets {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
};

@fragment
fn fs_main(in: Varyings) -> Targets {
    var out: Targets;
    out.albedo = u.albedo;
    out.normal = vec4<f32>(normalize(in.normal) * 0.5 + vec3<f32>(0.5), 1.0);
    return out;
}
