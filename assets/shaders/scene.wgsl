struct Uniforms {
    mvp: mat4x4<f32>,
    light_mvp: mat4x4<f32>,
    model: mat4x4<f32>,
    color: vec4<f32>,
    light_dir: vec4<f32>,
    ambient: vec4<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) light_pos: vec4<f32>,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> Varyings {
    var out: Varyings;
    let world = uniforms.model * vec4<f32>(position, 1.0);
    out.position = uniforms.mvp * vec4<f32>(position, 1.0);
    out.normal = normalize((uniforms.model * vec4<f32>(normal, 0.0)).xyz);
    out.light_pos = uniforms.light_mvp * world;
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    let coords = in.light_pos.xyz / in.light_pos.w * 0.5 + 0.5;
    let uv = vec2<f32>(coords.x, coords.y);
    let occluded = textureSampleCompare(shadow_map, shadow_sampler, uv, coords.z - 0.003);
    let visibility = mix(1.0, occluded, uniforms.ambient.w);
    let ndl = max(dot(normalize(in.normal), -uniforms.light_dir.xyz), 0.0);
    let light = uniforms.ambient.r + uniforms.light_dir.w * ndl * visibility;
    return vec4<f32>(uniforms.color.rgb * light, 1.0);
}
