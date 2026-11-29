// Accumulate a procedurally lit sample along per-texel velocity.
struct Params {
    viewport: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(0) var<storage, read> velocity: array<vec2<f32>>;
@group(0) @binding(1) var<storage, read_write> result: array<f32>;
@group(0) @binding(2) var<uniform> u: Params;

fn source(x: f32, y: f32) -> f32 {
    return 0.5 + 0.4 * sin(x * 0.15) * cos(y * 0.15);
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let width = u32(u.viewport.x);
    let height = u32(u.viewport.y);
    if (index >= width * height) { return; }
    let x = f32(index % width);
    let y = f32(index / width);
    let motion = velocity[index];
    let shutter = u.params.x;
    var sum = 0.0;
    for (var sample = 0; sample < 4; sample = sample + 1) {
        let offset = (f32(sample) / 3.0 - 0.5) * shutter;
        sum = sum + source(x + motion.x * offset, y + motion.y * offset);
    }
    result[index] = clamp(sum / 4.0, 0.0, 1.0);
}
