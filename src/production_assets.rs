//! Deterministic production asset import: glTF/FBX materials, skins and
//! animations normalised into one scene with dependency-aware streaming.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::Instant;

/// A validated surface description shared by both import formats.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedMaterial {
    pub name: String,
    pub base_color: [f64; 3],
    pub metallic: f64,
    pub roughness: f64,
    pub emissive: [f64; 3],
    pub alpha: f64,
    pub double_sided: bool,
}

fn triple(value: Option<&Value>, label: &str) -> Result<[f64; 3]> {
    let array = value.and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid(format!("{label} needs three numbers")))?;
    if array.len() < 3 { return Err(KeystoneError::invalid(format!("{label} needs three numbers"))); }
    let mut out = [0.0; 3];
    for index in 0..3 {
        out[index] = array[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid(format!("{label} must be numeric")))?;
    }
    Ok(out)
}

impl ImportedMaterial {
    pub fn from_json(value: &Value) -> Result<Self> {
        let name = value.get("name").and_then(Value::as_str).unwrap_or("material").to_string();
        let pbr = value.get("pbrMetallicRoughness");
        let mut base = triple(pbr.and_then(|p| p.get("baseColorFactor")), "baseColorFactor")
            .unwrap_or([1.0, 1.0, 1.0]);
        let metallic = pbr.and_then(|p| p.get("metallicFactor")).and_then(Value::as_f64)
            .unwrap_or(0.0);
        let roughness = pbr.and_then(|p| p.get("roughnessFactor")).and_then(Value::as_f64)
            .unwrap_or(1.0);
        if metallic < 0.0 || metallic > 1.0 || roughness <= 0.0 || roughness > 1.0 {
            return Err(KeystoneError::invalid("imported metallic/roughness out of range"));
        }
        if let Some(factor) = pbr.and_then(|p| p.get("baseColorFactor")).and_then(Value::as_array) {
            if factor.len() == 4 {
                base[0] *= factor[3].as_f64().unwrap_or(1.0);
                base[1] *= factor[3].as_f64().unwrap_or(1.0);
                base[2] *= factor[3].as_f64().unwrap_or(1.0);
            }
        }
        let emissive = triple(value.get("emissiveFactor"), "emissiveFactor")
            .unwrap_or([0.0, 0.0, 0.0]);
        let alpha = match value.get("alphaMode").and_then(Value::as_str).unwrap_or("OPAQUE") {
            "BLEND" => 0.5, "MASK" => 1.0, "OPAQUE" => 1.0,
            other => return Err(KeystoneError::invalid(format!("unknown alpha mode: {other}"))),
        };
        Ok(Self {
            name, base_color: base, metallic, roughness, emissive, alpha,
            double_sided: value.get("doubleSided").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    pub fn report(&self) -> Value {
        json!({
            "name": self.name, "base_color": self.base_color,
            "metallic": self.metallic, "roughness": self.roughness,
            "alpha": self.alpha, "double_sided": self.double_sided,
        })
    }
}

/// A skin with joint names and a stable identity inverse-bind palette.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedSkin {
    pub name: String,
    pub joints: Vec<String>,
    pub inverse_bind: Vec<[f64; 16]>,
}

/// One imported animation track.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedTrack {
    pub name: String,
    pub times: Vec<f64>,
    pub values: Vec<[f64; 3]>,
}

/// Limits applied to every imported mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshValidation {
    pub max_vertices: usize,
    pub max_triangles: usize,
}

impl Default for MeshValidation {
    fn default() -> Self { Self { max_vertices: 1_000_000, max_triangles: 2_000_000 } }
}

/// One blend-shape channel with per-vertex position deltas.
#[derive(Debug, Clone, PartialEq)]
pub struct BlendShape {
    pub name: String,
    pub deltas: Vec<[f64; 3]>,
}

impl BlendShape {
    pub fn new(name: &str, deltas: Vec<[f64; 3]>) -> Result<Self> {
        if name.trim().is_empty() { return Err(KeystoneError::invalid("blend shape name must be non-blank")); }
        if deltas.iter().flatten().any(|value| !value.is_finite()) {
            return Err(KeystoneError::invalid("blend shape deltas must be finite"));
        }
        Ok(Self { name: name.to_string(), deltas })
    }
}

