//! Binary FBX parity contracts against the glTF and ASCII importers.

use keystone as k;
use k::content_pipeline::import_production_asset;
use k::fbx_binary::{is_binary_fbx, parse_binary_fbx, write_binary_fbx};
use k::production_assets::{import_fbx_ascii, import_gltf_document};

const ASCII: &str = "Material: skin\n  base_color: 1.0 0.5 0.25\n  metallic: 0.25\n  roughness: 0.6\nDeformer: rig\n  joint: hip\n  joint: knee\nAnimation: walk\n  time: 0.0 xyz: 0.0 0.0 0.0\n  time: 1.0 xyz: 1.0 0.0 0.0\n";

fn gltf() -> serde_json::Value {
    serde_json::json!({
        "name": "hero",
        "materials": [{
            "name": "skin",
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 0.5, 0.25, 1.0],
                "metallicFactor": 0.25, "roughnessFactor": 0.6
            },
            "emissiveFactor": [0.0, 0.0, 0.0], "alphaMode": "OPAQUE", "doubleSided": false
        }],
        "skins": [{"name": "rig", "joints": ["hip", "knee"]}],
        "animations": [{
            "name": "walk", "channels": [{
                "sampler": {"input": [0.0, 1.0], "output": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]},
                "target": {"path": "translation"}
            }]
        }]
    })
}

#[test]
fn binary_fbx_round_trips_a_normalized_scene() {
    let source = import_fbx_ascii(ASCII).unwrap();
    let bytes = write_binary_fbx(&source).unwrap();
    assert!(is_binary_fbx(&bytes));
    let decoded = parse_binary_fbx(&bytes).unwrap();
    assert_eq!(decoded.report(), source.report());
    assert_eq!(decoded.materials[0].base_color, source.materials[0].base_color);
    assert_eq!(decoded.skins[0].joints, source.skins[0].joints);
    assert_eq!(decoded.animations[0].times, source.animations[0].times);
    assert_eq!(write_binary_fbx(&source).unwrap(), bytes);
}

#[test]
fn binary_fbx_matches_gltf_import_parity() {
    let gltf_scene = import_gltf_document(&gltf()).unwrap();
    let bytes = write_binary_fbx(&gltf_scene).unwrap();
    let from_binary = parse_binary_fbx(&bytes).unwrap();
    assert_eq!(from_binary.materials.len(), gltf_scene.materials.len());
    assert_eq!(from_binary.materials[0].metallic, gltf_scene.materials[0].metallic);
    assert_eq!(from_binary.skins[0].joints, gltf_scene.skins[0].joints);
    assert_eq!(from_binary.animations[0].values, gltf_scene.animations[0].values);
    assert_eq!(from_binary.dependencies, gltf_scene.dependencies);
    assert_eq!(from_binary.report(), gltf_scene.report());
}

#[test]
fn binary_fbx_rejects_corrupt_files() {
    assert!(!is_binary_fbx(b"not fbx"));
    assert!(parse_binary_fbx(b"not fbx").is_err());
    let bytes = write_binary_fbx(&import_fbx_ascii(ASCII).unwrap()).unwrap();
    assert!(parse_binary_fbx(&bytes[..bytes.len() - 10]).is_err());
}

#[test]
fn pipeline_detects_binary_fbx_by_magic() {
    let path = std::env::temp_dir().join(format!("keystone_binary_fbx_{}.fbx", std::process::id()));
    let source = import_fbx_ascii(ASCII).unwrap();
    std::fs::write(&path, write_binary_fbx(&source).unwrap()).unwrap();
    let imported = import_production_asset(&path).unwrap();
    assert_eq!(imported.report(), source.report());
    let _ = std::fs::remove_file(path);
}
