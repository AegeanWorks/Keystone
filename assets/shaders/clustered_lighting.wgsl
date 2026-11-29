// Clustered deferred lighting: fullscreen pass over G-buffer textures and
// the storage buffers written by the cluster-cull compute shader.
struct Params {
    viewport: vec4<f32>,
    ambient: vec4<f32>,
    counts: vec4<u32>,
    reserved: vec4<f32>,
};
struct Light {
    position: vec4<f32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var albedo_tex: texture_2d<f32>;
@group(0) @binding(1) var normal_tex: texture_2d<f32>;
@group(0) @binding(2) var depth_tex: texture_depth_2d;
@group(0) @binding(3) var<uniform> u: Params;
@group(0) @binding(4) var<storage, read> lights: array<Light>;
@group(0) @binding(5) var<storage, read> counts: array<u32>;
@group(0) @binding(6) var<storage, read> indices: array<u32>;
@group(0) @binding(7) var<storage, read> gi: array<vec4<f32>>;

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
    let coord = vec2<i32>(in.position.xy);
    let depth = textureLoad(depth_tex, coord, 0);
    if (depth >= 1.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let albedo = textureLoad(albedo_tex, coord, 0).rgb;
    let encoded = textureLoad(normal_tex, coord, 0).xyz;
    let normal = normalize(encoded * 2.0 - vec3<f32>(1.0));
    let tiles_x = u32(u.viewport.z);
    let tiles_y = u32(u.viewport.w);
    let tx = min(u32(f32(coord.x) / u.viewport.x * u.viewport.z), tiles_x - 1u);
    let ty = min(u32(f32(coord.y) / u.viewport.y * u.viewport.w), tiles_y - 1u);
    let cluster = tx + ty * tiles_x;
    let maximum = u.counts.z;
    let available = min(counts[cluster], maximum);
    let sample = vec3<f32>(
        (f32(coord.x) / u.viewport.x - 0.5) * 8.0,
        (0.5 - f32(coord.y) / u.viewport.y) * 6.0,
        0.0);
    var radiance = u.ambient.rgb;
    for (var slot = 0u; slot < available; slot = slot + 1u) {
        let light = lights[indices[cluster * maximum + slot]];
        let offset = light.position.xyz - sample;
        let distance = length(offset);
        if (distance < light.position.w && distance > 0.0001) {
            let falloff = pow(1.0 - distance / light.position.w, 2.0);
            let ndl = max(dot(normal, normalize(offset)), 0.0);
            radiance = radiance + light.color.rgb * (light.color.w * falloff * ndl);
        }
    }
    radiance = radiance + gi[cluster].rgb * 0.25;
    return vec4<f32>(albedo * radiance, 1.0);
}
