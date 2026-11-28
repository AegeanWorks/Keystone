// Weighted-blended OIT accumulation: two MRT targets.
struct Uniforms {
    mvp: mat4x4<f32>,
    color: vec4<f32>,
    tuning: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct Varyings {
    @builtin(position) position: vec4<f32>,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>) -> Varyings {
    var out: Varyings;
    out.position = u.mvp * vec4<f32>(position, 1.0);
    return out;
}

struct Targets {
    @location(0) accum: vec4<f32>,
    @location(1) reveal: vec4<f32>,
};

@fragment
fn fs_main(in: Varyings) -> Targets {
    let alpha = clamp(u.color.a, 0.0, 1.0);
    let depth = clamp(in.position.z, 0.0, 1.0);
    let weight = clamp(alpha * u.tuning.x / (1e-4 + pow(depth, 4.0)),
                       u.tuning.y, 1.0);
    var out: Targets;
    out.accum = vec4<f32>(u.color.rgb * alpha * weight, alpha * weight);
    out.reveal = vec4<f32>(1.0 - alpha, 0.0, 0.0, 1.0);
    return out;
}
