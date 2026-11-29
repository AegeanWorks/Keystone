//! Authored content path: validated sample-scene DTOs loaded from JSON.
//!
//! Pure Rust (default build) so content can be verified offline. The wgpu tier
//! consumes these DTOs through `WgpuDevice::render_content_scene`.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;

/// One authored level of detail.
#[derive(Debug, Clone, PartialEq)]
pub struct ContentLod {
    pub name: String,
    pub triangles: usize,
}

impl ContentLod {
    fn from_json(value: &Value) -> Result<Self> {
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("LOD needs a name"))?;
        let triangles = value.get("triangles").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("LOD needs triangle count"))? as usize;
        if name.trim().is_empty() || triangles == 0 {
            return Err(KeystoneError::invalid("LOD name and triangles must be valid"));
        }
        Ok(Self { name: name.to_string(), triangles })
    }

    pub fn to_json(&self) -> Value { json!({"name": self.name, "triangles": self.triangles}) }
}

/// One authored scene node (mesh, skinned character or LOD object).
#[derive(Debug, Clone, PartialEq)]
pub struct ContentNode {
    pub id: String,
    pub kind: String,
    pub mesh: String,
    pub low_mesh: Option<String>,
    pub animation_frames: usize,
    pub joints: Vec<String>,
    pub levels: Vec<ContentLod>,
}

impl ContentNode {
    fn from_json(value: &Value) -> Result<Self> {
        let text = |key: &str| -> Result<String> {
            value.get(key).and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
                .map(str::to_string)
                .ok_or_else(|| KeystoneError::invalid(format!("node needs a non-blank {key}")))
        };
        let id = text("id")?;
        let kind = text("kind")?;
        let mesh = text("mesh")?;
        let low_mesh = value.get("low_mesh").and_then(Value::as_str).map(str::to_string);
        if !matches!(kind.as_str(), "mesh" | "skinned" | "lod") {
            return Err(KeystoneError::invalid(format!("unknown node kind: {kind}")));
        }
        let animation_frames = value.get("animation_frames").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("node needs animation_frames"))? as usize;
        if animation_frames == 0 { return Err(KeystoneError::invalid("animation_frames must be positive")); }
        let joints = value.get("joints").and_then(Value::as_array)
            .map(|entries| entries.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        let levels = value.get("levels").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("node needs levels"))?
            .iter().map(ContentLod::from_json).collect::<Result<Vec<_>>>()?;
        if levels.is_empty() { return Err(KeystoneError::invalid("node needs at least one LOD")); }
        Ok(Self { id, kind, mesh, low_mesh, animation_frames, joints, levels })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "kind": self.kind, "mesh": self.mesh,
            "low_mesh": self.low_mesh,
            "animation_frames": self.animation_frames, "joints": self.joints,
            "levels": self.levels.iter().map(ContentLod::to_json).collect::<Vec<_>>(),
        })
    }
}

/// A complete authored sample scene.
#[derive(Debug, Clone, PartialEq)]
pub struct SampleScene {
    pub name: String,
    pub texture: Option<String>,
    pub nodes: Vec<ContentNode>,
}

