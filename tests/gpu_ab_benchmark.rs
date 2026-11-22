//! Standalone A/B benchmark: identical harness, swappable `gpu_device.rs`.
//!
//! Run with `--features full -- --nocapture`. Kept as an integration test so
//! the same harness can measure the cached implementation and the original
//! implementation (via `git stash push -- src/gpu_device.rs`) without editing
//! benchmark code between runs.

#![cfg(feature = "gpu")]

use keystone::gpu_device::WgpuDevice;

#[test]
fn ab_content_scene() {
    use keystone::content_pipeline::{load_content_assets, load_sample_scene, sample_scene_path};
    use keystone::texture::TextureData;

    let Some(device) = WgpuDevice::new() else {
        println!("no GPU adapter; skipping A/B content benchmark");
        return;
    };
    let scene = load_sample_scene(sample_scene_path()).unwrap();
    let content = load_content_assets(&scene).unwrap();
    let nodes: Vec<&keystone::scene::Node> = content.nodes.iter().collect();
    let camera = keystone::camera::PerspectiveCamera::new(
        keystone::math3d::Vec3::new(0.0, 3.0, 8.0), 0.0, 0.0);
    let light = keystone::scene::DirectionalLight::new(
        keystone::math3d::Vec3::new(-0.4, -1.0, -0.6),
        keystone::math3d::Vec3::ONE, 0.35).unwrap();
    let texture = TextureData::checker(16, [0.1, 0.1, 0.1], [0.6, 0.6, 0.6], 4, "bench").unwrap();

    for (width, height, frames) in [(320u32, 240u32, 30u32), (1920, 1080, 5)] {
        let started = std::time::Instant::now();
        for frame in 0..frames {
            device.render_content_scene(
                &nodes, &camera, light, &texture, frame as usize, width, height,
            ).unwrap();
        }
        let elapsed = started.elapsed().as_secs_f64();
        println!("AB_CONTENT: {}x{} frames={} fps={:.2} avg_ms={:.3}",
                 width, height, frames, frames as f64 / elapsed, elapsed * 1000.0 / frames as f64);
    }
}

#[test]
fn ab_instances_100k() {
    use keystone::instance_stream::InstanceBatch;

    let Some(device) = WgpuDevice::new() else {
        println!("no GPU adapter; skipping A/B instance benchmark");
        return;
    };
    let batch = InstanceBatch::generate(100_000).unwrap();
    let camera = keystone::camera::PerspectiveCamera::new(
        keystone::math3d::Vec3::new(0.0, 5.0, 40.0), 0.0, 0.0);
    let plan = batch.select_lods(keystone::math3d::Vec3::new(0.0, 5.0, 40.0), 30.0);
    let models = batch.pack_models(&plan);
    let mesh = keystone::primitives::cube_default();
    let light = keystone::math3d::Vec3::new(0.0, -1.0, 0.0);

    device.render_instances(&mesh, &models, &camera, light, 320, 240).unwrap();
    let frames = 10u32;
    let started = std::time::Instant::now();
    for _ in 0..frames {
        device.render_instances(&mesh, &models, &camera, light, 320, 240).unwrap();
    }
    let elapsed = started.elapsed().as_secs_f64();
    println!("AB_INSTANCES: instances=100000 frames={} fps={:.2} avg_ms={:.3}",
             frames, frames as f64 / elapsed, elapsed * 1000.0 / frames as f64);
}
