//! Deterministic fixed-step physics broadphase contracts.

use keystone as k;
use k::ecs::{Position, Schedule, SimulationStep, Velocity, World};
use k::math3d::Vec3;
use k::physics_world::{broadphase_pairs, Collider, Gravity, PhysicsBody, PhysicsReport, PhysicsSystem};
use k::physics_runtime::{benchmark_broadphase, brute_force_pairs};

fn world(count: usize) -> World {
    let mut world = World::new();
    world.insert_resource(Gravity::default());
    world.insert_resource(PhysicsReport::default());
    world.insert_resource(SimulationStep(1.0 / 60.0));
    for index in 0..count {
        let entity = world.spawn();
        let x = (index % 8) as f64 * 0.5;
        let y = (index / 8) as f64 * 0.5;
        world.insert(entity, Position(Vec3::new(x, y, 0.0)));
        world.insert(entity, Velocity(Vec3::ZERO));
        world.insert(entity, PhysicsBody::new(Collider::sphere(0.6).unwrap(), 1.0, 0.5).unwrap());
    }
    world
}

#[test]
fn grid_broadphase_matches_brute_force_pairs() {
    let world = world(24);
    let grid = broadphase_pairs(&world);
    assert_eq!(grid, brute_force_pairs(&world));
    assert!(!grid.is_empty());
    assert_eq!(grid, broadphase_pairs(&world));
}

#[test]
fn fixed_step_replay_is_deterministic() {
    let mut first = world(16);
    let mut replay = world(16);
    let mut schedule = Schedule::new();
    schedule.add(PhysicsSystem);
    for _ in 0..6 {
        schedule.run(&mut first);
        schedule.run(&mut replay);
    }
    let report = first.resource::<PhysicsReport>().unwrap().to_json();
    assert_eq!(report, replay.resource::<PhysicsReport>().unwrap().to_json());
    assert_eq!(report["steps"], 6);
    let positions: Vec<_> = first.query::<Position>().into_iter()
        .map(|(_, position)| (position.0.x, position.0.y, position.0.z)).collect();
    let expected: Vec<_> = replay.query::<Position>().into_iter()
        .map(|(_, position)| (position.0.x, position.0.y, position.0.z)).collect();
    assert_eq!(positions, expected);
}

#[test]
fn broadphase_benchmark_reports_pairs_and_timing() {
    let benchmark = benchmark_broadphase(200, 3);
    assert_eq!(benchmark.bodies, 200);
    assert!(benchmark.pairs > 0);
    assert!(benchmark.median_ns > 0);
    assert_eq!(benchmark.report()["bodies"], 200);
    assert!(benchmark.report()["equivalent"].as_bool().unwrap());
}

#[test]
fn engine_exposes_physics_report() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.physics_report()["steps"], 0);
    engine.tick(None).unwrap();
    assert!(engine.physics_report()["steps"].as_u64().unwrap() >= 1);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "physics-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("physics-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "physics-game".to_string() }
}