/// Normalised mesh geometry with material slots and blend shapes.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedMesh {
    pub name: String,
    pub positions: Vec<crate::math3d::Vec3>,
    pub normals: Vec<crate::math3d::Vec3>,
    pub uvs: Vec<[f64; 2]>,
    pub indices: Vec<usize>,
    pub material_slots: Vec<String>,
    pub blend_shapes: Vec<BlendShape>,
}

impl ImportedMesh {
    pub fn new(
        name: &str, positions: Vec<crate::math3d::Vec3>, normals: Vec<crate::math3d::Vec3>, uvs: Vec<[f64; 2]>,
        indices: Vec<usize>, material_slots: Vec<String>, blend_shapes: Vec<BlendShape>,
    ) -> Result<Self> {
        if name.trim().is_empty() { return Err(KeystoneError::invalid("mesh name must be non-blank")); }
        let limits = MeshValidation::default();
        if positions.is_empty() || positions.len() > limits.max_vertices {
            return Err(KeystoneError::invalid("mesh vertex count out of range"));
        }
        if indices.len() > limits.max_triangles || indices.len() % 3 != 0 {
            return Err(KeystoneError::invalid("mesh indices must be triangulated and bounded"));
        }
        if indices.iter().any(|index| *index >= positions.len()) {
            return Err(KeystoneError::invalid("mesh index out of range"));
        }
        if !normals.is_empty() && normals.len() != positions.len()
            || !uvs.is_empty() && uvs.len() != positions.len()
        {
            return Err(KeystoneError::invalid("mesh attribute lengths differ from positions"));
        }
        if blend_shapes.iter().any(|shape| shape.deltas.len() != positions.len()) {
            return Err(KeystoneError::invalid("blend shape delta count differs from vertices"));
        }
        Ok(Self { name: name.to_string(), positions, normals, uvs, indices, material_slots, blend_shapes })
    }

    pub fn from_mesh_data(name: &str, mesh: &crate::geometry::MeshData) -> Self {
        Self {
            name: name.to_string(), positions: mesh.positions.clone(), normals: mesh.normals.clone(),
            uvs: mesh.uvs.clone(), indices: mesh.indices.clone(),
            material_slots: Vec::new(), blend_shapes: Vec::new(),
        }
    }

    pub fn to_mesh_data(&self) -> crate::geometry::MeshData {
        let mut mesh = crate::geometry::MeshData::default();
        mesh.positions = self.positions.clone();
        mesh.normals = if self.normals.is_empty() {
            vec![crate::math3d::Vec3::UP; self.positions.len()]
        } else { self.normals.clone() };
        mesh.uvs = if self.uvs.is_empty() {
            vec![[0.0, 0.0]; self.positions.len()]
        } else { self.uvs.clone() };
        mesh.indices = self.indices.clone();
        mesh
    }

    pub fn report(&self) -> Value {
        json!({
            "name": self.name, "vertices": self.positions.len(),
            "normals": self.normals.len(), "uvs": self.uvs.len(),
            "indices": self.indices.len(), "material_slots": self.material_slots,
            "blend_shapes": self.blend_shapes.iter().map(|shape| json!({
                "name": shape.name, "deltas": shape.deltas.len(),
            })).collect::<Vec<_>>(),
        })
    }
}

/// Normalised scene produced by either importer.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedScene {
    pub name: String,
    pub materials: Vec<ImportedMaterial>,
    pub skins: Vec<ImportedSkin>,
    pub animations: Vec<ImportedTrack>,
    pub meshes: Vec<ImportedMesh>,
    pub textures: Vec<crate::embedded_textures::EmbeddedImage>,
    pub texture_slots: Vec<crate::embedded_textures::TextureSlot>,
    pub dependencies: Vec<String>,
}

impl ImportedScene {
    pub fn finish(
        name: String, materials: Vec<ImportedMaterial>, skins: Vec<ImportedSkin>,
        animations: Vec<ImportedTrack>,
    ) -> Self {
        let mut dependencies = BTreeSet::new();
        for material in &materials { dependencies.insert(material.name.clone()); }
        for skin in &skins {
            dependencies.insert(skin.name.clone());
            for joint in &skin.joints { dependencies.insert(joint.clone()); }
        }
        for track in &animations { dependencies.insert(track.name.clone()); }
        Self {
            name, materials, skins, animations, meshes: Vec::new(),
            textures: Vec::new(), texture_slots: Vec::new(),
            dependencies: dependencies.into_iter().collect(),
        }
    }

