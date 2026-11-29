// Hierarchical-Z occlusion test, one invocation per object.
struct Object {
    rect: vec4<f32>,
    info: vec4<f32>,
};
struct Params {
    viewport: vec4<f32>,
    hiz: vec4<f32>,
};

@group(0) @binding(0) var<storage, read> objects: array<Object>;
@group(0) @binding(1) var<storage, read_write> visibility: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var hiz_texture: texture_2d<f32>;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let count = u32(params.hiz.z);
    if (index >= count) { return; }
    let object = objects[index];
    let width = max(u32(params.hiz.x), 1u);
    let height = max(u32(params.hiz.y), 1u);
    let bias = params.hiz.w;
    var minimum = 1.0;
    let offsets = array<vec2<f32>, 5>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 1.0), vec2<f32>(0.5, 0.5));
    for (var sample = 0u; sample < 5u; sample = sample + 1u) {
        let point = object.rect.xy + offsets[sample] * object.rect.zw;
        let uv = point / params.viewport.xy;
        let coord = clamp(vec2<i32>(uv * vec2<f32>(f32(width), f32(height))),
            vec2<i32>(0), vec2<i32>(i32(width) - 1, i32(height) - 1));
        minimum = min(minimum, textureLoad(hiz_texture, coord, 0).r);
    }
    visibility[index] = select(0u, 1u, minimum + bias >= object.info.x);
}
