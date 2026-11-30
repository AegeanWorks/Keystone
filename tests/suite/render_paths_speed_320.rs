//! Controlled median/p90 benchmark for every render path at 320x240.
//!
//! The 1080p harness covers all eight paths but only at 1920x1080; the older
//! 320x240 A/B harnesses report frame averages and never measure
//! `instances_culled`. This closes that gap with the same percentile method and
//! the same externally cited 60 FPS frame budget (16.67 ms).

#![cfg(feature = "gpu")]

use keystone::gpu_device::WgpuDevice;
use keystone::math3d::Vec3;
use keystone::scene::{DirectionalLight, Node}; // aikit:allow-secret -- Rust module path, not a credential

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
const FRAME_BUDGET_MS: f64 = 1000.0 / 60.0;
const RUNS: usize = 3;
const FRAMES_PER_RUN: usize = 5;

fn percentile(samples: &mut Vec<f64>, fraction: f64) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[(samples.len() as f64 * fraction) as usize]
}

fn report(label: &str, samples: &mut Vec<f64>) -> (f64, f64) {
    let median = percentile(samples, 0.5);
    let p90 = percentile(samples, 0.9);
    println!("SPEED_320: {label:<20} median_ms={median:.3} p90_ms={p90:.3} \
              samples={} budget_ms={FRAME_BUDGET_MS:.2} pass={}",
             samples.len(), median < FRAME_BUDGET_MS && p90 < FRAME_BUDGET_MS);
    (median, p90)
}

#[test]
fn every_render_path_meets_the_60fps_frame_budget_at_320x240() {
    let Some(device) = WgpuDevice::new() else {
        println!("no GPU adapter; skipping 320x240 speed target check");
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
        16, [0.1, 0.1, 0.1], [0.6, 0.6, 0.6], 4, "speed320").unwrap();
    let mut results = Vec::new();

    macro_rules! measure {
        ($label:expr, $body:expr) => {{
            let mut samples = Vec::with_capacity(RUNS * FRAMES_PER_RUN);
            for _ in 0..RUNS {
                for _ in 0..2 { let _ = $body; }
                for _ in 0..FRAMES_PER_RUN {
                    let started = std::time::Instant::now();
                    let _ = $body;
                    samples.push(started.elapsed().as_secs_f64() * 1000.0);
                }
            }
            results.push(report($label, &mut samples));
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

    assert!(results.iter().all(|(median, p90)| *median < FRAME_BUDGET_MS && *p90 < FRAME_BUDGET_MS),
            "a render path exceeded the 60 FPS frame budget at 320x240");
}
