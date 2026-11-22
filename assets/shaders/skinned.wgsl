// Linear-blend GPU skinning — WGSL mirror of src/skin.rs and src/gpu_skinning.rs.
struct Uniforms {
    mvp: mat4x4<f32>,
    model: mat4x4<f32>,
    base_color: vec4<f32>,
    light_dir: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> bones: array<mat4x4<f32>>;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
};

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) joints: vec4<u32>,
    @location(3) weights: vec4<f32>,
) -> Varyings {
    let total = max(weights.x + weights.y + weights.z + weights.w, 1e-6);
    let w = weights / total;
    var position_skinned = vec4<f32>(0.0);
    var normal_skinned = vec4<f32>(0.0);
    position_skinned = bones[joints.x] * vec4<f32>(position, 1.0) * w.x;
    position_skinned = position_skinned + bones[joints.y] * vec4<f32>(position, 1.0) * w.y;
    position_skinned = position_skinned + bones[joints.z] * vec4<f32>(position, 1.0) * w.z;
    position_skinned = position_skinned + bones[joints.w] * vec4<f32>(position, 1.0) * w.w;
    normal_skinned = bones[joints.x] * vec4<f32>(normal, 0.0) * w.x;
    normal_skinned = normal_skinned + bones[joints.y] * vec4<f32>(normal, 0.0) * w.y;
    normal_skinned = normal_skinned + bones[joints.z] * vec4<f32>(normal, 0.0) * w.z;
    normal_skinned = normal_skinned + bones[joints.w] * vec4<f32>(normal, 0.0) * w.w;
    position_skinned = bones[joints.x] * vec4<f32>(position, 1.0) * w.x;
    position_skinned = position_skinned + bones[joints.y] * vec4<f32>(position, 1.0) * w.y;
    position_skinned = position_skinned + bones[joints.z] * vec4<f32>(position, 1.0) * w.z;
    position_skinned = position_skinned + bones[joints.w] * vec4<f32>(position, 1.0) * w.w;
    normal_skinned = bones[joints.x] * vec4<f32>(normal, 0.0) * w.x;
    normal_skinned = normal_skinned + bones[joints.y] * vec4<f32>(normal, 0.0) * w.y;
    normal_skinned = normal_skinned + bones[joints.z] * vec4<f32>(normal, 0.0) * w.z;
    normal_skinned = normal_skinned + bones[joints.w] * vec4<f32>(normal, 0.0) * w.w;

    var out: Varyings;
    out.position = u.mvp * position_skinned;
    out.normal = normalize((u.model * vec4<f32>(normal_skinned.xyz, 0.0)).xyz);
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    let ndl = max(dot(normalize(in.normal), -normalize(u.light_dir.xyz)), 0.0);
    return vec4<f32>(u.base_color.rgb * (0.2 + 0.8 * ndl), 1.0);
}
