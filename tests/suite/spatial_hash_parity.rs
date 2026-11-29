//! Deterministic 2D spatial hash grid contracts.

use keystone as k;
use k::spatial_hash::{SpatialEntry, SpatialRuntime, SpatialSettings};

fn settings() -> SpatialSettings { SpatialSettings::new(1.0, 64, 32).unwrap() }

fn entries() -> Vec<SpatialEntry> {
    vec![
        SpatialEntry { id: 7, x: 0.5, y: 0.5 },
        SpatialEntry { id: 2, x: 0.6, y: -0.4 },
        SpatialEntry { id: 3, x: 1.0, y: 0.0 },
        SpatialEntry { id: 9, x: 20.0, y: 20.0 },
    ]
}

#[test]
fn settings_round_trip_and_validation() {
    let settings = settings();
    assert_eq!(SpatialSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert_eq!(settings.report()["cell_size"], 1.0);
    assert_eq!(settings.report()["max_entries"], 64);
    assert!(SpatialSettings::new(0.0, 64, 32).is_err());
    assert!(SpatialSettings::new(f64::NAN, 64, 32).is_err());
    assert!(SpatialSettings::new(1.0, 0, 32).is_err());
    assert!(SpatialSettings::new(1.0, 64, 0).is_err());
}

#[test]
fn parallel_runtimes_match_after_steps() {
    let mut first = SpatialRuntime::new(settings()).unwrap();
    let mut second = SpatialRuntime::new(settings()).unwrap();
    for entry in entries() {
        first.insert(entry.clone()).unwrap();
        second.insert(entry).unwrap();
    }
    assert_eq!(first.query(0.0, 0.0, 1.0).unwrap(), second.query(0.0, 0.0, 1.0).unwrap());
    for dt in [0.25, 0.5, 1.0] {
        assert_eq!(first.step(dt).unwrap(), second.step(dt).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_spatial_hash() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.spatial_report()["max_entries"], 64);
}

#[test]
fn query_is_local_order_independent_and_replayable() {
    let mut first = SpatialRuntime::new(settings()).unwrap();
    for entry in entries() {
        first.insert(entry).unwrap();
    }
    let local = first.query(0.0, 0.0, 1.0).unwrap();
    assert_eq!(local, vec![2, 3, 7]);
    assert!(!local.contains(&9));

    let mut reversed = SpatialRuntime::new(settings()).unwrap();
    for entry in entries().into_iter().rev() {
        reversed.insert(entry).unwrap();
    }
    assert_eq!(reversed.query(0.0, 0.0, 1.0).unwrap(), local);
    assert_eq!(reversed.buckets(), first.buckets());

    let replay = SpatialRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(replay.query(0.0, 0.0, 1.0).unwrap(), local);
    assert_eq!(replay.to_json(), first.to_json());
    assert_eq!(replay.report(), first.report());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "spatial-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("spatial-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "spatial-game".to_string() }
}
