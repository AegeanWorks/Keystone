//! Deterministic status effect parity: settings, replay, engine exposure and stack policies.

use keystone as k;
use k::status_effects::{StackPolicy, StatusDefinition, StatusRuntime, StatusSettings};

fn settings() -> StatusSettings {
    StatusSettings::new(32, 64, 16).unwrap()
}

fn buff(policy: StackPolicy, id: &str, attribute: &str) -> StatusDefinition {
    StatusDefinition {
        id: id.to_string(),
        attribute: attribute.to_string(),
        magnitude: 2.0,
        duration: 1.0,
        period: 0.25,
        policy,
        max_stacks: 3,
    }
}

fn replay_runtime() -> StatusRuntime {
    let mut runtime = StatusRuntime::new(settings());
    runtime.define(buff(StackPolicy::Stack, "buff", "power")).unwrap();
    runtime.apply("buff", 1).unwrap();
    runtime.apply("buff", 1).unwrap();
    runtime
}

#[test]
fn settings_round_trip_and_definition_validation() {
    let settings = settings();
    let replay = StatusSettings::from_json(&settings.to_json()).unwrap();
    assert_eq!(replay, settings);
    assert_eq!(settings.report()["max_definitions"], 32);
    assert_eq!(settings.report()["max_instances"], 64);

    let mut runtime = StatusRuntime::new(settings);
    assert_eq!(runtime.report()["definitions"], 0);

    let mut negative = buff(StackPolicy::Stack, "drain", "power");
    negative.magnitude = -2.0;
    assert!(runtime.define(negative).is_err());
    runtime.define(buff(StackPolicy::Stack, "buff", "power")).unwrap();
    assert!(runtime.define(buff(StackPolicy::Stack, "buff", "power")).is_err());
}

#[test]
fn status_replays() {
    let mut first = replay_runtime();
    let mut second = replay_runtime();
    for _ in 0..5 {
        assert_eq!(first.step(0.1).unwrap(), second.step(0.1).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 5);
    assert!(!first.events().is_empty());
    assert_eq!(first.attributes()[&1]["power"], 4.0);
}

#[test]
fn engine_exposes_status_effects() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.status_report()["max_definitions"], 32);
}

#[test]
fn stack_policies_and_replay_are_stable() {
    let mut refresh = StatusRuntime::new(settings());
    refresh.define(buff(StackPolicy::Refresh, "buff", "power")).unwrap();
    refresh.apply("buff", 1).unwrap();
    refresh.apply("buff", 1).unwrap();

    let mut stack = StatusRuntime::new(settings());
    stack.define(buff(StackPolicy::Stack, "buff", "power")).unwrap();
    stack.apply("buff", 1).unwrap();
    stack.apply("buff", 1).unwrap();

    let mut independent = StatusRuntime::new(settings());
    independent.define(buff(StackPolicy::Independent, "buff", "power")).unwrap();
    independent.apply("buff", 1).unwrap();
    independent.apply("buff", 1).unwrap();

    // Refresh and Stack coalesce onto one instance (with different stack
    // counts); Independent keeps one instance per application, so its
    // instance count differs from both.
    let signature = |runtime: &StatusRuntime| (
        runtime.instances().len(),
        runtime.instances().iter().map(|inst| inst.stacks).collect::<Vec<_>>(),
    );
    assert_eq!(signature(&refresh), (1, vec![1]));
    assert_eq!(signature(&stack), (1, vec![2]));
    assert_eq!(signature(&independent), (2, vec![1, 1]));
    assert_ne!(signature(&refresh), signature(&stack));
    assert_ne!(signature(&refresh), signature(&independent));
    assert_ne!(signature(&stack), signature(&independent));
    assert_ne!(independent.instances().len(), refresh.instances().len());

    let mut forward = StatusRuntime::new(settings());
    forward.define(buff(StackPolicy::Stack, "a", "power")).unwrap();
    forward.define(buff(StackPolicy::Stack, "b", "armor")).unwrap();
    forward.apply("a", 7).unwrap();
    forward.apply("b", 7).unwrap();
    forward.step(0.1).unwrap();

    let mut reversed = StatusRuntime::new(settings());
    reversed.define(buff(StackPolicy::Stack, "b", "armor")).unwrap();
    reversed.define(buff(StackPolicy::Stack, "a", "power")).unwrap();
    reversed.apply("a", 7).unwrap();
    reversed.apply("b", 7).unwrap();
    reversed.step(0.1).unwrap();
    assert_eq!(reversed.attributes(), forward.attributes());
    assert_eq!(reversed.to_json(), forward.to_json());

    let mut expiring = StatusRuntime::new(settings());
    expiring.define(StatusDefinition {
        id: "flare".to_string(),
        attribute: "power".to_string(),
        magnitude: 1.0,
        duration: 0.2,
        period: 0.1,
        policy: StackPolicy::Independent,
        max_stacks: 1,
    }).unwrap();
    expiring.apply("flare", 3).unwrap();
    expiring.step(0.1).unwrap();
    expiring.step(0.1).unwrap();
    let expired = |runtime: &StatusRuntime| runtime.events().iter()
        .filter(|event| event.kind == "expired").count();
    assert_eq!(expired(&expiring), 1);
    assert!(expiring.instances().is_empty());
    assert!(expiring.attributes().get(&3).is_none());
    expiring.step(0.1).unwrap();
    assert_eq!(expired(&expiring), 1);

    let replay = StatusRuntime::from_json(&independent.to_json()).unwrap();
    assert_eq!(replay, independent);
    assert_eq!(replay.to_json(), independent.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "status-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("status-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "status-game".to_string() }
}
