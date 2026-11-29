// GPU mesh cluster LOD selection from camera distance.
struct Cluster {
    center: vec4<f32>,
    info: vec4<f32>,
};
struct Params {
    camera: vec4<f32>,
    world: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> clusters: array<Cluster>;
@group(0) @binding(1) var<storage, read_write> levels: array<u32>;
@group(0) @binding(2) var<uniform> params: Params;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    if (index >= u32(params.world.x)) { return; }
    let cluster = clusters[index];
    let distance = max(length(cluster.center.xyz - params.camera.xyz), 0.0);
    let ratio = max(distance / max(cluster.center.w, 1e-6), 1.0);
    levels[index] = min(u32(floor(log2(ratio))), 3u);
}
