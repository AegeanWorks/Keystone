//! GPU-driven particle force field contracts.

use keystone as k;
use k::math3d::Vec3;
use k::particle_force_fields::{ForceKind, ForceFieldRuntime, ParticleForceField};

fn fields() -> Vec<ParticleForceField> {
    vec![
        ParticleForceField::new(0, Vec3::ZERO, 4.0, 2.0, ForceKind::Attract).unwrap(),
        ParticleForceField::new(1, Vec3::new(5.0, 0.0, 0.0), 3.0, -1.0, ForceKind::Vortex).unwrap(),
    ]
}

#[test]
fn fields_serialize_and_validate() {
    let f = fields();
    assert_eq!(ForceFieldRuntime::from_json(&ForceFieldRuntime::new(f.clone()).unwrap().to_json()).unwrap(),
        ForceFieldRuntime::new(f.clone()).unwrap());
    assert_eq!(f[0].report()["kind"], "attract");
    assert!(ParticleForceField::new(9, Vec3::ZERO, 0.0, 1.0, ForceKind::Attract).is_err());
    assert!(ForceFieldRuntime::new(vec![]).is_err());
}

#[test]
fn force_integration_replays() {
    let mut first = ForceFieldRuntime::new(fields()).unwrap();
    let mut replay = ForceFieldRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(Vec3::new(1.0, 0.0, 0.0), 1.0 / 60.0).unwrap(),
            replay.step(Vec3::new(1.0, 0.0, 0.0), 1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.acceleration(Vec3::new(1.0, 0.0, 0.0)).length() > 0.0);
    assert!(first.step(Vec3::ZERO, 0.0).is_err());
}

#[test]
fn engine_exposes_force_fields() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.force_field_report()["fields"], 1);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_force_fields_change_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut enabled = ForceFieldRuntime::new(fields()).unwrap();
    let mut disabled = ForceFieldRuntime::new(vec![ParticleForceField::new(0, Vec3::ZERO, 0.0,
        1.0, ForceKind::Attract).unwrap_or_else(|_| ParticleForceField::new(0, Vec3::ZERO, 1.0, 0.0,
        ForceKind::Attract).unwrap())]).unwrap();
    enabled.step(Vec3::ZERO, 1.0 / 60.0).unwrap();
    disabled.step(Vec3::ZERO, 1.0 / 60.0).unwrap();
    let pixels = device.render_particle_forces(&enabled, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_particle_forces(&enabled, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_particle_forces(&disabled, 64, 48).unwrap();
    assert_ne!(pixels, different, "force fields must change particles");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "force-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("force-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "force-game".to_string() }
}
