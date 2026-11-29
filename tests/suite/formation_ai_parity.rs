//! Failing-first contracts for deterministic CPU formation assignment.

use keystone as k;
use k::formation_ai::{FormationAgent, FormationRuntime, FormationSettings, FormationSlot};

fn settings() -> FormationSettings {
    FormationSettings::new(8, 8, 1.0, 0.0).unwrap()
}

fn pair() -> (FormationRuntime, FormationRuntime) {
    let mut first = FormationRuntime::new(settings());
    let mut replay = FormationRuntime::new(settings());
    for runtime in [&mut first, &mut replay] {
        runtime.add_slot(FormationSlot { id: 0, offset_x: 1.0, offset_z: 0.0 }).unwrap();
        runtime.add_slot(FormationSlot { id: 1, offset_x: -1.0, offset_z: 0.0 }).unwrap();
        runtime.set_agents(vec![
            FormationAgent { id: 1, x: 1.0, z: 0.0 },
            FormationAgent { id: 2, x: -1.0, z: 0.0 },
        ]).unwrap();
    }
    (first, replay)
}

#[test]
fn settings_round_trip_and_validation() {
    let config = settings();
    assert_eq!(FormationSettings::from_json(&config.to_json()).unwrap(), config);
    assert_eq!(config.report()["slot_capacity"], 8);
    assert!(FormationSettings::new(8, 8, 0.0, 0.0).is_err());
}

#[test]
fn formation_replays() {
    let (mut first, mut replay) = pair();
    for _ in 0..3 {
        let report = first.step(0.0, 0.0, 0.0).unwrap();
        assert_eq!(report, replay.step(0.0, 0.0, 0.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.assignments().len(), 2);
    assert_eq!(first.events(), replay.events());
    assert_eq!(first.events().len(), 2);
}

#[test]
fn engine_exposes_formation_ai() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.formation_report()["slot_capacity"], 8);
}

#[test]
fn heading_rotates_targets_and_ties_are_stable() {
    let heading = std::f64::consts::FRAC_PI_2;
    let mut forward = FormationRuntime::new(settings());
    let mut reversed = FormationRuntime::new(settings());
    for runtime in [&mut forward, &mut reversed] {
        runtime.add_slot(FormationSlot { id: 0, offset_x: 1.0, offset_z: 0.0 }).unwrap();
        runtime.add_slot(FormationSlot { id: 1, offset_x: -1.0, offset_z: 0.0 }).unwrap();
    }
    forward.set_agents(vec![
        FormationAgent { id: 1, x: 0.0, z: 1.0 },
        FormationAgent { id: 2, x: 0.0, z: -1.0 },
    ]).unwrap();
    reversed.set_agents(vec![
        FormationAgent { id: 2, x: 0.0, z: -1.0 },
        FormationAgent { id: 1, x: 0.0, z: 1.0 },
    ]).unwrap();

    forward.step(0.0, 0.0, heading).unwrap();
    reversed.step(0.0, 0.0, heading).unwrap();
    assert_eq!(forward.assignments(), reversed.assignments());
    assert_eq!(forward.assignments(), &[(1, 0), (2, 1)]);

    let replay = FormationRuntime::from_json(&forward.to_json()).unwrap();
    assert_eq!(replay.events(), forward.events());
    assert_eq!(replay.assignments(), forward.assignments());
    assert_eq!(replay.report(), forward.report());
    assert!(forward.events().iter().any(|event| event.agent == 1
        && event.target_x.abs() < 1e-12 && (event.target_z - 1.0).abs() < 1e-12));
    assert!(forward.events().iter().any(|event| event.agent == 2
        && event.target_x.abs() < 1e-12 && (event.target_z + 1.0).abs() < 1e-12));
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "formation-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("formation-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "formation-game".to_string() }
}
