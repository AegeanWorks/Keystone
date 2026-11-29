//! Deterministic Voronoi destruction contracts.

use keystone as k;
use k::destruction::{DestructionRuntime, DestructionSettings};

fn settings() -> DestructionSettings {
    DestructionSettings::new(8.0, 6.0, 12, 17, 0.98, 0.4, 9.81).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let settings = settings();
    assert_eq!(DestructionSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert_eq!(settings.report()["cells"], 12);
    assert!(DestructionSettings::new(8.0, 6.0, 1, 17, 0.98, 0.4, 9.81).is_err());
    assert!(DestructionSettings::new(8.0, 6.0, 12, 17, 0.98, 1.5, 9.81).is_err());
}

#[test]
fn destruction_replays() {
    let mut first = DestructionRuntime::new(settings()).unwrap();
    let mut replay = DestructionRuntime::from_json(&first.to_json()).unwrap();
    let initial = DestructionRuntime::new(settings()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0, 2.0).unwrap(), replay.step(1.0 / 60.0, 2.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.cells().len(), 12);

    let area_sum: f64 = first.cells().iter().map(|cell| cell.area).sum();
    assert!((area_sum - 48.0).abs() < 1e-6);
    assert!((first.report()["area_sum"].as_f64().unwrap() - 48.0).abs() < 1e-6);

    let other = DestructionRuntime::new(
        DestructionSettings::new(8.0, 6.0, 12, 18, 0.98, 0.4, 9.81).unwrap(),
    ).unwrap();
    let centroids = |runtime: &DestructionRuntime| -> Vec<(f64, f64)> {
        runtime.cells().iter().map(|cell| (cell.cx, cell.cy)).collect()
    };
    assert_ne!(centroids(&other), centroids(&initial), "seed must change the partition");
    assert!(first.step(0.0, 1.0).is_err());
}

#[test]
fn engine_exposes_destruction() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.destruction_report()["cells"], 12);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_destruction_impulse_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut a = DestructionRuntime::new(settings()).unwrap();
    let mut b = DestructionRuntime::new(settings()).unwrap();
    for _ in 0..3 {
        a.step(1.0 / 60.0, 2.0).unwrap();
        b.step(1.0 / 60.0, 8.0).unwrap();
    }
    let pixels = device.render_destruction(&a, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_destruction(&a, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
    assert_ne!(pixels, device.render_destruction(&b, 64, 48).unwrap());
}


#[test]
fn destruction_handles_extreme_impulse() {
    let mut runtime = DestructionRuntime::new(DestructionSettings::new(8.0, 6.0, 12, 17, 0.98, 0.0, 9.81).unwrap()).unwrap();
    runtime.step(1.0 / 60.0, 1.5e308).unwrap();
    runtime.step(1.0 / 60.0, 0.0).unwrap();
    assert!(runtime.cells().iter().all(|cell| cell.cx.is_finite() && cell.cy.is_finite()
        && cell.vx.is_finite() && cell.vy.is_finite()));
}

#[test]
fn destruction_small_plate_partitions_exactly() {
    let runtime = DestructionRuntime::new(DestructionSettings::new(1e-6, 1e-6, 12, 17, 0.98, 0.4, 9.81).unwrap()).unwrap();
    let sum = runtime.cells().iter().map(|cell| cell.area).sum::<f64>();
    assert!((sum - 1e-12).abs() < 1e-18, "area sum {sum} should equal plate area");
}
struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "destruction-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("destruction-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "destruction-game".to_string() }
}
