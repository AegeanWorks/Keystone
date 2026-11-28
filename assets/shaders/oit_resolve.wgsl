// Fullscreen OIT resolve over opaque colour, weighted sum and revealage.
struct Uniforms {
    viewport: vec4<f32>,
};

@group(0) @binding(0) var base_tex: texture_2d<f32>;
@group(0) @binding(1) var accum_tex: texture_2d<f32>;
@group(0) @binding(2) var reveal_tex: texture_2d<f32>;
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
    let base = textureLoad(base_tex, coord, 0).rgb;
    let weighted = textureLoad(accum_tex, coord, 0);
    let reveal = clamp(textureLoad(reveal_tex, coord, 0).r, 0.0, 1.0);
    if (weighted.w <= 0.0) {
        return vec4<f32>(base, 1.0);
    }
    let average = weighted.rgb / weighted.w;
    return vec4<f32>(average * (1.0 - reveal) + base * reveal, 1.0);
}
