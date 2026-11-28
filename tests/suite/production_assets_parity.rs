//! Production asset importer and dependency-streaming contracts.

use keystone as k;
use k::asset_server::{LoadState, ImportedServer};
use k::content_pipeline::import_production_asset;
use k::production_assets::{
    benchmark_import, dependency_stream, import_fbx_ascii, import_gltf_document, ImportedScene,
};

fn gltf() -> serde_json::Value {
    serde_json::json!({
        "name": "hero",
        "materials": [{
            "name": "skin",
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 0.5, 0.25, 1.0],
                "metallicFactor": 0.25, "roughnessFactor": 0.6
            },
            "emissiveFactor": [0.0, 0.0, 0.0],
            "alphaMode": "OPAQUE", "doubleSided": true
        }],
        "skins": [{"name": "rig", "joints": ["hip", "knee"]}],
        "animations": [{
            "name": "walk",
            "channels": [{
                "sampler": {"input": [0.0, 1.0], "output": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]},
                "target": {"path": "translation"}
            }]
        }]
    })
}

fn fbx() -> &'static str {
    "Material: skin\n  base_color: 1.0 0.5 0.25\n  metallic: 0.25\nDeformer: rig\n  joint: hip\n  joint: knee\nAnimation: walk\n  time: 0.0 xyz: 0.0 0.0 0.0\n  time: 1.0 xyz: 1.0 0.0 0.0\n"
}

#[test]
fn gltf_document_imports_materials_skins_and_animations() {
    let scene = import_gltf_document(&gltf()).unwrap();
    assert_eq!(scene.name, "hero");
    assert_eq!(scene.materials.len(), 1);
    assert_eq!(scene.materials[0].base_color, [1.0, 0.5, 0.25]);
    assert_eq!(scene.materials[0].metallic, 0.25);
    assert!(scene.materials[0].double_sided);
    assert_eq!(scene.skins[0].joints, vec!["hip", "knee"]);
    assert_eq!(scene.animations[0].times, vec![0.0, 1.0]);
    assert!(scene.dependencies.contains(&"rig".to_string()));
    assert_eq!(scene.report(), import_gltf_document(&gltf()).unwrap().report());
    assert!(import_gltf_document(&serde_json::json!({})).is_err());
}

#[test]
fn fbx_ascii_imports_the_same_normalized_scene() {
    let scene = import_fbx_ascii(fbx()).unwrap();
    assert_eq!(scene.materials[0].name, "skin");
    assert_eq!(scene.skins[0].joints, vec!["hip", "knee"]);
    assert_eq!(scene.animations[0].name, "walk");
    assert_eq!(scene.report(), import_fbx_ascii(fbx()).unwrap().report());
    assert!(import_fbx_ascii("unknown: line\n").is_ok());
}

#[test]
fn dependency_stream_respects_budget_and_is_stable() {
    let scene = import_gltf_document(&gltf()).unwrap();
    let plan = dependency_stream(&scene, 2).unwrap();
    assert_eq!(plan.resident.len(), 2);
    assert_eq!(plan.resident, vec!["hip", "knee"]);
    assert!(!plan.evicted.is_empty());
    assert_eq!(plan, dependency_stream(&scene, 2).unwrap());
    assert_eq!(plan.report()["budget"], 2);
    assert!(dependency_stream(&scene, 0).is_err());
}

#[test]
fn import_benchmark_reports_shape_and_label() {
    let scene = import_gltf_document(&gltf()).unwrap();
    let benchmark = benchmark_import(&scene, 3).unwrap();
    assert_eq!(benchmark.repeats, 3);
    assert_eq!(benchmark.label, "hero");
    assert!(benchmark.median_ns > 0);
    assert_eq!(benchmark.report()["label"], "hero");
    assert!(benchmark_import(&scene, 0).is_err());
}

#[test]
fn content_pipeline_and_server_wire_imported_assets() {
    let mut path = std::env::temp_dir();
    path.push(format!("keystone_import_{}.json", std::process::id()));
    std::fs::write(&path, gltf().to_string()).unwrap();
    let scene = import_production_asset(&path).unwrap();
    assert_eq!(scene.name, "hero");
    let _ = std::fs::remove_file(path);
    let mut server = ImportedServer::new();
    let handle = server.load("inline");
    assert_eq!(server.state(handle.clone()), Some(LoadState::Queued));
    assert_eq!(server.update_imported(ImportedScene::from(fbx())), 1);
    assert_eq!(server.get(handle).unwrap().name, "");
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_parity_benchmark_runs() {
    let scene = import_gltf_document(&gltf()).unwrap();
    let _device = k::gpu_device::WgpuDevice::new();
    let benchmark = benchmark_import(&scene, 8).unwrap();
    assert_eq!(benchmark.repeats, 8);
    println!("PARITY_BENCH {}: {} ns median", benchmark.label, benchmark.median_ns);
}
