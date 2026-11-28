// Deferred lighting: fullscreen pass over the G-buffer targets.
struct Uniforms {
    directions: array<vec4<f32>, 4>,
    colors: array<vec4<f32>, 4>,
    ambient: vec4<f32>,
    viewport: vec4<f32>,
};

@group(0) @binding(0) var albedo_tex: texture_2d<f32>;
@group(0) @binding(1) var normal_tex: texture_2d<f32>;
@group(0) @binding(2) var depth_tex: texture_depth_2d;
@group(0) @binding(3) var<uniform> u: Uniforms;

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
    var radiance = u.ambient.rgb;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let intensity = u.directions[i].w;
        if (intensity > 0.0) {
            let ndl = max(dot(normal, -normalize(u.directions[i].xyz)), 0.0);
            radiance = radiance + u.colors[i].rgb * (ndl * intensity);
        }
    }
    return vec4<f32>(albedo * radiance, 1.0);
}
