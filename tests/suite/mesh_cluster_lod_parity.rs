//! GPU-driven mesh cluster LOD contracts.

use keystone as k;
use k::math3d::Vec3;
use k::mesh_cluster_lod::{ClusterLodGroup, MeshCluster, MeshClusterRuntime};

fn clusters() -> Vec<MeshCluster> {
    vec![
        MeshCluster::new(0, Vec3::ZERO, 1.0, 128, 0.01).unwrap(),
        MeshCluster::new(1, Vec3::new(10.0, 0.0, 0.0), 1.0, 128, 0.02).unwrap(),
        MeshCluster::new(2, Vec3::new(40.0, 0.0, 0.0), 1.0, 128, 0.04).unwrap(),
    ]
}

#[test]
fn groups_serialize_and_validate() {
    let group = ClusterLodGroup::new("mesh", clusters()).unwrap();
    assert_eq!(ClusterLodGroup::from_json(&group.to_json()).unwrap(), group);
    assert_eq!(group.report()["clusters"], 3);
    assert!(MeshCluster::new(9, Vec3::ZERO, 0.0, 10, 0.01).is_err());
    assert!(ClusterLodGroup::new("bad", vec![]).is_err());
}

#[test]
fn cluster_selection_replays() {
    let mut first = MeshClusterRuntime::new(clusters()).unwrap();
    let mut replay = MeshClusterRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(Vec3::ZERO, 1.0 / 60.0).unwrap(), replay.step(Vec3::ZERO, 1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.levels().len(), 3);
    let near_levels = first.report()["levels"].clone();
    let far = first.step(Vec3::new(100.0, 0.0, 0.0), 1.0 / 60.0).unwrap();
    assert_ne!(far["levels"], near_levels);
    assert!(first.step(Vec3::ZERO, 0.0).is_err());
}

#[test]
fn engine_exposes_cluster_lod() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.mesh_cluster_report()["clusters"], 3);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_cluster_lod_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut runtime = MeshClusterRuntime::new(clusters()).unwrap();
    runtime.step(Vec3::ZERO, 1.0 / 60.0).unwrap();
    let pixels = device.render_mesh_clusters(&runtime, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_mesh_clusters(&runtime, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    runtime.step(Vec3::new(100.0, 0.0, 0.0), 1.0 / 60.0).unwrap();
    let different = device.render_mesh_clusters(&runtime, 64, 48).unwrap();
    assert_ne!(pixels, different, "camera position must change cluster LOD pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "cluster-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("cluster-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "cluster-game".to_string() }
}
