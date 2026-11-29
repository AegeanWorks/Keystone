//! Deterministic reflection-probe capture and IBL contracts.

use keystone as k;
use k::physics::AABB;
use k::reflection_probe::{capture_probe, convolve_probe, CubeMap, ReflectionProbe, SceneEnvironment};
use k::math3d::Vec3;

fn probe() -> ReflectionProbe {
    ReflectionProbe::new("sun-room", Vec3::new(0.0, 1.0, 0.0), 20.0, 8).unwrap()
}

fn environment() -> SceneEnvironment {
    SceneEnvironment::new(
        Vec3::new(0.30, 0.45, 0.70), Vec3::new(0.10, 0.09, 0.08),
        Vec3::new(0.0, 1.0, 0.0), Vec3::new(2.0, 1.8, 1.5),
    ).unwrap()
}

#[test]
fn probe_and_cubemap_round_trip() {
    let p = probe();
    assert_eq!(ReflectionProbe::from_json(&p.to_json()).unwrap(), p);
    assert!(ReflectionProbe::new("bad", Vec3::ZERO, 1.0, 0).is_err());
    let captured = capture_probe(&p, &environment(), &[]).unwrap();
    assert_eq!(CubeMap::from_json(&captured.to_json()).unwrap(), captured);
    assert_eq!(captured.report()["size"], 8);
    assert_eq!(captured, capture_probe(&p, &environment(), &[]).unwrap());
}

#[test]
fn capture_is_deterministic_and_bounded() {
    let p = probe();
    let captured = capture_probe(&p, &environment(), &[]).unwrap();
    assert_eq!(captured.sample(Vec3::UP), captured.sample(Vec3::UP));
    assert!(captured.sample(Vec3::UP).length() < 4.0);
    let mut occluder = AABB::new(Vec3::new(0.0, 3.0, 0.0), Vec3::new(1.0, 1.0, 1.0)).unwrap();
    let _ = &mut occluder;
    let blocked = capture_probe(&p, &environment(), &[occluder]).unwrap();
    assert_ne!(blocked, captured);
}

#[test]
fn convolution_is_deterministic_and_roughness_dependent() {
    let captured = capture_probe(&probe(), &environment(), &[]).unwrap();
    let mirror = convolve_probe(&captured, 0.0).unwrap();
    let rough = convolve_probe(&captured, 0.9).unwrap();
    assert_eq!(mirror, convolve_probe(&captured, 0.0).unwrap());
    assert_ne!(mirror, rough);
    assert!(rough.sample(Vec3::UP).length() < 4.0);
    assert_eq!(rough.report()["roughness"], 0.9);
    assert!(convolve_probe(&captured, 1.5).is_err());
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_reflection_ibl_changes_pbr_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut scene = k::scene::Scene::new("ibl");
    let mut node = k::scene::Node::new("sphere");
    node.mesh = Some(k::primitives::cube_default());
    scene.add(node).unwrap();
    let nodes: Vec<&k::scene::Node> = scene.root.children.iter().collect();
    let camera = k::camera::PerspectiveCamera::new(Vec3::new(0.0, 1.0, 5.0), 0.0, 0.0);
    let light = k::scene::DirectionalLight::default();
    let tone = k::pbr::ToneMapping::None;
    let bright = SceneEnvironment::new(
        Vec3::new(2.0, 2.0, 2.0), Vec3::new(0.5, 0.5, 0.5),
        Vec3::new(0.0, 1.0, 0.0), Vec3::new(4.0, 4.0, 4.0),
    ).unwrap();
    let dark = SceneEnvironment::new(
        Vec3::new(0.01, 0.01, 0.01), Vec3::ZERO,
        Vec3::new(0.0, 1.0, 0.0), Vec3::ZERO,
    ).unwrap();
    let bright_capture = capture_probe(&probe(), &bright, &[]).unwrap();
    let dark_capture = capture_probe(&probe(), &dark, &[]).unwrap();
    let first = device.render_scene_pbr_ibl(&nodes, &camera, light, Vec3::ZERO, tone, 1.0,
        &probe(), &bright_capture, 64, 48).unwrap();
    let second = device.render_scene_pbr_ibl(&nodes, &camera, light, Vec3::ZERO, tone, 1.0,
        &probe(), &bright_capture, 64, 48).unwrap();
    let dim = device.render_scene_pbr_ibl(&nodes, &camera, light, Vec3::ZERO, tone, 1.0,
        &probe(), &dark_capture, 64, 48).unwrap();
    assert_eq!(first.len(), 64 * 48 * 3);
    assert_eq!(first, second);
    assert!(first.iter().any(|value| *value > 0));
    assert_ne!(first, dim, "reflection probe must change PBR pixels");
}

