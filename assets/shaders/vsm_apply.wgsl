// Apply the virtual atlas to a shaded fullscreen image.
struct Params {
    viewport: vec4<f32>,
};
@group(0) @binding(0) var depth_texture: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: Params;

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
    let uv = in.position.xy / params.viewport.xy;
    let coord = clamp(vec2<i32>(uv * vec2<f32>(textureDimensions(depth_texture))),
        vec2<i32>(0), vec2<i32>(textureDimensions(depth_texture)) - vec2<i32>(1));
    let depth = textureLoad(depth_texture, coord, 0).r;
    let shadow = select(0.35, 1.0, depth >= 0.5);
    return vec4<f32>(vec3<f32>(0.8, 0.75, 0.65) * shadow, 1.0);
}
