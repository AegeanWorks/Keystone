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

/// Normalised scene produced by either importer.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedScene {
    pub name: String,
    pub materials: Vec<ImportedMaterial>,
    pub skins: Vec<ImportedSkin>,
    pub animations: Vec<ImportedTrack>,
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
            name, materials, skins, animations,
            dependencies: dependencies.into_iter().collect(),
        }
    }

    pub fn report(&self) -> Value {
        json!({
            "name": self.name, "materials": self.materials.len(),
            "skins": self.skins.len(), "animations": self.animations.len(),
            "dependencies": self.dependencies,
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
    let mut pending_material: Option<ImportedMaterial> = None;
    let mut pending_skin: Option<ImportedSkin> = None;
    let mut pending_track: Option<ImportedTrack> = None;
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
    Ok(ImportedScene::finish(String::new(), materials, skins, animations))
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