impl SampleScene {
    pub fn from_json(value: &Value) -> Result<Self> {
        let name = value.get("name").and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
            .ok_or_else(|| KeystoneError::invalid("scene needs a name"))?
            .to_string();
        let texture = value.get("texture").and_then(Value::as_str).map(str::to_string);
        let nodes = value.get("nodes").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("scene needs nodes"))?
            .iter().map(ContentNode::from_json).collect::<Result<Vec<_>>>()?;
        if nodes.is_empty() { return Err(KeystoneError::invalid("scene needs at least one node")); }
        let mut ids = HashSet::new();
        for node in &nodes {
            if !ids.insert(&node.id) { return Err(KeystoneError::invalid("duplicate content node id")); }
            if node.kind == "skinned" && (node.animation_frames < 2 || node.joints.is_empty()) {
                return Err(KeystoneError::invalid("skinned node needs animation and joints"));
            }
            if node.kind == "lod" && node.levels.len() < 2 {
                return Err(KeystoneError::invalid("LOD node needs at least two levels"));
            }
        }
        Ok(Self { name, texture, nodes })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "texture": self.texture,
            "nodes": self.nodes.iter().map(ContentNode::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn node(&self, id: &str) -> Option<&ContentNode> {
        self.nodes.iter().find(|node| node.id == id)
    }
}

/// Load and validate the shipped sample scene.
pub fn load_sample_scene(path: impl AsRef<Path>) -> Result<SampleScene> {
    let text = std::fs::read_to_string(path)?;
    let value: Value = serde_json::from_str(&text)?;
    SampleScene::from_json(&value)
}

/// All authored meshes for a scene, loaded through the typed asset server.
#[derive(Debug, Clone)]
pub struct LoadedContent {
    pub nodes: Vec<crate::scene::Node>,
    pub triangles: usize,
}

impl LoadedContent {
    pub fn count(&self) -> usize { self.nodes.len() }
    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "nodes": self.count(), "triangles": self.triangles,
            "ids": self.nodes.iter().map(|node| node.id.clone()).collect::<Vec<_>>(),
        })
    }
}

