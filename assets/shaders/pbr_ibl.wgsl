// Cook-Torrance GGX PBR with captured reflection-probe IBL — WGSL mirror of src/pbr.rs.
struct Uniforms {
    mvp: mat4x4<f32>,
    model: mat4x4<f32>,
    base_metallic: vec4<f32>,
    emissive_roughness: vec4<f32>,
    camera_count: vec4<f32>,
    light_dir_intensity: vec4<f32>,
    light_color_shadow: vec4<f32>,
    ambient_tone: vec4<f32>,
    exposure: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var env_cube: texture_cube<f32>;
@group(0) @binding(2) var env_sampler: sampler;

const PI: f32 = 3.14159265359;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) normal: vec3<f32>,
};

fn distribution_ggx(n_dot_h: f32, roughness: f32) -> f32 {
    let alpha = roughness * roughness;
    let alpha_squared = alpha * alpha;
    let denominator = n_dot_h * n_dot_h * (alpha_squared - 1.0) + 1.0;
    if (abs(denominator) < 1e-12) { return 0.0; }
    return alpha_squared / (PI * denominator * denominator);
}

fn geometry_schlick(n_dot_v: f32, roughness: f32) -> f32 {
    let remapped = roughness + 1.0;
    let k = (remapped * remapped) / 8.0;
    let denominator = n_dot_v * (1.0 - k) + k;
    if (abs(denominator) < 1e-12) { return 0.0; }
    return n_dot_v / denominator;
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    let factor = pow(1.0 - clamp(cos_theta, 0.0, 1.0), 5.0);
    return f0 + (vec3<f32>(1.0) - f0) * factor;
}

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> Varyings {
    var out: Varyings;
    let world = u.model * vec4<f32>(position, 1.0);
    out.position = u.mvp * vec4<f32>(position, 1.0);
    out.world_position = world.xyz;
    out.normal = normalize((u.model * vec4<f32>(normal, 0.0)).xyz);
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let v = normalize(u.camera_count.xyz - in.world_position);
    let light_dir = normalize(u.light_dir_intensity.xyz);
    let light_color = u.light_color_shadow.xyz * u.light_dir_intensity.w;
    let visibility = u.light_color_shadow.w;
    let n_dot_l = dot(n, light_dir);
    let n_dot_v = dot(n, v);

    let base = u.base_metallic.rgb;
    let metallic = u.base_metallic.w;
    let roughness = u.emissive_roughness.w;
    let emissive = u.emissive_roughness.rgb;

    var linear = emissive;
    if (n_dot_l > 0.0 && n_dot_v > 0.0) {
        let h = normalize(v + light_dir);
        let n_dot_h = max(dot(n, h), 0.0);
        let v_dot_h = max(dot(v, h), 0.0);
        let f0 = mix(vec3<f32>(0.04), base, metallic);
        let fresnel = fresnel_schlick(v_dot_h, f0);
        let distribution = distribution_ggx(n_dot_h, roughness);
        let geometry = geometry_schlick(n_dot_v, roughness) * geometry_schlick(n_dot_l, roughness);
        let denominator = 4.0 * n_dot_v * n_dot_l;
        var specular = vec3<f32>(0.0);
        if (denominator > 1e-12) {
            specular = (fresnel * (distribution * geometry / denominator));
        }
        let diffuse = (vec3<f32>(1.0) - fresnel) * base * ((1.0 - metallic) / PI);
        linear = linear + (diffuse + specular) * light_color * (n_dot_l * visibility);
    }
    let f0_ibl = mix(vec3<f32>(0.04), base, metallic);
    let fresnel_ibl = fresnel_schlick(n_dot_v, f0_ibl);
    let reflection = reflect(-v, n);
    let specular_env = textureSampleLevel(env_cube, env_sampler, reflection, 0.0).rgb;
    let diffuse_env = textureSampleLevel(env_cube, env_sampler, n, 0.0).rgb;
    let intensity = u.exposure.y;
    linear = linear + diffuse_env * base * (1.0 - metallic) * intensity;
    linear = linear + specular_env * fresnel_ibl * (1.0 - roughness * 0.5) * intensity;
    linear = linear + u.ambient_tone.rgb;

    let tone_code = u.ambient_tone.w;
    let exposed = linear * u.exposure.x;
    var mapped = exposed;
    if (tone_code > 1.5) {
        mapped = (exposed * (2.51 * exposed + 0.03)) / (exposed * (2.43 * exposed + 0.59) + 0.14);
    } else if (tone_code > 0.5) {
        mapped = exposed / (vec3<f32>(1.0) + exposed);
    }
    return vec4<f32>(clamp(mapped, vec3<f32>(0.0), vec3<f32>(1.0)), u.exposure.w);
}