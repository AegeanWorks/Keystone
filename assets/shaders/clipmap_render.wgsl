// Draw terrain tiles displaced by an analytic height field.
struct Tile {
    center: vec4<f32>,
    key: vec4<f32>,
};
struct Params {
    camera: vec4<f32>,
    world: vec4<f32>,
};

@group(0) @binding(0) var<storage, read> tiles: array<Tile>;
@group(0) @binding(1) var<storage, read> lods: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) shade: vec3<f32>,
};

fn height(x: f32, z: f32) -> f32 {
    return sin(x * 0.13 + params.world.w) * cos(z * 0.11)
        + 0.5 * sin((x + z) * 0.07 + params.world.w);
}

@vertex
fn vs_main(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> Varyings {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0));
    let tile = tiles[instance];
    let lod = lods[instance];
    let footprint = params.world.x * pow(2.0, f32(lod));
    let point = tile.center.xz + corners[vertex % 6u] * footprint;
    let extent = params.world.x * params.world.y * pow(2.0, params.world.z - 1.0);
    let ndc = point / extent * 2.0 - vec2<f32>(1.0);
    var out: Varyings;
    out.position = vec4<f32>(ndc.x, -ndc.y + height(point.x, point.y) * 0.02, 0.0, 1.0);
    out.shade = vec3<f32>(0.15 + f32(lod) * 0.2, 0.45 + height(point.x, point.y) * 0.1,
        0.25 + f32(lod) * 0.1);
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    return vec4<f32>(in.shade, 1.0);
}
