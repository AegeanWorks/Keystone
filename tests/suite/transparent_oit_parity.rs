//! Deterministic weighted-blended OIT contracts and deferred wiring.

use keystone as k;
use k::frame_graph::{FrameGraph, PassKind};
use k::gbuffer::composite_transparent_oit;
#[cfg(feature = "gpu")]
use k::math3d::Vec3;
use k::render::Framebuffer;
use k::scene::PostSettings;
use k::transparent_oit::{composite_transparent, OitAccumulator, OitConfig, OitFragment};

fn config() -> OitConfig { OitConfig::default() }

fn fragment(x: usize, y: usize, color: [u8; 3], alpha: u8, depth: f64) -> OitFragment {
    OitFragment::new(x, y, color, alpha, depth).unwrap()
}

fn opaque() -> Framebuffer {
    let mut frame = Framebuffer::new(8, 8);
    frame.clear([200, 200, 200]);
    for y in 0..8 { for x in 0..8 { frame.set_depth(x, y, 5.0); } }
    frame
}

#[test]
fn oit_configuration_is_validated() {
    let defaults = config();
    assert!(defaults.weight_scale > 0.0 && defaults.min_weight > 0.0);
    assert_eq!(defaults.report(), config().report());
    assert!(OitConfig::new(0.0, 0.01).is_err());
    assert!(OitConfig::new(0.03, 0.0).is_err());
    assert!(OitConfig::new(f64::NAN, 0.01).is_err());
    assert!(OitFragment::new(0, 0, [0, 0, 0], 128, -0.5).is_err());
    assert!(OitFragment::new(0, 0, [0, 0, 0], 128, f64::INFINITY).is_err());
    assert!(OitFragment::new(99, 0, [0, 0, 0], 128, 0.5).is_ok());
}

#[test]
fn accumulation_is_order_independent_and_deterministic() {
    let first = fragment(4, 4, [0, 255, 0], 128, 0.25);
    let second = fragment(4, 4, [255, 0, 0], 64, 0.75);
    let mut forward = OitAccumulator::new(8, 8);
    forward.accumulate(&first, &config()).unwrap();
    forward.accumulate(&second, &config()).unwrap();
    let mut reverse = OitAccumulator::new(8, 8);
    reverse.accumulate(&second, &config()).unwrap();
    reverse.accumulate(&first, &config()).unwrap();
    assert_eq!(forward.report(), reverse.report());
    assert_eq!(forward.resolve(&opaque()).unwrap().as_rgb(),
        reverse.resolve(&opaque()).unwrap().as_rgb());
    let outside = fragment(9, 9, [0, 0, 0], 128, 0.5);
    assert!(!forward.accumulate(&outside, &config()).unwrap());
}

#[test]
fn resolve_blends_transparent_over_opaque() {
    let mut accumulator = OitAccumulator::new(8, 8);
    accumulator.accumulate(&fragment(3, 3, [0, 255, 0], 128, 0.5), &config()).unwrap();
    let resolved = accumulator.resolve(&opaque()).unwrap();
    let pixel = resolved.pixel(3, 3);
    assert_ne!(pixel, [200, 200, 200]);
    assert!(pixel[1] > pixel[0]);
    assert_eq!(resolved.pixel(0, 0), [200, 200, 200]);
}

#[test]
fn compositor_changes_only_covered_pixels_and_is_reproducible() {
    let fragments = [
        fragment(2, 2, [0, 255, 0], 128, 0.25),
        fragment(2, 2, [255, 0, 0], 64, 0.75),
    ];
    let changed = composite_transparent(&mut opaque(), &[fragment(1, 1, [0, 0, 255], 200, 0.4)], &config()).unwrap();
    assert_eq!(changed, 1);
    let mut first = opaque();
    let mut second = opaque();
    assert_eq!(composite_transparent_oit(&mut first, &fragments, &config()).unwrap(), 1);
    composite_transparent_oit(&mut second, &fragments, &config()).unwrap();
    assert_eq!(first.as_rgb(), second.as_rgb());
    assert_ne!(first.pixel(2, 2), [200, 200, 200]);
}

#[test]
fn frame_graph_oit_stage_is_opt_in() {
    let mut graph = FrameGraph::new();
    assert_eq!(graph.report()["passes"].as_array().unwrap().len(), 10);
    assert!(graph.passes().iter().any(|p| p.kind == PassKind::Oit));
    assert!(!graph.is_enabled("oit"));
    let post = PostSettings { enabled: false, ..PostSettings::default() };
    for name in ["bloom", "post", "overlay"] { assert!(graph.set_enabled(name, false)); }
    let fragments = [fragment(4, 4, [0, 255, 0], 200, 0.5)];
    let mut frame = opaque();
    let before = frame.pixel(4, 4);
    graph.execute_with_oit(&mut frame, &fragments, &config(), &post);
    assert_eq!(frame.pixel(4, 4), before);
    assert!(graph.set_enabled("oit", true));
    graph.execute_with_oit(&mut frame, &fragments, &config(), &post);
    assert_ne!(frame.pixel(4, 4), before);
}

#[cfg(feature = "shader")]
#[test]
fn oit_shaders_validate_with_naga() {
    for source in [
        include_str!("../../assets/shaders/oit_accumulate.wgsl"),
        include_str!("../../assets/shaders/oit_resolve.wgsl"),
    ] {
        naga::front::wgsl::parse_str(source).unwrap_or_else(|error| panic!("invalid WGSL: {error}"));
    }
}

#[cfg(feature = "gpu")]
#[test]
fn wgpu_oit_path_is_deterministic() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else {
        println!("no GPU adapter; skipping OIT integration check");
        return;
    };
    let mut scene = k::scene::Scene::new("oit");
    let mut floor = k::scene::Node::new("floor");
    floor.mesh = Some(k::primitives::cube_default());
    scene.add(floor).unwrap();
    let mut glass = k::scene::Node::new("glass");
    glass.mesh = Some(k::primitives::cube_default());
    glass.material = Some(k::geometry::Material::default().with_opacity(0.4).unwrap());
    scene.add(glass).unwrap();
    let nodes: Vec<&k::scene::Node> = scene.root.children.iter().collect();
    let camera = k::camera::PerspectiveCamera::new(Vec3::new(0.0, 2.0, 6.0), 0.0, 0.0);
    let lights = [k::scene::DirectionalLight::new(
        Vec3::new(-0.4, -1.0, -0.6), Vec3::ONE, 2.0).unwrap()];
    let first = device.render_scene_oit(&nodes, &camera, &lights, Vec3::new(0.2, 0.2, 0.2), 64, 48).unwrap();
    let second = device.render_scene_oit(&nodes, &camera, &lights, Vec3::new(0.2, 0.2, 0.2), 64, 48).unwrap();
    assert_eq!(first.len(), 64 * 48 * 3);
    assert_eq!(first, second);
}
