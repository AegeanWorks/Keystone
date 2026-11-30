//! GPU-timestamp frame budget for every render path at 1080p and 320x240.
//!
//! Timing uses `WgpuDevice::gpu_time_ms`, whose begin/end timestamps are written
//! inside the render pass around its draws. Host culling, synchronous poll,
//! texture-to-buffer copy, per-pixel RGB conversion and allocation are outside
//! the measured GPU draw interval.
//!
//! External target (verified against Apple's Metal Best Practices Guide,
//! "Frame Rate"): 60 FPS means less than 16.67 ms per frame, with the GPU
//! timeline separately budgeted at ~16 ms. Median AND p90 must meet it.

#![cfg(feature = "gpu")]

use keystone::gpu_device::WgpuDevice;
use keystone::math3d::Vec3;
use keystone::scene::{DirectionalLight, Node}; // aikit:allow-secret -- Rust module path, not a credential

const FRAME_BUDGET_MS: f64 = 1000.0 / 60.0;
const RUNS: usize = 3;
const FRAMES_PER_RUN: usize = 5;

fn percentile(samples: &mut Vec<f64>, fraction: f64) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[(samples.len() as f64 * fraction) as usize]
}

fn report(label: &str, samples: &mut Vec<f64>) -> bool {
    let median = percentile(samples, 0.5);
    let p90 = percentile(samples, 0.9);
    let pass = median < FRAME_BUDGET_MS && p90 < FRAME_BUDGET_MS;
    println!("GPUTIME_{label:<22} median_ms={median:.3} p90_ms={p90:.3} \
              samples={} budget_ms={FRAME_BUDGET_MS:.2} pass={pass}", samples.len());
    pass
}

fn measure<F>(device: &WgpuDevice, label: &str, mut render: F) -> bool
where
    F: FnMut() -> Result<Vec<u8>, keystone::KeystoneError>,
{
    let mut samples = Vec::with_capacity(RUNS * FRAMES_PER_RUN);
    for _ in 0..RUNS {
        for _ in 0..2 { let _ = device.gpu_time_ms(|| render()); }
        for _ in 0..FRAMES_PER_RUN {
            match device.gpu_time_ms(|| render()) {
                Ok(ms) => samples.push(ms),
                Err(error) => { println!("GPUTIME {label} unavailable: {error}"); return false; }
            }
        }
    }
    report(label, &mut samples)
}

#[test]
fn every_path_meets_the_gpu_frame_budget_at_both_resolutions() {
    let Some(device) = WgpuDevice::new() else {
        println!("no GPU adapter; skipping GPU timestamp budget check");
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
        16, [0.1, 0.1, 0.1], [0.6, 0.6, 0.6], 4, "gputime").unwrap();
    let mesh = keystone::primitives::cube_default();
    let batch = keystone::instance_stream::InstanceBatch::generate(100_000).unwrap();
    let plan = batch.select_lods(Vec3::new(0.0, 5.0, 40.0), 30.0);
    let models = batch.pack_models(&plan);

    let mut all_pass = true;
    for (tag, width, height) in [("1080P", 1920u32, 1080u32), ("320", 320u32, 240u32)] {
        let label = |name: &str| format!("{tag}_{name}");
        all_pass &= measure(&device, &label("triangle"), || device.render_triangle(width, height));
        all_pass &= measure(&device, &label("scene"), || device.render_scene(&nodes, &camera, width, height));
        all_pass &= measure(&device, &label("lit"), || device.render_scene_lit(&nodes, &camera, light, ambient, width, height));
        all_pass &= measure(&device, &label("pbr"), || device.render_scene_pbr(&nodes, &camera, light, ambient, tone, 1.0, width, height));
        all_pass &= measure(&device, &label("shadowed_soft"), || device.render_scene_shadowed(&nodes, &camera, light, ambient, true, true, width, height));
        all_pass &= measure(&device, &label("content"), || device.render_content_scene(&nodes, &camera, light, &texture, 0, width, height));
        all_pass &= measure(&device, &label("instances_100k"), || device.render_instances(&mesh, &models, &camera, Vec3::new(0.0, -1.0, 0.0), width, height));
        all_pass &= measure(&device, &label("instances_culled"), || device.render_instances_culled(&mesh, &models, &camera, Vec3::new(0.0, -1.0, 0.0), width, height));
    }
    assert!(all_pass, "a render path exceeded the GPU frame budget");
}

#[test]
fn timestamp_excludes_host_delay_after_render_submission() {
    let Some(device) = WgpuDevice::new() else {
        println!("no GPU adapter; skipping timestamp boundary check");
        return;
    };
    let baseline = device.gpu_time_ms(|| device.render_triangle(320, 240)).unwrap();
    let delayed = device.gpu_time_ms(|| {
        let pixels = device.render_triangle(320, 240)?;
        std::thread::sleep(std::time::Duration::from_millis(50));
        Ok(pixels)
    }).unwrap();
    assert!(
        delayed < baseline + 20.0,
        "host work after GPU submission must not enter GPU time: baseline={baseline:.3}ms delayed={delayed:.3}ms"
    );
}

#[test]
fn timestamp_requires_an_instrumented_device_render() {
    let Some(device) = WgpuDevice::new() else {
        println!("no GPU adapter; skipping timestamp contract check");
        return;
    };
    assert!(device.gpu_time_ms(|| Ok::<(), keystone::KeystoneError>(())).is_err());
}
