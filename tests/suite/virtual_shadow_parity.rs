//! Virtual shadow map culling and atlas contracts.

use keystone as k;
use k::math3d::Vec3;
use k::physics::AABB;
use k::virtual_shadow::{ShadowLight, VirtualShadowRuntime, VirtualShadowSettings};

fn settings() -> VirtualShadowSettings { VirtualShadowSettings::new(128, 32, 4, 0.001).unwrap() }

fn lights() -> Vec<ShadowLight> {
    vec![
        ShadowLight::new(1, Vec3::ZERO, 3.0, 1.0).unwrap(),
        ShadowLight::new(2, Vec3::new(10.0, 0.0, 0.0), 3.0, 0.8).unwrap(),
    ]
}

fn casters() -> Vec<AABB> {
    vec![AABB::new(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.5, 0.5, 0.1)).unwrap()]
}

#[test]
fn settings_and_runtime_serialize_and_replay() {
    let s = settings();
    assert_eq!(VirtualShadowSettings::from_json(&s.to_json()).unwrap(), s);
    assert!(VirtualShadowSettings::new(0, 32, 4, 0.001).is_err());
    assert!(ShadowLight::new(3, Vec3::ZERO, 0.0, 1.0).is_err());
    let mut first = VirtualShadowRuntime::new(settings(), lights()).unwrap();
    let mut replay = VirtualShadowRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(first.assign(&casters()).unwrap(), replay.assign(&casters()).unwrap());
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["lights"], 2);
    assert_eq!(first.report()["pages"][0], 1);
}

#[test]
fn engine_exposes_virtual_shadows() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.virtual_shadow_report()["lights"], 1);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "vsm-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("vsm-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "vsm-game".to_string() }
}
#[cfg(feature = "gpu")]
#[test]
fn hardware_virtual_shadows_depend_on_casters() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let s = settings();
    let lights = lights();
    let (pixels, counts) = device.render_virtual_shadows(&s, &lights, &casters(), 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(counts.len(), 2);
    assert!(counts[0] > 0);
    assert_eq!(counts[1], 0);
    assert_eq!((pixels.clone(), counts.clone()),
        device.render_virtual_shadows(&s, &lights, &casters(), 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
    let (empty, _) = device.render_virtual_shadows(&s, &lights, &[], 64, 48).unwrap();
    assert_ne!(pixels, empty, "casters must change shadowed pixels");
}

