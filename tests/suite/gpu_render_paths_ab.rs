//! A/B harness for every per-frame render path in `gpu_device.rs`.
//!
//! Run `cargo test --release --features full --test gpu_render_paths_ab -- --nocapture`.
//! The baseline is obtained by stashing `src/gpu_device.rs` and this turn's
//! cache-stats test, then rerunning this identical harness.

#![cfg(feature = "gpu")]

use keystone::gpu_device::WgpuDevice;
use keystone::math3d::Vec3;
use keystone::scene::{DirectionalLight, Node, Transform}; // aikit:allow-secret -- Rust module path, not a credential

fn scene() -> (Vec<Node>, keystone::camera::PerspectiveCamera, DirectionalLight, Vec3) {
    let mut cube = Node::new("cube").with_id("cube").unwrap();
    cube.mesh = Some(keystone::primitives::cube_default());
    cube.transform = Transform::with_position(Vec3::new(0.0, 0.0, 0.0)).unwrap();
    let mut floor = Node::new("floor").with_id("floor").unwrap();
    floor.mesh = Some(keystone::primitives::plane(6.0).unwrap());
    floor.transform = Transform::with_position(Vec3::new(0.0, -1.0, 0.0)).unwrap();
    let camera = keystone::camera::PerspectiveCamera::new(Vec3::new(0.0, 2.0, 6.0), 0.0, 0.0);
    let light = DirectionalLight::new(Vec3::new(-0.4, -1.0, -0.6), Vec3::ONE, 1.0).unwrap();
    (vec![cube, floor], camera, light, Vec3::new(0.2, 0.2, 0.2))
}

fn report(label: &str, frames: u32, started: std::time::Instant) {
    let elapsed = started.elapsed().as_secs_f64();
    println!("AB2_{label}: frames={frames} fps={:.2} avg_ms={:.3}",
             frames as f64 / elapsed, elapsed * 1000.0 / frames as f64);
}

#[test]
fn ab_all_render_paths() {
    let Some(device) = WgpuDevice::new() else {
        println!("no GPU adapter; skipping render-path A/B benchmark");
        return;
    };
    let (owned, camera, light, ambient) = scene();
    let nodes: Vec<&Node> = owned.iter().collect();
    let frames = 20u32;
    let (width, height) = (320u32, 240u32);

    device.render_triangle(width, height).unwrap();
    let started = std::time::Instant::now();
    for _ in 0..frames { device.render_triangle(width, height).unwrap(); }
    report("triangle", frames, started);

    device.render_scene(&nodes, &camera, width, height).unwrap();
    let started = std::time::Instant::now();
    for _ in 0..frames { device.render_scene(&nodes, &camera, width, height).unwrap(); }
    report("scene", frames, started);

    device.render_scene_lit(&nodes, &camera, light, ambient, width, height).unwrap();
    let started = std::time::Instant::now();
    for _ in 0..frames { device.render_scene_lit(&nodes, &camera, light, ambient, width, height).unwrap(); }
    report("lit", frames, started);

    let tone = keystone::pbr::ToneMapping::None;
    device.render_scene_pbr(&nodes, &camera, light, ambient, tone, 1.0, width, height).unwrap();
    let started = std::time::Instant::now();
    for _ in 0..frames {
        device.render_scene_pbr(&nodes, &camera, light, ambient, tone, 1.0, width, height).unwrap();
    }
    report("pbr", frames, started);

    device.render_scene_shadowed(&nodes, &camera, light, ambient, true, true, width, height).unwrap();
    let started = std::time::Instant::now();
    for _ in 0..frames {
        device.render_scene_shadowed(&nodes, &camera, light, ambient, true, true, width, height).unwrap();
    }
    report("shadowed_soft", frames, started);

    use keystone::gpu_skinning::bone_palette;
    let mut mesh = keystone::primitives::cube_default();
    mesh.joints = vec![vec![0]; mesh.vertex_count()];
    mesh.weights = vec![vec![1.0]; mesh.vertex_count()];
    mesh.skin_joints = vec!["joint".to_string()];
    mesh.skin_inverse_bind = vec![keystone::math3d::Mat4::identity().flat()];
    let mut skel = keystone::scene::Scene::new("skel");
    skel.add(Node::new("joint").with_id("joint").unwrap()).unwrap();
    let bones = bone_palette(&skel, &mesh).unwrap();
    let skin_camera = keystone::camera::PerspectiveCamera::new(Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0);
    device.render_skinned_mesh(&mesh, &bones, &skin_camera, Vec3::ONE, Vec3::new(0.0, 0.0, -1.0), width, height).unwrap();
    let started = std::time::Instant::now();
    for _ in 0..frames {
        device.render_skinned_mesh(&mesh, &bones, &skin_camera, Vec3::ONE,
                                    Vec3::new(0.0, 0.0, -1.0), width, height).unwrap();
    }
    report("skinned", frames, started);
}
