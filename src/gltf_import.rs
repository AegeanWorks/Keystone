//! glTF/GLB adapter: register imported payloads and save a reusable prefab.
//! Port of `keystone.gltf_import`.

use crate::assets::{AssetPayload, AssetRegistry};
use crate::error::{KeystoneError, Result};
use crate::gltf::{load_gltf, read_file};
use crate::prefab::Prefab;
use crate::prefab_library::{validate_library_name, PrefabLibrary};
use serde_json::{json, Value};
use std::path::Path;

pub const GLTF_SUFFIXES: &[&str] = &[".gltf", ".glb"];

/// True for glTF JSON or binary GLB paths.
pub fn is_gltf_asset(path: impl AsRef<Path>) -> bool {
    let suffix = path.as_ref().extension().and_then(|s| s.to_str())
        .map(|s| format!(".{s}")).unwrap_or_default().to_lowercase();
    GLTF_SUFFIXES.contains(&suffix.as_str())
}

/// Import one glTF/GLB scene, register its assets and save a prefab.
pub fn import_gltf_prefab(
    path: impl AsRef<Path>, registry: &mut AssetRegistry, library: &PrefabLibrary,
    name: Option<&str>,
) -> Result<Prefab> {
    let source_path = path.as_ref();
    if !source_path.is_file() { return Err(KeystoneError::invalid("glTF source does not exist")); }
    if !is_gltf_asset(source_path) { return Err(KeystoneError::invalid("glTF import source must use .gltf or .glb")); }
    let stem = source_path.file_stem().and_then(|s| s.to_str()).unwrap_or("gltf");
    let selected = validate_library_name(name.unwrap_or(stem))?;
    let imported = load_gltf(&read_file(source_path)?)?;
    for (index, texture) in imported.textures.iter().enumerate() {
        registry.register(
            &format!("gltf.{selected}.texture.{index}"),
            AssetPayload::Texture(texture.clone()), None, None, &[], true,
        )?;
    }
    for (index, material) in imported.materials.iter().enumerate() {
        registry.register(
            &format!("gltf.{selected}.material.{index}"),
            AssetPayload::Material(*material), None, None, &[], true,
        )?;
    }
    for (index, mesh) in imported.meshes.iter().enumerate() {
        registry.register(
            &format!("gltf.{selected}.mesh.{index}"),
            AssetPayload::Mesh(mesh.clone()), None, None, &[], true,
        )?;
    }
    let prefab = Prefab::from_scene(&imported.scene, &selected)?;
    library.save(&selected, &prefab)?;
    Ok(prefab)
}

/// A JSON-safe summary of a glTF asset set.
pub fn gltf_import_report(prefab: &Prefab, assets: &[String]) -> Value {
    json!({
        "schema": 1,
        "prefab": prefab.name,
        "assets": assets,
        "asset_count": assets.len(),
        "node_count": prefab.node_count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use std::fs;

    #[test]
    fn suffix_detection() {
        assert!(is_gltf_asset("a.gltf"));
        assert!(is_gltf_asset("b.GLB"));
        assert!(!is_gltf_asset("c.obj"));
    }

    #[test]
    fn import_gltf_into_library_and_registry() {
        let dir = std::env::temp_dir().join(format!("keystone_gltf_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode([0u8; 36]);
        let document = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"uri": format!("data:application/octet-stream;base64,{data}"), "byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 36}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "nodes": [{"mesh": 0, "name": "tri"}],
        });
        let path = dir.join("tri.gltf");
        fs::write(&path, document.to_string()).unwrap();
        let library = PrefabLibrary::new(dir.join("prefabs"));
        let mut registry = AssetRegistry::new();
        let prefab = import_gltf_prefab(&path, &mut registry, &library, None).unwrap();
        assert_eq!(prefab.name, "tri");
        assert!(registry.contains("gltf.tri.mesh.0"));
        assert_eq!(library.load("tri").unwrap().node_count(), 1);
        let assets = registry.ids(Some("mesh")).unwrap();
        assert_eq!(gltf_import_report(&prefab, &assets)["asset_count"], 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
