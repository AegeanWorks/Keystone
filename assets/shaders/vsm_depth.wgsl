// Rasterize shadow caster quads into a virtual atlas depth page.
struct Caster {
    low: vec4<f32>,
    high: vec4<f32>,
};
struct Params {
    extent: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> casters: array<Caster>;
@group(0) @binding(1) var<uniform> params: Params;

@vertex
fn vs_main(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> @builtin(position) vec4<f32> {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0));
    let box_ = casters[instance];
    let corner = corners[vertex % 6u];
    let point = mix(box_.low.xz, box_.high.xz, corner);
    let ndc = point / params.extent.xy;
    return vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.25, 0.0, 0.0, 1.0);
}
