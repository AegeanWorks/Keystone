//! Deterministic deferred-render contracts: cascade splits, SSAO and graph wiring.

use keystone as k;
use k::deferred_render::{
    apply_ssao, CascadeConfig, DeferredSettings, SsaoKernel, SsaoSettings,
};
use k::frame_graph::{FrameGraph, PassKind};
use k::math3d::{Mat4, Vec3};
use k::render::Framebuffer;
use k::scene::PostSettings;

fn cascades() -> CascadeConfig {
    CascadeConfig::new(3, 0.5, 100.0, 0.7, 12.0).unwrap()
}

fn flat(value: f64) -> [f64; 16] { Mat4::identity().flat().map(|_| value) }

#[test]
fn cascade_splits_are_continuous_monotonic_and_reproducible() {
    let config = cascades();
    let splits = config.splits();
    assert_eq!(splits.len(), 3);
    assert_eq!(splits[0].0, 0.5);
    assert_eq!(splits[2].1, 100.0);
    for pair in splits.windows(2) {
        assert_eq!(pair[0].1, pair[1].0);
        assert!(pair[0].1 > pair[0].0);
    }
    assert_eq!(splits, config.splits());
    let matrices = config.light_matrices(Vec3::ZERO, Vec3::new(-1.0, -1.0, 0.0)).unwrap();
    assert_eq!(matrices.len(), 3);
    assert!(matrices.iter().all(|m| m.flat().iter().all(|v| v.is_finite())));
    assert_eq!(matrices, config.light_matrices(Vec3::ZERO, Vec3::new(-1.0, -1.0, 0.0)).unwrap());
    assert!(config.report()["splits"].is_array());
}

#[test]
fn cascade_configuration_rejects_invalid_geometry() {
    assert!(CascadeConfig::new(0, 0.5, 10.0, 0.5, 1.0).is_err());
    assert!(CascadeConfig::new(1, 0.0, 10.0, 0.5, 1.0).is_err());
    assert!(CascadeConfig::new(1, 10.0, 10.0, 0.5, 1.0).is_err());
    assert!(CascadeConfig::new(1, 1.0, 10.0, 1.5, 1.0).is_err());
    assert!(CascadeConfig::new(1, 1.0, 10.0, 0.5, 0.0).is_err());
    let _ = flat(0.0);
}

#[test]
fn ssao_kernel_is_seeded_hemisphere_samples() {
    let settings = SsaoSettings::default();
    let kernel = SsaoKernel::new(&settings).unwrap();
    assert_eq!(kernel.samples.len(), settings.samples);
    assert!(kernel.samples.iter().all(|sample| sample.length() > 0.9 && sample.length() < 1.1));
    assert_eq!(kernel, SsaoKernel::new(&settings).unwrap());
    let other = SsaoSettings::new(2, 8, 0.7, 0.02, 99).unwrap();
    assert_ne!(kernel, SsaoKernel::new(&other).unwrap());
    assert!(SsaoSettings::new(0, 8, 0.7, 0.02, 1).is_err());
    assert!(SsaoSettings::new(2, 0, 0.7, 0.02, 1).is_err());
    assert!(SsaoSettings::new(2, 8, 2.0, 0.02, 1).is_err());
}

fn seam_framebuffer() -> Framebuffer {
    let mut frame = Framebuffer::new(16, 16);
    for y in 0..16 {
        for x in 0..16 {
            frame.set_pixel(x, y, [200, 200, 200]);
            let depth = if x < 8 { 10.0 } else { 12.0 };
            frame.set_depth(x, y, depth);
        }
    }
    frame
}

#[test]
fn ssao_darkens_occluded_seam_and_leaves_flat_surface_untouched() {
    let settings = SsaoSettings::default();
    let mut flat_surface = seam_framebuffer();
    for y in 0..16 { for x in 0..16 { flat_surface.set_depth(x, y, 10.0); } }
    let before = flat_surface.pixel(4, 8);
    assert_eq!(apply_ssao(&mut flat_surface, &settings).unwrap(), 0);
    assert_eq!(flat_surface.pixel(4, 8), before);

    let mut seam = seam_framebuffer();
    let changed = apply_ssao(&mut seam, &settings).unwrap();
    assert!(changed > 0);
    assert!(seam.pixel(8, 8)[0] < 200);
}

#[test]
fn frame_graph_ssao_pass_changes_pixels_only_when_enabled() {
    let mut graph = FrameGraph::new();
    assert!(graph.passes().iter().any(|p| p.kind == PassKind::Ssao));
    assert!(graph.passes().iter().any(|p| p.kind == PassKind::Cascade));
    assert!(!graph.is_enabled("ssao"));
    assert_eq!(graph.report()["passes"].as_array().unwrap().len(), 10);
    let settings = DeferredSettings::default();
    let post = PostSettings { enabled: false, ..PostSettings::default() };
    for name in ["bloom", "post", "overlay"] { assert!(graph.set_enabled(name, false)); }

    let mut frame = seam_framebuffer();
    let before = frame.pixel(8, 8);
    graph.execute_with_deferred(&mut frame, &post, &settings);
    assert_eq!(frame.pixel(8, 8), before);

    assert!(graph.set_enabled("ssao", true));
    graph.execute_with_deferred(&mut frame, &post, &settings);
    assert_ne!(frame.pixel(8, 8), before);
    assert!(settings.report()["ssao"]["samples"].is_number());
}

#[cfg(feature = "gpu")]
#[test]
fn wgpu_deferred_entry_point_is_deterministic() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else {
        println!("no GPU adapter; skipping deferred integration check");
        return;
    };
    let mut scene = k::scene::Scene::new("deferred");
    let mut node = k::scene::Node::new("cube");
    node.mesh = Some(k::primitives::cube_default());
    scene.add(node).unwrap();
    let nodes: Vec<&k::scene::Node> = scene.root.children.iter().collect();
    let camera = k::camera::PerspectiveCamera::new(Vec3::new(0.0, 2.0, 6.0), 0.0, 0.0);
    let light = k::scene::DirectionalLight::new(
        Vec3::new(-0.4, -1.0, -0.6), Vec3::ONE, 2.0).unwrap();
    let settings = DeferredSettings::default();
    let first = device.render_scene_deferred(
        &nodes, &camera, light, Vec3::new(0.2, 0.2, 0.25), &settings, 64, 48,
    ).unwrap();
    let second = device.render_scene_deferred(
        &nodes, &camera, light, Vec3::new(0.2, 0.2, 0.25), &settings, 64, 48,
    ).unwrap();
    assert_eq!(first.len(), 64 * 48 * 3);
    assert_eq!(first, second);
}