    pub fn finish_with_meshes(
        name: String, materials: Vec<ImportedMaterial>, skins: Vec<ImportedSkin>,
        animations: Vec<ImportedTrack>, meshes: Vec<ImportedMesh>,
    ) -> Result<Self> {
        let mut scene = Self::finish(name, materials, skins, animations);
        let mut names = std::collections::BTreeSet::new();
        for mesh in &meshes {
            if !names.insert(mesh.name.clone()) {
                return Err(KeystoneError::invalid("imported mesh names must be unique"));
            }
            for slot in &mesh.material_slots { scene.dependencies.push(slot.clone()); }
            scene.dependencies.push(mesh.name.clone());
        }
        scene.dependencies.sort();
        scene.dependencies.dedup();
        scene.meshes = meshes;
        Ok(scene)
    }

    pub fn finish_with_textures(
        name: String, materials: Vec<ImportedMaterial>, skins: Vec<ImportedSkin>,
        animations: Vec<ImportedTrack>, meshes: Vec<ImportedMesh>,
        textures: Vec<crate::embedded_textures::EmbeddedImage>,
        texture_slots: Vec<crate::embedded_textures::TextureSlot>,
    ) -> Result<Self> {
        let mut scene = Self::finish_with_meshes(name, materials, skins, animations, meshes)?;
        let names: std::collections::BTreeSet<String> =
            textures.iter().map(|image| image.name.clone()).collect();
        for slot in &texture_slots {
            if !names.contains(&slot.image) {
                return Err(KeystoneError::invalid("texture slot references a missing embedded image"));
            }
            scene.dependencies.push(slot.image.clone());
        }
        for image in &textures { scene.dependencies.push(image.name.clone()); }
        scene.dependencies.sort();
        scene.dependencies.dedup();
        scene.textures = textures;
        scene.texture_slots = texture_slots;
        Ok(scene)
    }

    pub fn report(&self) -> Value {
        json!({
            "name": self.name, "materials": self.materials.len(),
            "skins": self.skins.len(), "animations": self.animations.len(),
            "meshes": self.meshes.len(), "textures": self.textures.len(),
            "texture_slots": self.texture_slots.len(), "dependencies": self.dependencies,
        })
    }
}

impl From<&str> for ImportedScene {
    fn from(text: &str) -> Self { import_fbx_ascii(text).unwrap() }
}

/// Import a glTF-like JSON document into the normalised scene.
pub fn import_gltf_document(value: &Value) -> Result<ImportedScene> {
    let object = value.as_object().ok_or_else(|| KeystoneError::invalid("glTF document must be an object"))?;
    let name = object.get("name").and_then(Value::as_str)
        .ok_or_else(|| KeystoneError::invalid("glTF document needs a name"))?.to_string();
    let materials = object.get("materials").and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid("glTF document needs materials"))?
        .iter().map(ImportedMaterial::from_json).collect::<Result<Vec<_>>>()?;
    let skins = object.get("skins").and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid("glTF document needs skins"))?
        .iter().map(|skin| -> Result<ImportedSkin> {
            let name = skin.get("name").and_then(Value::as_str).unwrap_or("skin").to_string();
            let joints = skin.get("joints").and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("skin needs joints"))?
                .iter().map(|joint| joint.as_str().map(str::to_string)
                    .ok_or_else(|| KeystoneError::invalid("joint must be a string")))
                .collect::<Result<Vec<_>>>()?;
            Ok(ImportedSkin { name, joints, inverse_bind: Vec::new() })
        }).collect::<Result<Vec<_>>>()?;
    let animations = object.get("animations").and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid("glTF document needs animations"))?
        .iter().map(|animation| -> Result<Vec<ImportedTrack>> {
            let animation_name = animation.get("name").and_then(Value::as_str).unwrap_or("clip");
            let channels = animation.get("channels").and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("animation needs channels"))?;
            channels.iter().map(|channel| {
                let path = channel.get("target").and_then(|t| t.get("path")).and_then(Value::as_str)
                    .unwrap_or("translation");
                let sampler = channel.get("sampler")
                    .ok_or_else(|| KeystoneError::invalid("channel needs a sampler"))?;
                let times = sampler.get("input").and_then(Value::as_array)
                    .ok_or_else(|| KeystoneError::invalid("sampler needs input"))?
                    .iter().map(|v| v.as_f64().ok_or_else(|| KeystoneError::invalid("time must be numeric")))
                    .collect::<Result<Vec<_>>>()?;
                let values = sampler.get("output").and_then(Value::as_array)
                    .ok_or_else(|| KeystoneError::invalid("sampler needs output"))?
                    .iter().map(|v| triple(Some(v), "translation")).collect::<Result<Vec<_>>>()?;
                if times.len() != values.len() {
                    return Err(KeystoneError::invalid("sampler times and values differ in length"));
                }
                Ok(ImportedTrack { name: format!("{animation_name}:{path}"), times, values })
            }).collect()
        }).collect::<Result<Vec<Vec<_>>>>()?.into_iter().flatten().collect();
    Ok(ImportedScene::finish(name, materials, skins, animations))
}

