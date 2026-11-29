//! Deterministic CPU quadric mesh-simplification contracts.

use keystone as k;
use k::mesh_simplify::{SimplifyRuntime, SimplifySettings, cube_mesh};

fn settings(target: usize) -> SimplifySettings {
    SimplifySettings::new(target, 8, 1e-9).unwrap()
}

#[test]
fn settings_round_trip_and_validation() {
    let original = SimplifySettings::new(8, 8, 1e-9).unwrap();
    assert_eq!(SimplifySettings::from_json(&original.to_json()).unwrap(), original);
    assert_eq!(original.report()["target_triangles"], 8);
    assert_eq!(original.report()["max_vertices"], 8);
    assert!(SimplifySettings::new(1, 8, 1e-9).is_err());
    // A target of 2 is still rejected when the vertex ceiling is invalid.
    assert!(SimplifySettings::new(2, 2, 1e-9).is_err());
    assert!(SimplifySettings::new(8, 8, f64::NAN).is_err());
}

#[test]
fn mesh_simplify_replays() {
    let mut first = SimplifyRuntime::new(settings(8), cube_mesh()).unwrap();
    let reloaded = SimplifySettings::from_json(&settings(8).to_json()).unwrap();
    let mut replay = SimplifyRuntime::new(reloaded, cube_mesh()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step().unwrap(), replay.step().unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.output().indices.len() / 3 <= 8);
    assert!(first.collapses() > 0);
    assert!(first.error().is_finite() && first.error() >= 0.0);
    let vertex_count = first.output().positions.len();
    assert!(first.output().indices.iter().all(|&index| index < vertex_count));
}

#[test]
fn engine_exposes_mesh_simplify() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.simplify_report()["source_triangles"], 12);
}

#[test]
fn simplification_is_canonical_and_monotone() {
    let source = cube_mesh();
    let triangles: Vec<[usize; 3]> = source.indices.chunks_exact(3)
        .map(|chunk| [chunk[0], chunk[1], chunk[2]])
        .collect();
    let mut permuted = Vec::new();
    for triangle in triangles.iter().rev() {
        permuted.extend_from_slice(triangle);
    }
    let reordered = k::mesh_simplify::TriangleMesh::new(
        source.positions.clone(), permuted,
    ).unwrap();

    let canonical = SimplifyRuntime::new(settings(8), source).unwrap();
    let shuffled = SimplifyRuntime::new(settings(8), reordered).unwrap();
    assert_eq!(canonical.output().to_json(), shuffled.output().to_json());

    let coarse = SimplifyRuntime::new(settings(10), cube_mesh()).unwrap();
    let fine = SimplifyRuntime::new(settings(8), cube_mesh()).unwrap();
    assert!(coarse.output().indices.len() > fine.output().indices.len());
    assert_eq!(SimplifyRuntime::from_json(&fine.to_json()).unwrap().to_json(), fine.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "mesh-simplify-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("mesh-simplify-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "mesh-simplify-game".to_string() }
}