fn resolve_asset(relative: &str) -> std::path::PathBuf {
    let path = std::path::Path::new(relative);
    if path.is_absolute() { return path.to_path_buf(); }
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// Load every mesh in `scene` through `AssetServer` and build scene nodes.
pub fn load_content_assets(scene: &SampleScene) -> Result<LoadedContent> {
    use crate::asset_server::{AssetServer, LoadState};

    let mut server: AssetServer<crate::geometry::MeshData> = AssetServer::new();
    let mut entries = Vec::new();
    for node in &scene.nodes {
        entries.push((node.id.clone(), server.load(resolve_asset(&node.mesh))));
    }
    server.update(|path| crate::obj_loader::load_obj(path));

    let mut nodes = Vec::new();
    let mut triangles = 0usize;
    for (index, (id, handle)) in entries.into_iter().enumerate() {
        if server.state(handle.clone()) != Some(LoadState::Ready) {
            return Err(KeystoneError::invalid(format!("mesh for {id} failed to load")));
        }
        let mesh = server.get(handle.clone()).ok_or_else(|| KeystoneError::invalid("missing mesh"))?.clone();
        triangles += mesh.triangle_count();
        let position = if let Some(index) = id.strip_prefix("rock_") {
            let slot: f64 = index.parse::<u32>().unwrap_or(0) as f64;
            crate::math3d::Vec3::new((slot % 4.0) * 1.1 - 1.65, 0.0, (slot / 4.0) * 1.1 - 1.1)
        } else {
            match id.as_str() {
                "hero" => crate::math3d::Vec3::new(-1.5, 0.0, 0.0),
                "crate" => crate::math3d::Vec3::new(1.5, 0.0, 0.0),
                _ => crate::math3d::Vec3::ZERO,
            }
        };
        let mut authored = crate::scene::Node::new(&id).with_id(&id).unwrap();
        authored.transform = crate::scene::Transform::with_position(position)?;
        authored.mesh = Some(mesh);
        // Distinct authored colors so each node is identifiable in a render.
        authored.material = Some(crate::geometry::Material::new(
            match id.as_str() {
                "ground" => crate::math3d::Vec3::new(0.35, 0.55, 0.35),
                "hero" => crate::math3d::Vec3::new(0.7, 0.3, 0.3),
                _ => crate::math3d::Vec3::new(0.4, 0.4, 0.8),
            },
            0.35, 32.0, 0.0, 0.05, 0.6, crate::math3d::Vec3::ZERO,
        )?);
        let _ = index;
        nodes.push(authored);
    }
    Ok(LoadedContent { nodes, triangles })
}

/// The canonical sample-scene asset shipped with the engine.
/// Authored atlas, mip chain and PNG bytes produced through `TextureServer`.
#[derive(Debug, Clone)]
pub struct AuthoredTextures {
    pub atlas: crate::texture_authoring::TextureAtlas,
    pub mips: crate::texture_authoring::MipChain,
    pub png: Vec<u8>,
    pub report: Value,
}

/// Load named PNG textures through the asset server, then author an atlas,
/// mip chain and deterministic PNG export with validated material slots.
pub fn load_texture_content(
    entries: &[(String, String)],
    slots: &crate::texture_authoring::MaterialSlots,
    levels: usize,
    padding: usize,
) -> Result<AuthoredTextures> {
    use crate::asset_server::TextureServer;
    let mut server = TextureServer::new();
    let handles: Vec<_> = entries.iter()
        .map(|(_, path)| server.load(resolve_asset(path))).collect();
    server.update_png();
    let mut textures = Vec::new();
    for ((name, _), handle) in entries.iter().zip(handles) {
        let reason = server.error(handle.clone()).map(str::to_string)
            .unwrap_or_else(|| "unknown load failure".to_string());
        let texture = server.get(handle).ok_or_else(|| {
            KeystoneError::invalid(format!("could not load texture {name:?}: {reason}"))
        })?;
        let mut texture = texture.clone();
        texture.name = name.clone();
        textures.push(texture);
    }
    let authored = crate::texture_authoring::author(&textures, slots, levels, padding)?;
    let report = json!({
        "schema": 1,
        "textures": textures.len(),
        "atlas": authored.atlas.report(),
        "mips": authored.mips.report(),
        "slots": slots.report(),
        "png_bytes": authored.png.len(),
        "asset_server": server.report(),
    });
    Ok(AuthoredTextures { atlas: authored.atlas, mips: authored.mips, png: authored.png, report })
}

/// A completed GI bake with its exported atlas PNG.
#[derive(Debug, Clone)]
pub struct BakedLightmap {
    pub bake: crate::lightmapping::BakeResult,
    pub atlas: crate::lightmapping::LightmapAtlas,
    pub png: Vec<u8>,
    pub report: Value,
}

/// Bake probe irradiance, pack a lightmap atlas and export it as a PNG.
pub fn bake_scene_lightmap(
    grid: &crate::lightmapping::ProbeGrid,
    lights: &[crate::scene::DirectionalLight],
    occluders: &[crate::lightmapping::Occluder],
    samples: usize,
    path: impl AsRef<Path>,
) -> Result<BakedLightmap> {
    let bake = crate::lightmapping::bake_grid(grid, lights, occluders, samples)?;
    let atlas = crate::lightmapping::LightmapAtlas::from_bake(grid, &bake)?;
    let texture = atlas.texture();
    crate::texture_authoring::save_rgba_png(path, &texture)?;
    let png = crate::texture_authoring::encode_rgba_png(&texture)?;
    let report = json!({
        "schema": 1,
        "grid": grid.report(),
        "bake": bake.report(),
        "atlas": atlas.report(),
        "png_bytes": png.len(),
    });
    Ok(BakedLightmap { bake, atlas, png, report })
}

/// Import a glTF JSON document or ASCII FBX subset into a normalised scene.
pub fn import_production_asset(path: impl AsRef<Path>) -> Result<crate::production_assets::ImportedScene> {
    let raw = std::fs::read(path.as_ref())?;
    if crate::fbx_binary::is_binary_fbx(&raw) {
        return crate::fbx_binary::parse_binary_fbx(&raw);
    }
    let text = String::from_utf8_lossy(&raw).into_owned();
    let document: Option<serde_json::Value> = serde_json::from_str(&text).ok();
    if crate::gltf_import::is_gltf_asset(path.as_ref()) || document.is_some() {
        let value = document.ok_or_else(|| KeystoneError::invalid("glTF asset is not valid JSON"))?;
        crate::production_assets::import_gltf_document(&value)
    } else {
        crate::production_assets::import_fbx_ascii(&text)
    }
}

/// Cook all jobs into an output directory, writing cooked bytes and a JSON manifest.
pub fn cook_project_content(
    jobs: &[crate::content_build::CookJob],
    graph: &crate::content_build::DependencyGraph,
    previous: Option<&crate::content_build::ContentManifest>,
    out_dir: impl AsRef<Path>,
) -> Result<crate::content_build::CookReport> {
    let report = crate::content_build::cook(jobs, graph, previous)?;
    let root = out_dir.as_ref();
    for job in jobs {
        let destination = root.join(&job.output);
        if let Some(parent) = destination.parent() { std::fs::create_dir_all(parent)?; }
        std::fs::write(&destination, std::fs::read(&job.source)?)?;
    }
    std::fs::create_dir_all(root)?;
    crate::persistence::write_json_atomic(
        &root.join("cooked/manifest.json"), &report.manifest.report(), false)?;
    Ok(report)
}

/// Package cooked sources for one platform and write the result to disk.
pub fn cook_platform_bundle(
    target: &crate::content_build::PlatformTarget,
    sources: &std::collections::BTreeMap<String, Vec<u8>>,
    label: &str, out_dir: impl AsRef<Path>,
) -> Result<crate::content_build::PlatformPackage> {
    let package = crate::content_build::package_for_platform(target, sources, label)?;
    crate::content_build::write_package(&package, out_dir)?;
    Ok(package)
}

/// Decode every embedded PNG in an imported scene into RGBA8 textures.
pub fn decode_embedded_textures(
    scene: &crate::production_assets::ImportedScene,
) -> Result<Vec<crate::texture::TextureData>> {
    scene.textures.iter()
        .map(crate::embedded_textures::decode_embedded)
        .collect()
}

/// Verify the launcher actually written into a packaged bundle on disk.
pub fn verify_bundle_launch(
    out_dir: impl AsRef<Path>, package: &crate::content_build::PlatformPackage,
) -> Result<Value> {
    let launcher = crate::platform_launch::build_launcher(package.platform, &package.label)?;
    let path = out_dir.as_ref().join(&launcher.path);
    let bytes = std::fs::read(&path)?;
    crate::platform_launch::verify_launcher(&crate::platform_launch::LaunchArtifact {
        platform: package.platform, path: launcher.path, bytes, sha256: launcher.sha256,
    })
}

/// Build the fully linked Keystone engine executable into a package directory.
pub fn package_engine_executable(
    package: &str, out_dir: impl AsRef<Path>,
) -> Result<crate::engine_build::EngineBinary> {
    let build = crate::engine_build::EngineBuild::host(package);
    let binary = crate::engine_build::build_engine(&build, &out_dir)?;
    let mut manifest = binary.report();
    manifest["schema"] = json!(1);
    manifest["verified"] = json!(true);
    crate::persistence::write_json_atomic(
        &out_dir.as_ref().join("engine-manifest.json"), &manifest, false)?;
    Ok(binary)
}

/// Cross-compile and package linked engine binaries for Windows and Linux.
pub fn package_cross_engine(
    package: &str, out_dir: impl AsRef<Path>,
) -> Result<crate::engine_build::CrossMatrix> {
    let matrix = crate::engine_build::build_cross_matrix(package, &out_dir)?;
    for entry in &matrix.entries {
        let manifest = json!({
            "schema": 1, "package": package, "target": entry.target.as_str(),
            "platform": entry.platform, "file": entry.file_name,
            "bytes": entry.bytes.len(), "sha256": entry.sha256,
        });
        crate::persistence::write_json_atomic(
            &out_dir.as_ref().join(format!("engine-{}.json", entry.target.as_str())),
            &manifest, false)?;
    }
    Ok(matrix)
}

pub fn sample_scene_path() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/scenes/sample_scene.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_scene_is_valid() {
        let scene = load_sample_scene(sample_scene_path()).unwrap();
        assert_eq!(scene.name, "keystone-sample");
        assert!(scene.node("hero").is_some());
        assert!(scene.node("crate").unwrap().levels.len() >= 2);
    }
}
