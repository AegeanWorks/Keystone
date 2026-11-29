//! Screen-space contact shadow runtime contracts.

use keystone as k;
use k::screen_space_contact_shadows::{ContactShadowRuntime, ContactShadowSettings};

fn settings(intensity: f64) -> ContactShadowSettings {
    ContactShadowSettings::new(64, 48, 8, 0.6, intensity, 0.01).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings(0.8);
    assert_eq!(ContactShadowSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["samples"], 8);
    assert!(ContactShadowSettings::new(0, 48, 8, 0.6, 0.8, 0.01).is_err());
    assert!(ContactShadowSettings::new(64, 48, 0, 0.6, 0.8, 0.01).is_err());
}

#[test]
fn occlusion_replays_deterministically() {
    let mut first = ContactShadowRuntime::new(settings(0.8)).unwrap();
    let mut replay = ContactShadowRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.occlusion().len(), 64 * 48);
    assert!(first.occlusion().iter().all(|v| v.is_finite() && *v >= 0.0));
    assert!(first.step(0.0).is_err());
}

#[test]
fn engine_exposes_contact_shadows() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.contact_shadow_report()["samples"], 8);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_contact_shadow_intensity_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut weak = ContactShadowRuntime::new(settings(0.05)).unwrap();
    let mut strong = ContactShadowRuntime::new(settings(1.8)).unwrap();
    weak.step(1.0 / 60.0).unwrap();
    strong.step(1.0 / 60.0).unwrap();
    let pixels = device.render_contact_shadows(&weak, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_contact_shadows(&weak, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_contact_shadows(&strong, 64, 48).unwrap();
    assert_ne!(pixels, different, "contact shadow intensity must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "contact-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("contact-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "contact-game".to_string() }
}
