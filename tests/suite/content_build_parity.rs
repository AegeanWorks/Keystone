//! Deterministic production content cook pipeline contracts.

use keystone as k;
use k::asset_server::{LoadState, CookedServer};
use k::content_build::{
    bundle, cook, AssetKind, ContentManifest, CookJob, DependencyGraph,
};
use k::content_pipeline::cook_project_content;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("keystone_cook_{}_{}", label, std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn write(path: &PathBuf, bytes: &[u8]) {
    std::fs::write(path, bytes).unwrap();
}

fn jobs(dir: &PathBuf) -> Vec<CookJob> {
    vec![
        CookJob::new("mesh", AssetKind::Mesh, dir.join("mesh.obj"), "cooked/mesh.bin").unwrap(),
        CookJob::new("tex", AssetKind::Texture, dir.join("tex.png"), "cooked/tex.bin").unwrap(),
        CookJob::new("scene", AssetKind::Scene, dir.join("scene.json"), "cooked/scene.bin").unwrap(),
    ]
}

fn graph() -> DependencyGraph {
    let mut graph = DependencyGraph::new();
    for id in ["mesh", "tex", "scene"] { graph.add_job(id); }
    graph.add_dependency("scene", "mesh").unwrap();
    graph.add_dependency("scene", "tex").unwrap();
    graph
}

#[test]
fn dependency_graph_orders_and_detects_cycles() {
    let graph = graph();
    let order = graph.order().unwrap();
    assert_eq!(order.len(), 3);
    assert!(order.iter().position(|id| id == "mesh").unwrap()
        < order.iter().position(|id| id == "scene").unwrap());
    assert_eq!(order, graph.order().unwrap());
    assert_eq!(graph.report()["edges"], 2);
    let mut cyclic = DependencyGraph::new();
    cyclic.add_job("a"); cyclic.add_job("b");
    cyclic.add_dependency("a", "b").unwrap();
    cyclic.add_dependency("b", "a").unwrap();
    assert!(cyclic.order().is_err());
}

#[test]
fn cook_is_incremental_and_tracks_dependents() {
    let dir = temp_dir("incremental");
    let jobs = jobs(&dir);
    write(&dir.join("mesh.obj"), b"mesh-v1");
    write(&dir.join("tex.png"), b"tex-v1");
    write(&dir.join("scene.json"), b"scene-v1");
    let first = cook(&jobs, &graph(), None).unwrap();
    assert_eq!(first.rebuilt.len(), 3);
    assert!(first.skipped.is_empty());
    let second = cook(&jobs, &graph(), Some(&first.manifest)).unwrap();
    assert!(second.rebuilt.is_empty());
    assert_eq!(second.skipped.len(), 3);
    write(&dir.join("mesh.obj"), b"mesh-v2");
    let third = cook(&jobs, &graph(), Some(&second.manifest)).unwrap();
    assert!(third.rebuilt.contains(&"mesh".to_string()));
    assert!(third.rebuilt.contains(&"scene".to_string()));
    assert!(third.rebuilt.contains(&"tex".to_string()) == false);
    assert_eq!(first.report(), first.report());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn manifest_and_bundle_are_byte_deterministic() {
    let dir = temp_dir("bundle");
    let jobs = jobs(&dir);
    write(&dir.join("mesh.obj"), b"mesh");
    write(&dir.join("tex.png"), b"tex");
    write(&dir.join("scene.json"), b"scene");
    let report = cook(&jobs, &graph(), None).unwrap();
    let mut outputs = BTreeMap::new();
    for job in &jobs {
        outputs.insert(job.id.clone(), std::fs::read(&job.source).unwrap());
    }
    let first = bundle(&report, &outputs).unwrap();
    let second = bundle(&report, &outputs).unwrap();
    assert_eq!(first, second);
    assert!(first.len() > report.manifest.report().to_string().len());
    assert!(ContentManifest::new().report()["entries"].is_number());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn content_pipeline_writes_cooked_outputs() {
    let dir = temp_dir("pipeline");
    let out = dir.join("out");
    let jobs = jobs(&dir);
    write(&dir.join("mesh.obj"), b"mesh");
    write(&dir.join("tex.png"), b"tex");
    write(&dir.join("scene.json"), b"scene");
    let report = cook_project_content(&jobs, &graph(), None, &out).unwrap();
    assert_eq!(report.rebuilt.len(), 3);
    assert_eq!(std::fs::read(out.join("cooked/mesh.bin")).unwrap(), b"mesh");
    assert!(out.join("cooked/manifest.json").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn asset_server_resolves_cooked_assets() {
    let dir = temp_dir("server");
    write(&dir.join("one.bin"), b"one");
    write(&dir.join("two.bin"), b"two");
    let mut server = CookedServer::new();
    let a = server.load(dir.join("one.bin"));
    let b = server.load(dir.join("two.bin"));
    assert_eq!(server.state(a.clone()), Some(LoadState::Queued));
    assert_eq!(server.update_cooked(), 2);
    assert_eq!(server.state(a.clone()), Some(LoadState::Ready));
    assert_eq!(server.get(a).unwrap().bytes, b"one");
    assert!(!server.get(b).unwrap().digest.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn kinds_validate_from_strings() {
    for (text, kind) in [
        ("mesh", AssetKind::Mesh), ("texture", AssetKind::Texture),
        ("animation", AssetKind::Animation), ("scene", AssetKind::Scene),
    ] {
        assert_eq!(AssetKind::from_str(text).unwrap(), kind);
        assert_eq!(kind.as_str(), text);
    }
    assert!(AssetKind::from_str("other").is_err());
}
