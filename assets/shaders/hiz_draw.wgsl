// Draw only objects marked visible by the HiZ compute pass.
struct Object {
    rect: vec4<f32>,
    info: vec4<f32>,
};
struct Params {
    viewport: vec4<f32>,
};

@group(0) @binding(0) var<storage, read> objects: array<Object>;
@group(0) @binding(1) var<storage, read> visibility: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> Varyings {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0));
    var out: Varyings;
    if (visibility[instance] == 0u) {
        out.position = vec4<f32>(2.0, 2.0, 0.0, 1.0);
        out.color = vec3<f32>(0.0);
        return out;
    }
    let object = objects[instance];
    let point = object.rect.xy + corners[vertex % 6u] * object.rect.zw;
    let ndc = point / params.viewport.xy * 2.0 - vec2<f32>(1.0);
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    let key = object.info.y;
    out.color = vec3<f32>(0.2 + key * 0.2, 0.7 - key * 0.1, 0.3 + key * 0.1);
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
