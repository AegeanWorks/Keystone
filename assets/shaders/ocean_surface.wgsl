// Ocean PBR shading from an inverse-FFT height field.
struct Params {
    viewport: vec4<f32>,
    light: vec4<f32>,
};
@group(0) @binding(0) var height_texture: texture_2d<f32>;
@group(0) @binding(1) var height_sampler: sampler;
@group(0) @binding(2) var<uniform> u: Params;

struct Fullscreen {
    @builtin(position) position: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Fullscreen {
    let corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var out: Fullscreen;
    out.position = vec4<f32>(corners[index], 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(in: Fullscreen) -> @location(0) vec4<f32> {
    let uv = in.position.xy / u.viewport.xy;
    let dimensions = vec2<i32>(textureDimensions(height_texture));
    let base = clamp(vec2<i32>(uv * vec2<f32>(dimensions)), vec2<i32>(0), dimensions - vec2<i32>(1));
    let right_coord = clamp(base + vec2<i32>(1, 0), vec2<i32>(0), dimensions - vec2<i32>(1));
    let up_coord = clamp(base + vec2<i32>(0, 1), vec2<i32>(0), dimensions - vec2<i32>(1));
    let center = textureLoad(height_texture, base, 0).r;
    let right = textureLoad(height_texture, right_coord, 0).r;
    let up = textureLoad(height_texture, up_coord, 0).r;
    let normal = normalize(vec3<f32>((center - right) * 12.0, 1.0, (center - up) * 12.0));
    let view = normalize(vec3<f32>(0.0, 0.6, 1.0));
    let light_dir = normalize(u.light.xyz);
    let fresnel = pow(1.0 - max(dot(normal, view), 0.0), 5.0);
    let diffuse = max(dot(normal, light_dir), 0.0);
    let half_vector = normalize(light_dir + view);
    let specular = pow(max(dot(normal, half_vector), 0.0), 48.0);
    let deep = vec3<f32>(0.03, 0.18, 0.32);
    let sky = vec3<f32>(0.35, 0.6, 0.85);
    var color = mix(deep, sky, fresnel * 0.7 + 0.1);
    color = color * (0.35 + 0.65 * diffuse) + vec3<f32>(1.0) * specular * 0.6;
    return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
