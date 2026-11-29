// Project fading decals onto a fullscreen surface.
struct Decal {
    rect: vec4<f32>,
    color: vec4<f32>,
};
struct Params {
    viewport: vec4<f32>,
    count: vec4<u32>,
};
@group(0) @binding(0) var<storage, read> decals: array<Decal>;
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
    var color = vec3<f32>(0.08, 0.09, 0.12);
    for (var i = 0u; i < params.count.x; i = i + 1u) {
        let decal = decals[i];
        let delta = abs(uv - decal.rect.xy) / max(decal.rect.zw * 0.5, vec2<f32>(1e-6));
        let inside = step(max(delta.x, delta.y), 1.0);
        let falloff = 1.0 - clamp(max(delta.x, delta.y), 0.0, 1.0);
        color = mix(color, decal.color.rgb, inside * decal.color.a * falloff);
    }
    return vec4<f32>(color, 1.0);
}
