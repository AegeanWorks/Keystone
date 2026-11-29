// Terrain splat PBR: blend material layers from a fixed-step mask texture.
struct Layer {
    base: vec4<f32>,
    params: vec4<f32>,
};
struct Params {
    viewport: vec4<f32>,
    light: vec4<f32>,
};

@group(0) @binding(0) var mask_texture: texture_2d<f32>;
@group(0) @binding(1) var mask_sampler: sampler;
@group(0) @binding(2) var<storage, read> layers: array<Layer>;
@group(0) @binding(3) var<uniform> u: Params;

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
    let mask = textureSampleLevel(mask_texture, mask_sampler, uv, 0.0);
    let weights = array<f32, 4>(mask.r, mask.g, mask.b, mask.a);
    var total = 0.0;
    for (var i = 0u; i < 4u; i = i + 1u) { total = total + weights[i]; }
    var albedo = vec3<f32>(0.0);
    var roughness = 0.0;
    var metallic = 0.0;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let weight = select(0.0, weights[i] / max(total, 1e-6), i < arrayLength(&layers));
        albedo = albedo + layers[i].base.rgb * weight;
        roughness = roughness + layers[i].base.a * weight;
        metallic = metallic + layers[i].params.x * weight;
    }
    let normal = vec3<f32>(0.0, 1.0, 0.0);
    let ndl = max(dot(normal, normalize(u.light.xyz)), 0.0);
    let diffuse = albedo * (0.2 + 0.8 * ndl) * (1.0 - metallic);
    let specular = albedo * metallic * (1.0 - roughness * 0.5) * ndl;
    return vec4<f32>(clamp(diffuse + specular, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
