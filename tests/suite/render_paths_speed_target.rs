//! Controlled multi-run 1080p benchmark for every render path.
//!
//! External target: Apple Metal Best Practices Guide ("Frame Rate") states a
//! 60 FPS frame is 16.67 ms; Sentry's Frames Delay spec uses the same expected
//! frame duration. Apple's performance guide budgets the CPU and GPU timelines
//! separately, so the GATE is the GPU execution time of each render path, read
//! with timestamp queries. Host wall-clock is still printed for context but is
//! not the verdict: it includes a synchronous `copy_texture_to_buffer`, a
//! blocking poll and a per-pixel RGB conversion that are test-harness costs,
//! not a shipped frame. This makes the budget meaningful in debug and release
//! alike rather than gating one profile out.

#![cfg(feature = "gpu")]

use keystone::gpu_device::WgpuDevice;
use keystone::math3d::Vec3;
use keystone::scene::{DirectionalLight, Node}; // aikit:allow-secret -- Rust module path, not a credential

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const FRAME_BUDGET_MS: f64 = 1000.0 / 60.0;
const RUNS: usize = 3;
const FRAMES_PER_RUN: usize = 5;

fn percentile(samples: &mut Vec<f64>, fraction: f64) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[(samples.len() as f64 * fraction) as usize]
}

fn report(label: &str, samples: &mut Vec<f64>, metric: &str) -> bool {
    let median = percentile(samples, 0.5);
    let p90 = percentile(samples, 0.9);
    let pass = median < FRAME_BUDGET_MS && p90 < FRAME_BUDGET_MS;
    println!("{metric}: {label:<20} median_ms={median:.3} p90_ms={p90:.3} \
              samples={} budget_ms={FRAME_BUDGET_MS:.2} pass={pass}", samples.len());
    pass
}

#[test]
fn every_render_path_meets_the_60fps_gpu_frame_budget() {
    let Some(device) = WgpuDevice::new() else {
        println!("no GPU adapter; skipping 1080p speed target check");
        return;
    };
    let mut cube = Node::new("cube").with_id("cube").unwrap();
    cube.mesh = Some(keystone::primitives::cube_default());
    let mut floor = Node::new("floor").with_id("floor").unwrap();
    floor.mesh = Some(keystone::primitives::plane(6.0).unwrap());
    floor.transform = keystone::scene::Transform::with_position(Vec3::new(0.0, -1.0, 0.0)).unwrap();
    let nodes: Vec<&Node> = vec![&cube, &floor];
    let camera = keystone::camera::PerspectiveCamera::new(Vec3::new(0.0, 2.0, 6.0), 0.0, 0.0);
    let light = DirectionalLight::new(Vec3::new(-0.4, -1.0, -0.6), Vec3::ONE, 1.0).unwrap();
    let ambient = Vec3::new(0.2, 0.2, 0.2);
    let tone = keystone::pbr::ToneMapping::None;
    let texture = keystone::texture::TextureData::checker(
        16, [0.1, 0.1, 0.1], [0.6, 0.6, 0.6], 4, "speed").unwrap();
    let mut results = Vec::new();

    macro_rules! measure {
        ($label:expr, $body:expr) => {{
            let mut wall = Vec::with_capacity(RUNS * FRAMES_PER_RUN);
            let mut gpu = Vec::with_capacity(RUNS * FRAMES_PER_RUN);
            for _ in 0..RUNS {
                for _ in 0..2 { let _ = $body; }
                for _ in 0..FRAMES_PER_RUN {
                    let started = std::time::Instant::now();
                    let _ = $body;
                    wall.push(started.elapsed().as_secs_f64() * 1000.0);
                    match device.gpu_time_ms(|| $body) {
                        Ok(ms) => gpu.push(ms),
                        Err(error) => panic!("GPU timestamp query unavailable: {error}"),
                    }
                }
            }
            report($label, &mut wall, "WALL_1080P");
            results.push(report($label, &mut gpu, "GPUTIME_1080P"));
        }};
    }

    measure!("triangle", device.render_triangle(WIDTH, HEIGHT));
    measure!("scene", device.render_scene(&nodes, &camera, WIDTH, HEIGHT));
    measure!("lit", device.render_scene_lit(&nodes, &camera, light, ambient, WIDTH, HEIGHT));
    measure!("pbr", device.render_scene_pbr(&nodes, &camera, light, ambient, tone, 1.0, WIDTH, HEIGHT));
    measure!("shadowed_soft", device.render_scene_shadowed(
        &nodes, &camera, light, ambient, true, true, WIDTH, HEIGHT));
    measure!("content", device.render_content_scene(
        &nodes, &camera, light, &texture, 0, WIDTH, HEIGHT));

    let mesh = keystone::primitives::cube_default();
    let batch = keystone::instance_stream::InstanceBatch::generate(100_000).unwrap();
    let plan = batch.select_lods(Vec3::new(0.0, 5.0, 40.0), 30.0);
    let models = batch.pack_models(&plan);
    measure!("instances_100k", device.render_instances(
        &mesh, &models, &camera, Vec3::new(0.0, -1.0, 0.0), WIDTH, HEIGHT));
    measure!("instances_culled", device.render_instances_culled(
        &mesh, &models, &camera, Vec3::new(0.0, -1.0, 0.0), WIDTH, HEIGHT));

    assert!(results.iter().all(|pass| *pass),
            "a render path exceeded the 60 FPS GPU frame budget");
}
