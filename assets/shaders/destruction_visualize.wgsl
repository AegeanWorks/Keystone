// Visualize Voronoi destruction cells as nearest-centroid shards.
struct Params { viewport: vec4<f32>, world: vec4<f32>, };
@group(0) @binding(0) var<storage, read> cells: array<vec4<f32>>;
@group(0) @binding(1) var<uniform> u: Params;
struct Fullscreen { @builtin(position) position: vec4<f32>, };
@vertex fn vs_main(@builtin(vertex_index) index: u32) -> Fullscreen {
    let corners = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var out: Fullscreen; out.position = vec4<f32>(corners[index], 0.0, 1.0); return out;
}
@fragment fn fs_main(in: Fullscreen) -> @location(0) vec4<f32> {
    let width = u32(u.viewport.x); let height = u32(u.viewport.y);
    let coord = clamp(vec2<u32>(in.position.xy), vec2<u32>(0), vec2<u32>(width - 1u, height - 1u));
    let point = vec2<f32>(f32(coord.x) / f32(width) * u.world.x, f32(coord.y) / f32(height) * u.world.y);
    var best = 0u; var best_distance = 1e20;
    for (var i = 0u; i < u32(u.world.z); i = i + 1u) {
        let cell = cells[i];
        let distance = length(point - cell.xy);
        if (distance < best_distance) { best_distance = distance; best = i; }
    }
    let shade = f32(best) / max(f32(u.world.z) - 1.0, 1.0);
    return vec4<f32>(mix(vec3<f32>(0.1, 0.3, 0.6), vec3<f32>(0.95, 0.65, 0.2), shade), 1.0);
}
