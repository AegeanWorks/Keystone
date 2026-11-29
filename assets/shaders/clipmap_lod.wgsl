// Camera-driven clipmap tile LOD selection.
struct Tile {
    center: vec4<f32>,
    key: vec4<f32>,
};
struct Params {
    camera: vec4<f32>,
    world: vec4<f32>,
};

@group(0) @binding(0) var<storage, read> tiles: array<Tile>;
@group(0) @binding(1) var<storage, read_write> lods: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let tile = tiles[index];
    let delta = vec2<f32>(tile.center.x - params.camera.x,
        tile.center.z - params.camera.z);
    let distance = max(length(delta), 0.0);
    let extent = params.world.x * params.world.y;
    let ratio = max(distance / extent, 1.0);
    let selected = min(u32(floor(log2(ratio))), u32(params.world.z) - 1u);
    lods[index] = selected;
}
