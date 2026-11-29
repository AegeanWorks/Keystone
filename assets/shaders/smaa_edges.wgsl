// Detect subpixel edges in compute.
struct Params {
    settings: vec4<f32>,
};
@group(0) @binding(0) var<storage, read_write> edges: array<f32>;
@group(0) @binding(1) var<uniform> u: Params;

fn luminance(x: u32, y: u32) -> f32 {
    return 0.5 + 0.4 * sin(f32(x) * 0.3) * cos(f32(y) * 0.25);
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.settings.x);
    let height = u32(u.settings.y);
    if (index >= width * height) { return; }
    let x = index % width;
    let y = index / width;
    let center = luminance(x, y);
    let search = u32(u.settings.w);
    var contrast = 0.0;
    for (var offset = 1u; offset <= search; offset = offset + 1u) {
        let nx = min(x + offset, width - 1u);
        let ny = min(y + offset, height - 1u);
        contrast = contrast + abs(center - luminance(nx, y))
            + abs(center - luminance(x, ny));
    }
    edges[index] = clamp(contrast / f32(search) - u.settings.z, 0.0, 1.0);
}
