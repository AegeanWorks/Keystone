//! World partition and dependency-aware streaming contracts.

use keystone as k;
use k::math3d::Vec3;
use k::scene::{Node, Scene, Transform};
use k::world_streaming::{
    benchmark_world_stream, WorldPartition, WorldStreamPolicy, WorldStreamer,
};

fn scene() -> Scene {
    let mut scene = Scene::new("world");
    for (name, x) in [("near-a", 1.0), ("near-b", 2.0), ("far", 100.0)] {
        let mut node = Node::new(name).with_id(name).unwrap();
        node.transform = Transform::with_position(Vec3::new(x, 0.0, 0.0)).unwrap();
        scene.add(node).unwrap();
    }
    scene
}

fn partition() -> WorldPartition {
    WorldPartition::from_scene(&scene(), 10.0).unwrap()
}

#[test]
fn spatial_partition_is_deterministic_and_bounded() {
    let p = partition();
    assert_eq!(p.report()["cells"].as_u64().unwrap(), 2);
    assert_eq!(p, partition());
    assert_eq!(p.report()["cells"], 2);
    let near = p.cells_in_range(Vec3::ZERO, 15.0);
    assert_eq!(near.len(), 1);
    assert!(p.cells_in_range(Vec3::ZERO, 0.0).is_empty());
    assert!(WorldPartition::from_scene(&scene(), 0.0).is_err());
}

#[test]
fn streamer_respects_focus_and_budget() {
    let mut streamer = WorldStreamer::new(partition());
    let policy = WorldStreamPolicy::new(2, 1000);
    let report = streamer.update(Vec3::ZERO, &policy).unwrap();
    assert_eq!(report["resident"].as_array().unwrap().len(), 2);
    let again = streamer.update(Vec3::ZERO, &policy).unwrap();
    assert_eq!(report["resident"], again["resident"]);
    assert_eq!(report["evicted"], again["evicted"]);
    assert_eq!(report["budget"], 2);
    let tight = WorldStreamPolicy::new(1, 1000);
    let next = streamer.update(Vec3::ZERO, &tight).unwrap();
    assert_eq!(next["resident"].as_array().unwrap().len(), 1);
    assert!(!next["evicted"].as_array().unwrap().is_empty());
}

#[test]
fn dependencies_are_admitted_before_dependents() {
    let partition = partition();
    let assets = partition.cell_ids();
    let deps = vec![(assets[1].clone(), assets[0].clone())];
    let mut streamer = WorldStreamer::new_with_dependencies(partition.clone(), deps).unwrap();
    let report = streamer.update(Vec3::ZERO, &WorldStreamPolicy::new(2, 1000)).unwrap();
    let resident = report["resident"].as_array().unwrap();
    assert!(resident.contains(&serde_json::json!(assets[0])));
    assert!(partition.report()["cells"].as_u64().unwrap() >= 2);
    assert!(WorldStreamer::new_with_dependencies(partition, vec![("missing".to_string(),
        "absent".to_string())]).is_err());
}

#[test]
fn world_benchmark_reports_throughput() {
    let benchmark = benchmark_world_stream(8, 64, 3);
    assert_eq!(benchmark.cells, 8);
    assert_eq!(benchmark.assets, 64);
    assert!(benchmark.median_ns > 0);
    assert!(benchmark.throughput_per_sec > 0.0);
    assert_eq!(benchmark.report()["cells"], 8);
}

#[test]
fn engine_runtime_exposes_world_streaming() {
    let mut engine = k::engine::Engine::new(TestGame, Some(scene())).unwrap();
    assert!(engine.world_stream_report()["cells"].as_u64().unwrap() >= 1);
    engine.tick(None).unwrap();
    assert!(engine.world_stream_report()["updates"].as_u64().unwrap() >= 1);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_streaming_throughput_benchmark() {
    let _device = k::gpu_device::WgpuDevice::new();
    let benchmark = benchmark_world_stream(16, 256, 8);
    println!("WORLD_STREAM {:.0} assets/sec", benchmark.throughput_per_sec);
    assert!(benchmark.throughput_per_sec > 0.0);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "world-game" }
    fn build_scene(&self) -> k::error::Result<Scene> { Ok(scene()) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "world-game".to_string() }
}
