// Virtual-texture sampling: resolve a virtual page through the feedback page table.
struct Params {
    viewport: vec4<f32>,
    atlas: vec4<f32>,
    page: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Params;
@group(0) @binding(1) var atlas_texture: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var<storage, read> page_table: array<vec4<u32>>;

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
    let uv = in.position.xy / u.viewport.xy;
    let grid_x = max(u32(u.page.y), 1u);
    let grid_y = max(u32(u.page.z), 1u);
    let gx = min(u32(uv.x * f32(grid_x)), grid_x - 1u);
    let gy = min(u32(uv.y * f32(grid_y)), grid_y - 1u);
    let entry = page_table[gx + gy * grid_x];
    let slot = entry.x;
    let slots_x = max(u32(u.atlas.z), 1u);
    let atlas_x = slot % slots_x;
    let atlas_y = slot / slots_x;
    let local = fract(vec2<f32>(uv.x * f32(grid_x), uv.y * f32(grid_y)));
    let atlas_uv = (vec2<f32>(f32(atlas_x), f32(atlas_y)) + local)
        * u.page.x / u.atlas.xy;
    return vec4<f32>(textureSampleLevel(atlas_texture, atlas_sampler, atlas_uv, 0.0).rgb, 1.0);
}
