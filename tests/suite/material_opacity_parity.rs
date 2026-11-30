//! Contract tests for authored material opacity and its persistence boundaries.

use keystone::analysis::report_schema; // aikit:allow-secret -- Rust module path, not a credential
use keystone::content::material_digest;
use keystone::geometry::Material;
use keystone::gltf::{load_gltf, GltfSource};
use keystone::material_graph::{MaterialGraph, MaterialGraphNode};
use keystone::material_library::{material_from_document, material_to_document, MaterialLibrary}; // aikit:allow-secret -- Rust module path, not a credential
use keystone::primitives;
use keystone::scene::{Node, Scene};
use serde_json::{json, Value};
use std::path::PathBuf;

fn glass_scene(opacity: f64) -> Scene {
    let material = Material::default().with_opacity(opacity).unwrap();
    let mut node = Node::new("glass").with_id("glass").unwrap();
    node.mesh = Some(primitives::cube_default());
    node.material = Some(material);
    let mut scene = Scene::new("opacity");
    scene.add(node).unwrap();
    scene
}

fn import_material(document: Value) -> keystone::Result<keystone::gltf::GltfImport> { // aikit:allow-secret -- Rust module path, not a credential
    load_gltf(&GltfSource {
        document,
        base_dir: PathBuf::new(),
        binary: None,
    })
}

#[test]
fn opacity_defaults_to_one_and_rejects_invalid_values() {
    assert_eq!(Material::default().opacity, 1.0);
    assert_eq!(Material::default().with_opacity(0.0).unwrap().opacity, 0.0);
    assert_eq!(Material::default().with_opacity(0.35).unwrap().opacity, 0.35);
    for invalid in [-0.01, 1.01, f64::NAN, f64::INFINITY] {
        let error = Material::default().with_opacity(invalid).unwrap_err();
        assert!(error.to_string().contains("opacity"), "{error}");
    }
}

#[test]
fn scene_json_round_trips_transparency_and_defaults_legacy_material_to_opaque() {
    let scene = glass_scene(0.4);
    let encoded = scene.to_json();
    assert_eq!(encoded["root"]["children"][0]["material_full"]["opacity"], 0.4);
    let decoded = Scene::from_json(&encoded).unwrap();
    assert_eq!(decoded.find("glass").unwrap().material.unwrap().opacity, 0.4);
    assert_eq!(decoded.to_json(), encoded);

    let mut legacy = encoded;
    legacy["root"]["children"][0]["material_full"]
        .as_object_mut().unwrap().remove("opacity");
    let decoded = Scene::from_json(&legacy).unwrap();
    assert_eq!(decoded.find("glass").unwrap().material.unwrap().opacity, 1.0);
}

#[test]
fn material_documents_preserve_opacity_without_changing_opaque_payloads() {
    let opaque = Material::default();
    let opaque_document = material_to_document("opaque", &opaque);
    assert!(opaque_document.get("opacity").is_none());
    assert_eq!(material_from_document(&opaque_document).unwrap(), opaque);

    let transparent = opaque.with_opacity(0.4).unwrap();
    let document = material_to_document("glass", &transparent);
    assert_eq!(document["opacity"], 0.4);
    assert_eq!(material_from_document(&document).unwrap(), transparent);
    assert!(material_from_document(&json!({
        "schema": 1, "color": [1.0, 1.0, 1.0], "opacity": 1.5
    })).is_err());
}

#[test]
fn opacity_changes_content_identity_but_keeps_the_default_digest_pin() {
    let opaque = Material::default();
    let transparent = opaque.with_opacity(0.4).unwrap();
    assert_ne!(material_digest(&opaque).unwrap(), material_digest(&transparent).unwrap());
    assert_eq!(
        material_digest(&opaque).unwrap(),
        "911f926b01c44f90775dca0a434c44be2e5212af7a01fc51ba22df17070b0fad"
    );
}

#[test]
fn material_library_and_report_schema_expose_opacity() {
    let directory = std::env::temp_dir().join(format!(
        "keystone_opacity_{}_{}", std::process::id(), line!()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let library = MaterialLibrary::new(&directory);
    let material = Material::default().with_opacity(0.25).unwrap();
    library.save("glass", &material).unwrap();
    assert_eq!(library.load("glass").unwrap(), material);
    assert_eq!(library.entry("glass").unwrap().describe()["opacity"], 0.25);
    std::fs::remove_dir_all(directory).unwrap();

    assert!(report_schema()["fields"]["material"]
        .as_array().unwrap().iter().any(|field| field == "opacity"));
}

#[test]
fn material_graph_evaluates_and_validates_opacity() {
    let mut output = MaterialGraphNode::new("out", "pbr").unwrap();
    output.params.insert("opacity".to_string(), json!(0.25));
    let graph = MaterialGraph::new(vec![output], "out").unwrap();
    assert_eq!(graph.evaluate(None).unwrap().opacity, 0.25);

    let mut invalid = MaterialGraphNode::new("out", "pbr").unwrap();
    invalid.params.insert("opacity".to_string(), json!(1.5));
    let graph = MaterialGraph::new(vec![invalid], "out").unwrap();
    assert!(graph.evaluate(None).is_err());
}

#[test]
fn gltf_import_honors_blend_opaque_and_mask_alpha_modes() {
    let blended = import_material(json!({
        "materials": [{
            "alphaMode": "BLEND",
            "pbrMetallicRoughness": {"baseColorFactor": [0.2, 0.4, 0.6, 0.25]}
        }]
    })).unwrap();
    assert_eq!(blended.materials[0].opacity, 0.25);

    let opaque = import_material(json!({
        "materials": [{
            "alphaMode": "OPAQUE",
            "pbrMetallicRoughness": {"baseColorFactor": [0.2, 0.4, 0.6, 0.25]}
        }]
    })).unwrap();
    assert_eq!(opaque.materials[0].opacity, 1.0);

    let cutout = import_material(json!({
        "materials": [{
            "alphaMode": "MASK",
            "alphaCutoff": 0.5,
            "pbrMetallicRoughness": {"baseColorFactor": [0.2, 0.4, 0.6, 0.2]}
        }]
    })).unwrap();
    assert_eq!(cutout.materials[0].opacity, 0.0);
    assert!(import_material(json!({
        "materials": [{"pbrMetallicRoughness": {"baseColorFactor": [1.0, 1.0, 1.0, 1.5]}}]
    })).is_err());
    assert!(import_material(json!({"materials": [{"alphaMode": "UNKNOWN"}]})).is_err());
}
