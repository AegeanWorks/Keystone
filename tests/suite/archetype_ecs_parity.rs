//! Archetype/chunk ECS storage, change detection and parallel scheduling.

use keystone as k;
use k::archetype_ecs::{
    benchmark_archetype, parallel_map, ArchetypeBenchmark, ArchetypeWorld, ChunkScheduler,
};

fn world() -> ArchetypeWorld {
    let mut world = ArchetypeWorld::new();
    world.register("position", 3).unwrap();
    world.register("velocity", 3).unwrap();
    world.register("health", 1).unwrap();
    world
}

#[test]
fn archetypes_group_entities_by_component_set() {
    let mut world = world();
    let a = world.spawn(&["position"]).unwrap();
    let b = world.spawn(&["position"]).unwrap();
    let c = world.spawn(&["position", "velocity"]).unwrap();
    assert_eq!(world.archetype_count(), 2);
    assert_eq!(world.archetype_of(a), world.archetype_of(b));
    assert_ne!(world.archetype_of(a), world.archetype_of(c));
    assert_eq!(world.len(), 3);
    assert_eq!(world.report(), world.report());
    assert!(world.spawn(&["missing"]).is_err());
}

#[test]
fn component_values_and_change_ticks_are_deterministic() {
    let mut world = world();
    let e = world.spawn(&["position", "health"]).unwrap();
    world.set(e, "position", &[1.0, 2.0, 3.0]).unwrap();
    world.set(e, "health", &[10.0]).unwrap();
    assert_eq!(world.get(e, "position"), Some(&[1.0, 2.0, 3.0][..]));
    assert_eq!(world.get(e, "health"), Some(&[10.0][..]));
    let since = world.tick();
    assert!(world.modified_since("position", since).is_empty());
    world.set(e, "position", &[4.0, 5.0, 6.0]).unwrap();
    assert_eq!(world.modified_since("position", since), vec![e]);
    assert!(world.set(e, "position", &[0.0]).is_err());
}

#[test]
fn adding_and_removing_components_moves_archetypes() {
    let mut world = world();
    let e = world.spawn(&["position"]).unwrap();
    world.set(e, "position", &[7.0, 8.0, 9.0]).unwrap();
    let before = world.archetype_of(e);
    world.add_component(e, "velocity").unwrap();
    assert_ne!(world.archetype_of(e), before);
    assert_eq!(world.get(e, "position"), Some(&[7.0, 8.0, 9.0][..]));
    world.remove_component(e, "velocity").unwrap();
    assert_eq!(world.archetype_of(e), before);
    assert_eq!(world.get(e, "position"), Some(&[7.0, 8.0, 9.0][..]));
    assert!(world.add_component(e, "velocity").is_ok());
}

#[test]
fn parallel_chunk_partition_is_disjoint_and_complete() {
    let scheduler = ChunkScheduler::new(4);
    let batches = scheduler.partition(10);
    let mut flat: Vec<usize> = batches.iter().flatten().copied().collect();
    flat.sort_unstable();
    assert_eq!(flat, (0..10).collect::<Vec<_>>());
    assert_eq!(batches, ChunkScheduler::new(4).partition(10));
    let values: Vec<f64> = (0..100).map(|v| v as f64).collect();
    let serial: Vec<f64> = values.iter().map(|v| v * 2.0 + 1.0).collect();
    assert_eq!(parallel_map(&values, 4, |v| v * 2.0 + 1.0), serial);
}

#[test]
fn benchmark_reports_shape() {
    let benchmark = benchmark_archetype(256, 4);
    assert_eq!(benchmark.entities, 256);
    assert_eq!(benchmark.workers, 4);
    assert!(benchmark.median_ns > 0);
    assert_eq!(benchmark.report()["entities"], 256);
    assert_eq!(ArchetypeBenchmark::default().entities, 0);
}

#[test]
fn engine_runtime_mirrors_positions_into_archetypes() {
    let mut scene = k::scene::Scene::new("archetype");
    let mut node = k::scene::Node::new("cube");
    node.transform = k::scene::Transform::with_position(k::math3d::Vec3::new(3.0, 4.0, 5.0)).unwrap();
    scene.add(node).unwrap();
    let mut engine = k::engine::Engine::new(TestGame, Some(scene)).unwrap();
    assert!(engine.archetype_report()["entities"].as_u64().unwrap() >= 1);
    engine.tick(None).unwrap();
    assert!(engine.archetype_report()["chunks"].as_u64().unwrap() >= 1);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "test-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("test-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "test-game".to_string() }
}
