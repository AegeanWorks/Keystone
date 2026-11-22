//! Failing-first contract tests for the authored content path.

use keystone::asset_server::{AssetServer, LoadState};
use keystone::content_pipeline::{load_sample_scene, SampleScene};
use std::path::Path;

fn scene_path() -> &'static str {
    concat!(env!("CARGO_MANIFEST_DIR"), "/assets/scenes/sample_scene.json")
}

#[test]
fn sample_scene_loads_with_materials_lods_and_animation() {
    let scene = load_sample_scene(Path::new(scene_path())).unwrap();
    assert_eq!(scene.name, "keystone-sample");
    assert!(scene.nodes.len() >= 3, "scene needs environment, character and prop nodes");
    assert!(scene.texture.is_some(), "scene must reference a texture asset");

    let character = scene.nodes.iter().find(|node| node.kind == "skinned").unwrap();
    assert!(!character.mesh.is_empty());
    assert!(character.animation_frames > 1);
    assert!(!character.joints.is_empty());

    let prop = scene.nodes.iter().find(|node| node.kind == "lod").unwrap();
    assert!(prop.levels.len() >= 2);
    assert!(prop.levels.iter().all(|level| level.triangles > 0));
}

#[test]
fn asset_server_resolves_scene_and_texture_from_disk() {
    let mut server: AssetServer<serde_json::Value> = AssetServer::new();
    let scene_handle = server.load(scene_path());
    assert_eq!(server.state(scene_handle.clone()), Some(LoadState::Queued));
    assert_eq!(server.update(|path| {
        let text = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str::<serde_json::Value>(&text)?)
    }), 1);
    assert_eq!(server.state(scene_handle.clone()), Some(LoadState::Ready));
    let value = server.get(scene_handle.clone()).unwrap();
    assert_eq!(value["name"], "keystone-sample");
}

#[test]
fn all_authored_meshes_load_through_asset_server() {
    use keystone::content_pipeline::load_content_assets;
    let scene = load_sample_scene(Path::new(scene_path())).unwrap();
    let content = load_content_assets(&scene).unwrap();
    assert_eq!(content.count(), 15, "the expanded LOD-streamed scene has 15 nodes");
    assert!(content.triangles >= 250, "real OBJ meshes must carry real geometry");
    let ids: Vec<&str> = content.nodes.iter().map(|node| node.id.as_str()).collect();
    assert_eq!(ids[..3], ["ground", "hero", "crate"]);
    assert!(ids.contains(&"rock_00") && ids.contains(&"rock_11"));
    assert_eq!(content.report()["nodes"], 15);
}

#[test]
fn content_scene_is_deterministic() {
    let first = load_sample_scene(Path::new(scene_path())).unwrap();
    let second = load_sample_scene(Path::new(scene_path())).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.to_json(), second.to_json());
    assert!(load_sample_scene(Path::new("missing.json")).is_err());
}

#[cfg(feature = "shader")]
#[test]
fn textured_pbr_shader_validates() {
    let library = keystone::shader_asset::builtin_library();
    let shader = library.get("pbr_textured").expect("textured PBR shader built in");
    let report = shader.validate().unwrap();
    assert_eq!(report.entry_points, 2);
}

// Silence unused import when the shader feature is off.
#[allow(dead_code)]
fn _uses_scene(_: &SampleScene) {}
