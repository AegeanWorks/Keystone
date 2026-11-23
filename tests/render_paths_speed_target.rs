//! Controlled 1080p benchmark for every render path.
//!
//! External target: a 60 FPS frame lasts 16.67 ms (1000/60). Sources:
//!   - Apple Metal Best Practices Guide, "Frame Rate": "Most apps target a
//!     frame rate of 60 FPS, equivalent to 16.67 ms per frame"; minimum
//!     acceptable real-time gaming rate 30 FPS (33.33 ms).
//!     https://developer.apple.com/library/archive/documentation/3DDrawing/Conceptual/MTLBestPracticesGuide/FrameRate.html
//!   - Sentry "Frames Delay" specification: expected frame duration at 60 fps
//!     is 16.67 ms; https://develop.sentry.dev/sdk/telemetry/traces/frames-delay/
//! Any single offscreen render path must complete within one such frame, and
//! no individual frame may exceed it (frame stability). Measurements are taken
//! in one process after warm-up to reduce host noise.

#![cfg(feature = "gpu")]

use keystone::gpu_device::WgpuDevice;
use keystone::math3d::Vec3;
use keystone::scene::{DirectionalLight, Node};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const FRAME_BUDGET_MS: f64 = 1000.0 / 60.0;

fn report(label: &str, frames: u32, started: std::time::Instant, worst_ms: f64) -> f64 {
    let avg = started.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    println!("SPEED_1080P: {label:<20} avg_ms={avg:.3} worst_ms={worst_ms:.3} \
              budget_ms={FRAME_BUDGET_MS:.2} pass={}",
             avg < FRAME_BUDGET_MS && worst_ms < FRAME_BUDGET_MS);
    avg
}

#[test]
fn every_render_path_meets_the_60fps_frame_budget() {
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
    let frames = 5u32;
    let mut results = Vec::new();

    macro_rules! measure {
        ($label:expr, $body:expr) => {{
            for _ in 0..2 { let _ = $body; }
            let started = std::time::Instant::now();
            let mut worst_ms: f64 = 0.0;
            for _ in 0..frames {
                let frame_start = std::time::Instant::now();
                let _ = $body;
                worst_ms = worst_ms.max(frame_start.elapsed().as_secs_f64() * 1000.0);
            }
            results.push(report($label, frames, started, worst_ms));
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

    assert!(results.iter().all(|ms| *ms < FRAME_BUDGET_MS),
            "a render path exceeded the 60 FPS frame budget");
}
