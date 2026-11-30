//! Deterministic ambient audio zone blending parity contracts.

use keystone as k;
use k::ambient_audio::{AmbientRuntime, AmbientSettings, AmbientZone};

fn settings() -> AmbientSettings {
    AmbientSettings::new(16, 0.5).unwrap()
}

fn zone(id: u32, volume: f64) -> AmbientZone {
    AmbientZone {
        id,
        name: format!("zone-{}", id),
        min_x: 0.0,
        min_y: 0.0,
        max_x: 10.0,
        max_y: 10.0,
        volume,
    }
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(AmbientSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["max_zones"], 16);
    assert_eq!(s.report()["blend"], 0.5);
    assert!(AmbientSettings::new(0, 0.5).is_err());
    assert!(AmbientSettings::new(16, -0.1).is_err());
    assert!(AmbientSettings::new(16, 1.1).is_err());
    assert!(AmbientSettings::new(16, f64::NAN).is_err());
}

#[test]
fn ambient_blending_replays() {
    let mut first = AmbientRuntime::new(settings()).unwrap();
    let mut replay = AmbientRuntime::new(settings()).unwrap();
    for runtime in [&mut first, &mut replay] {
        runtime.add_zone(zone(1, 0.3)).unwrap();
        runtime.add_zone(zone(2, 0.8)).unwrap();
    }
    let path = [(1.0, 1.0), (5.0, 5.0), (20.0, 20.0)];
    for &(x, y) in &path {
        assert_eq!(first.sample(x, y).unwrap(), replay.sample(x, y).unwrap());
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.report()["schema"], 1);
    assert_eq!(first.report()["zones"], 2);
    assert_eq!(first.report()["tick"], 3);
    assert!(first.sample(f64::INFINITY, 0.0).is_err());
    assert!(first.step(0.0).is_err());
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_ambient_audio() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.ambient_report()["max_zones"], 16);
}

#[test]
fn loudest_zone_wins_and_json_replay_continues() {
    let mut runtime = AmbientRuntime::new(
        AmbientSettings::new(16, 0.25).unwrap(),
    ).unwrap();
    runtime.add_zone(zone(7, 0.2)).unwrap();
    runtime.add_zone(zone(3, 0.9)).unwrap();
    let first = runtime.sample(4.0, 4.0).unwrap();
    assert_eq!(first.zone, Some(3));
    assert!((first.volume - 0.225).abs() < 1e-12);

    // Repeated samples converge toward the zone volume without overshoot.
    let second = runtime.sample(4.0, 4.0).unwrap();
    assert!(second.volume >= first.volume && second.volume <= 0.9);
    assert_eq!(second.zone, Some(3));

    let mut replay = AmbientRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(runtime.mix(), replay.mix());
    for _ in 0..16 {
        assert_eq!(
            runtime.sample(4.0, 4.0).unwrap(),
            replay.sample(4.0, 4.0).unwrap(),
        );
        assert_eq!(
            runtime.step(1.0 / 60.0).unwrap(),
            replay.step(1.0 / 60.0).unwrap(),
        );
    }
    assert!(runtime.mix().volume > second.volume);
    assert!(runtime.mix().volume <= 0.9);
    assert_eq!(runtime.report(), replay.report());
    assert_eq!(runtime.to_json(), replay.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "ambient-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("ambient-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "ambient-game".to_string() }
}
