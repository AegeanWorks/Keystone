//! Deterministic hitstop parity contracts.

use keystone as k;
use k::hitstop::{HitstopRuntime, HitstopSettings};

#[test]
fn settings_round_trip() {
    let settings = HitstopSettings::new(16, 30, 0.1).unwrap();
    assert_eq!(settings.report()["max_events"], 16);
    assert_eq!(settings.report()["max_frames"], 30);
    assert_eq!(settings.report()["timescale"], 0.1);
    assert_eq!(HitstopSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(HitstopSettings::new(16, 30, 1.5).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = HitstopRuntime::new(HitstopSettings::new(16, 30, 0.1).unwrap());
    let mut second = HitstopRuntime::new(HitstopSettings::new(16, 30, 0.1).unwrap());
    for runtime in [&mut first, &mut second] {
        assert!(runtime.request(0.75, 6).unwrap());
        for _ in 0..3 {
            runtime.step(0.5).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_hitstop() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.hitstop_report()["max_events"], 16);
    engine.tick(None).unwrap();
    assert_eq!(engine.hitstop_report()["max_events"], 16);
}

#[test]
fn scale_expiry_and_json_replay() {
    let mut runtime = HitstopRuntime::new(HitstopSettings::new(8, 2, 0.1).unwrap());
    assert_eq!(runtime.scale(), 1.0);
    assert!(runtime.request(0.5, 5).unwrap());
    assert_eq!(runtime.remaining(), 2);
    assert_eq!(runtime.scale(), 0.1);
    assert!(!runtime.request(0.9, 1).unwrap());
    assert_eq!(runtime.scale(), 0.1);
    runtime.step(0.016).unwrap();
    assert_eq!(runtime.scale(), 0.1);
    runtime.step(0.016).unwrap();
    assert!(!runtime.active());
    assert_eq!(runtime.scale(), 1.0);
    assert!(runtime.request(0.4, 1).unwrap());
    runtime.step(0.016).unwrap();
    let replay = HitstopRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.events(), runtime.events());
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.scale(), runtime.scale());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "hitstop-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("hitstop-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "hitstop-game".to_string() }
}
