//! Deterministic crafting parity: settings, replay, engine exposure and atomic queueing.

use keystone as k;
use k::crafting::{CraftRuntime, CraftSettings, Ingredient, Recipe};

fn settings() -> CraftSettings {
    CraftSettings::new(8, 8).unwrap()
}

fn wood_recipe(id: u32, output: &str, count: u32) -> Recipe {
    Recipe {
        id,
        inputs: vec![Ingredient { item: "wood".to_string(), count: 2 }],
        output: output.to_string(),
        output_count: count,
        duration_ticks: 1,
    }
}

fn replay_runtime() -> CraftRuntime {
    let mut runtime = CraftRuntime::new(settings());
    runtime.define_recipe(wood_recipe(1, "plank", 1)).unwrap();
    runtime.add_stock("wood".to_string(), 4).unwrap();
    runtime
}

#[test]
fn settings_serialize_and_validate() {
    let settings = settings();
    let replay = CraftSettings::from_json(&settings.to_json()).unwrap();
    assert_eq!(replay, settings);
    assert_eq!(settings.report()["queue_capacity"], 8);
    assert_eq!(settings.report()["max_recipes"], 8);
    assert!(CraftSettings::new(0, 8).is_err());
    assert!(CraftSettings::new(8, 0).is_err());
}

#[test]
fn crafting_replays() {
    let mut first = replay_runtime();
    let mut second = replay_runtime();
    for runtime in [&mut first, &mut second] {
        runtime.enqueue(1).unwrap();
        runtime.enqueue(1).unwrap();
    }
    for _ in 0..3 {
        assert_eq!(first.step().unwrap(), second.step().unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert!(!first.jobs().is_empty());
}

#[test]
fn engine_exposes_crafting() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.crafting_report()["queue_capacity"], 8);
}

#[test]
fn atomic_consumption_and_fifo() {
    let mut runtime = CraftRuntime::new(settings());
    runtime.define_recipe(wood_recipe(1, "plank", 1)).unwrap();
    runtime.define_recipe(wood_recipe(2, "stick", 2)).unwrap();
    runtime.add_stock("wood".to_string(), 2).unwrap();
    runtime.enqueue(1).unwrap();
    runtime.enqueue(2).unwrap();

    runtime.step().unwrap();
    let stock_before = runtime.to_json()["stock"].clone();
    let queue_before = runtime.to_json()["queue"].clone();
    runtime.step().unwrap();
    assert_eq!(runtime.to_json()["stock"], stock_before);
    assert_eq!(runtime.to_json()["queue"], queue_before);
    assert_eq!(runtime.jobs().len(), 1);

    runtime.add_stock("wood".to_string(), 2).unwrap();
    runtime.step().unwrap();
    assert_eq!(runtime.jobs().len(), 2);
    assert_eq!(runtime.jobs()[0].recipe_id, 1);
    assert_eq!(runtime.jobs()[1].recipe_id, 2);
    assert_eq!(runtime.jobs()[0].output, "plank");
    assert_eq!(runtime.jobs()[1].output, "stick");
    assert!(runtime.queue().is_empty());

    let replay = CraftRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.stock(), runtime.stock());
    assert_eq!(replay.queue(), runtime.queue());
    assert_eq!(replay.jobs(), runtime.jobs());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "crafting-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("crafting-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "crafting-game".to_string() }
}
