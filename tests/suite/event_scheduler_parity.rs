//! Deterministic scheduled event clock parity contracts.

use keystone as k;
use k::event_scheduler::{SchedulerRuntime, SchedulerSettings};

#[test]
fn settings_round_trip() {
    let settings = SchedulerSettings::new(64, 128).unwrap();
    assert_eq!(settings.report()["max_pending"], 64);
    assert_eq!(settings.report()["max_fired"], 128);
    assert_eq!(SchedulerSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(SchedulerSettings::new(0, 1).is_err());
    assert!(SchedulerSettings::new(1, 0).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = SchedulerRuntime::new(SchedulerSettings::new(8, 16).unwrap());
    let mut second = SchedulerRuntime::new(SchedulerSettings::new(8, 16).unwrap());
    for runtime in [&mut first, &mut second] {
        runtime.schedule(2, "later".into(), "x".into()).unwrap();
        runtime.schedule(0, "now".into(), "y".into()).unwrap();
        runtime.schedule(1, "soon".into(), "z".into()).unwrap();
        for _ in 0..3 {
            runtime.step(0.5).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["now"], 3);
}

#[test]
fn engine_exposes_event_scheduler() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.scheduler_report()["max_pending"], 64);
    engine.tick(None).unwrap();
    assert_eq!(engine.scheduler_report()["max_pending"], 64);
}

#[test]
fn order_stability_cancel_and_json_replay() {
    let mut runtime = SchedulerRuntime::new(SchedulerSettings::new(8, 8).unwrap());
    // Schedule in reverse tick order, including two events on the same tick
    // whose ids are deliberately opposite to their kinds.
    let later = runtime.schedule(2, "c".into(), "3".into()).unwrap();
    let soon = runtime.schedule(1, "b".into(), "2".into()).unwrap();
    let early = runtime.schedule(1, "a".into(), "1".into()).unwrap();
    let doomed = runtime.schedule(0, "x".into(), "0".into()).unwrap();
    assert_eq!((later, soon, early, doomed), (0, 1, 2, 3));
    assert!(runtime.cancel(doomed).unwrap());
    assert!(!runtime.cancel(doomed).unwrap());
    assert_eq!(runtime.pending().len(), 3);
    for _ in 0..3 {
        runtime.step(1.0).unwrap();
    }
    let fired: Vec<&str> = runtime.fired().iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(fired, vec!["b", "a", "c"]);
    assert!(runtime.pending().is_empty());
    let replay = SchedulerRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.fired(), runtime.fired());
    assert_eq!(replay.to_json(), runtime.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "scheduler-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("scheduler-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "scheduler-game".to_string() }
}