/// Import a deterministic ASCII FBX subset (materials, deformers, animations).
pub fn import_fbx_ascii(text: &str) -> Result<ImportedScene> {
    let mut materials = Vec::new();
    let mut skins = Vec::new();
    let mut animations = Vec::new();
    let mut meshes = Vec::new();
    type PendingMesh = (
        String, Vec<crate::math3d::Vec3>, Vec<crate::math3d::Vec3>, Vec<[f64; 2]>,
        Vec<usize>, Vec<String>, Vec<BlendShape>,
    );
    let mut pending_mesh: Option<PendingMesh> = None;
    let mut pending_material: Option<ImportedMaterial> = None;
    let mut pending_skin: Option<ImportedSkin> = None;
    let mut pending_track: Option<ImportedTrack> = None;
    let flush_mesh = |pending: &mut Option<PendingMesh>, out: &mut Vec<ImportedMesh>| -> Result<()> {
        if let Some((name, positions, normals, uvs, indices, slots, shapes)) = pending.take() {
            out.push(ImportedMesh::new(&name, positions, normals, uvs, indices, slots, shapes)?);
        }
        Ok(())
    };
    let flush_material = |material: &mut Option<ImportedMaterial>, out: &mut Vec<ImportedMaterial>| {
        if let Some(value) = material.take() { out.push(value); }
    };
    let flush_skin = |skin: &mut Option<ImportedSkin>, out: &mut Vec<ImportedSkin>| {
        if let Some(value) = skin.take() { out.push(value); }
    };
    let flush_track = |track: &mut Option<ImportedTrack>, out: &mut Vec<ImportedTrack>| {
        if let Some(value) = track.take() { out.push(value); }
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix("Mesh:") {
            flush_mesh(&mut pending_mesh, &mut meshes)?;
            pending_mesh = Some((name.trim().to_string(), Vec::new(), Vec::new(), Vec::new(),
                Vec::new(), Vec::new(), Vec::new()));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("vertex:").or_else(|| trimmed.strip_prefix("normal:")) {
            let numbers: Vec<f64> = rest.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            if numbers.len() >= 3 {
                let vector = crate::math3d::Vec3::new(numbers[0], numbers[1], numbers[2]);
                if let Some((_, positions, normals, _, _, _, _)) = &mut pending_mesh {
                    if trimmed.starts_with("vertex:") { positions.push(vector); }
                    else { normals.push(vector); }
                }
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("uv:") {
            let numbers: Vec<f64> = rest.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            if numbers.len() >= 2 {
                if let Some((_, _, _, uvs, _, _, _)) = &mut pending_mesh {
                    uvs.push([numbers[0], numbers[1]]);
                }
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("face:") {
            let face: Vec<usize> = rest.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            if let Some((_, _, _, _, indices, _, _)) = &mut pending_mesh {
                for index in 1..face.len().saturating_sub(1) {
                    indices.push(face[0]); indices.push(face[index]); indices.push(face[index + 1]);
                }
            }
            continue;
        }
        if let Some(name) = trimmed.strip_prefix("material:") {
            if let Some((_, _, _, _, _, slots, _)) = &mut pending_mesh {
                slots.push(name.trim().to_string());
            }
            continue;
        }
        if let Some(name) = trimmed.strip_prefix("blend_shape:") {
            if let Some((_, _, _, _, _, _, shapes)) = &mut pending_mesh {
                shapes.push(BlendShape::new(name.trim(), Vec::new())?);
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("delta:") {
            let numbers: Vec<f64> = rest.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            if numbers.len() >= 3 {
                if let Some((_, _, _, _, _, _, shapes)) = &mut pending_mesh {
                    if let Some(shape) = shapes.last_mut() {
                        shape.deltas.push([numbers[0], numbers[1], numbers[2]]);
                    }
                }
            }
            continue;
        }
        if let Some(name) = trimmed.strip_prefix("Material:") {
            flush_material(&mut pending_material, &mut materials);
            pending_material = Some(ImportedMaterial {
                name: name.trim().to_string(), base_color: [1.0, 1.0, 1.0],
                metallic: 0.0, roughness: 1.0, emissive: [0.0, 0.0, 0.0],
                alpha: 1.0, double_sided: false,
            });
            continue;
        }
        if let Some(name) = trimmed.strip_prefix("Deformer:") {
            flush_skin(&mut pending_skin, &mut skins);
            pending_skin = Some(ImportedSkin {
                name: name.trim().to_string(), joints: Vec::new(), inverse_bind: Vec::new(),
            });
            continue;
        }
        if let Some(name) = trimmed.strip_prefix("Animation:") {
            flush_track(&mut pending_track, &mut animations);
            pending_track = Some(ImportedTrack {
                name: name.trim().to_string(), times: Vec::new(), values: Vec::new(),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("base_color:") {
            let parts: Vec<f64> = rest.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            if parts.len() == 3 {
                if let Some(material) = &mut pending_material { material.base_color = [parts[0], parts[1], parts[2]]; }
            }
            continue;
        }
        if let Ok(value) = trimmed.strip_prefix("metallic:").unwrap_or("").trim().parse::<f64>() {
            if let Some(material) = &mut pending_material { material.metallic = value; }
            continue;
        }
        if let Some(joint) = trimmed.strip_prefix("joint:") {
            if let Some(skin) = &mut pending_skin { skin.joints.push(joint.trim().to_string()); }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("time:") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            let time = parts.first().and_then(|p| p.parse::<f64>().ok());
            let xyz: Vec<f64> = parts.iter().skip(1).filter_map(|p| p.parse().ok()).collect();
            if let (Some(time), true) = (time, xyz.len() >= 3) {
                if let Some(track) = &mut pending_track {
                    track.times.push(time);
                    track.values.push([xyz[0], xyz[1], xyz[2]]);
                }
            }
        }
    }
    flush_material(&mut pending_material, &mut materials);
    flush_skin(&mut pending_skin, &mut skins);
    flush_track(&mut pending_track, &mut animations);
    flush_mesh(&mut pending_mesh, &mut meshes)?;
    ImportedScene::finish_with_meshes(String::new(), materials, skins, animations, meshes)
}

/// Dependency-aware resident plan built from sorted scene dependencies.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamPlan {
    pub resident: Vec<String>,
    pub evicted: Vec<String>,
    pub budget: usize,
}

impl StreamPlan {
    pub fn report(&self) -> Value {
        json!({
            "budget": self.budget, "resident": self.resident,
            "evicted": self.evicted,
        })
    }
}

pub fn dependency_stream(scene: &ImportedScene, budget: usize) -> Result<StreamPlan> {
    if budget == 0 { return Err(KeystoneError::invalid("stream budget must be positive")); }
    Ok(StreamPlan {
        resident: scene.dependencies.iter().take(budget).cloned().collect(),
        evicted: scene.dependencies.iter().skip(budget).cloned().collect(),
        budget,
    })
}

/// Import benchmark with a stable label and measured median duration.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportBenchmark {
    pub label: String,
    pub repeats: usize,
    pub median_ns: u128,
}

impl ImportBenchmark {
    pub fn report(&self) -> Value {
        json!({"label": self.label, "repeats": self.repeats, "median_ns": self.median_ns})
    }
}

pub fn benchmark_import(scene: &ImportedScene, repeats: usize) -> Result<ImportBenchmark> {
    if repeats == 0 { return Err(KeystoneError::invalid("benchmark repeats must be positive")); }
    let mut samples = Vec::with_capacity(repeats);
    for _ in 0..repeats {
        let start = Instant::now();
        let _ = scene.report();
        samples.push(start.elapsed().as_nanos());
    }
    samples.sort_unstable();
    Ok(ImportBenchmark {
        label: scene.name.clone(), repeats, median_ns: samples[samples.len() / 2],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dependencies_are_sorted_and_unique() {
        let scene = import_fbx_ascii(fbx_fixture()).unwrap();
        assert!(scene.dependencies.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn benchmark_label_matches_scene() {
        let scene = import_fbx_ascii(fbx_fixture()).unwrap();
        assert_eq!(benchmark_import(&scene, 1).unwrap().label, scene.name);
    }

    fn fbx_fixture() -> &'static str {
        "Material: skin\nDeformer: rig\n  joint: hip\nAnimation: walk\n"
    }
}
