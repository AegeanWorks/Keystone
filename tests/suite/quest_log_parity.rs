//! Deterministic quest-log parity: settings, replay, engine exposure and stable flow.

use keystone as k;
use k::quest_log::{Quest, QuestObjective, QuestRuntime, QuestSettings, QuestState};

fn settings() -> QuestSettings {
    QuestSettings::new(32, 64).unwrap()
}

fn kill_quest(id: &str) -> Quest {
    Quest {
        id: id.to_string(),
        name: "Hunt".to_string(),
        objectives: vec![QuestObjective {
            id: "kills".to_string(),
            counter: "kills".to_string(),
            target: 2,
        }],
        state: QuestState::Inactive,
    }
}

#[test]
fn settings_round_trip() {
    let settings = settings();
    assert_eq!(QuestSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert_eq!(settings.report()["max_quests"], 32);
    assert_eq!(settings.report()["max_events"], 64);
    assert!(QuestSettings::new(0, 64).is_err());
    assert!(QuestSettings::new(32, 0).is_err());
}

#[test]
fn quest_replays() {
    let mut first = QuestRuntime::new(settings());
    let mut second = QuestRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.add_quest(kill_quest("q1")).unwrap();
        runtime.start("q1").unwrap();
        runtime.progress("kills", 2).unwrap();
    }
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.quests()["q1"].state, QuestState::Completed);
    assert_eq!(first.events().len(), 2);
    assert!(first.events().iter().any(|event| event.kind == "started"));
    assert!(first.events().iter().any(|event| event.kind == "completed"));
}

#[test]
fn engine_exposes_quest_log() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.quest_report()["max_quests"], 32);
}

#[test]
fn quest_flow_is_stable() {
    let mut forward = QuestRuntime::new(settings());
    let mut reversed = QuestRuntime::new(settings());
    forward.add_quest(kill_quest("quest-a")).unwrap();
    forward.add_quest(kill_quest("quest-b")).unwrap();
    reversed.add_quest(kill_quest("quest-b")).unwrap();
    reversed.add_quest(kill_quest("quest-a")).unwrap();
    for runtime in [&mut forward, &mut reversed] {
        runtime.start("quest-a").unwrap();
        runtime.start("quest-b").unwrap();
        runtime.progress("kills", 2).unwrap();
    }
    assert_eq!(forward.quests(), reversed.quests());
    assert_eq!(forward.events(), reversed.events());
    assert_eq!(forward.report(), reversed.report());

    // Replayed progress must not emit a second completion for either quest.
    forward.progress("kills", 2).unwrap();
    assert_eq!(forward.events().iter().filter(|event| event.kind == "completed").count(), 2);
    assert!(forward.fail("quest-a").is_err());
    let replay = QuestRuntime::from_json(&forward.to_json()).unwrap();
    assert_eq!(replay.to_json(), forward.to_json());
    assert_eq!(replay.events(), forward.events());
    assert_eq!(replay.report(), forward.report());

    // A failed quest is terminal and recorded once.
    let mut failing = QuestRuntime::new(settings());
    failing.add_quest(kill_quest("quest-c")).unwrap();
    failing.start("quest-c").unwrap();
    failing.fail("quest-c").unwrap();
    assert_eq!(failing.quests()["quest-c"].state, QuestState::Failed);
    assert_eq!(failing.events().len(), 2);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "quest-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("quest-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "quest-game".to_string() }
}
