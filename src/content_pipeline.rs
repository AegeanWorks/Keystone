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
        Ok(Self { id, kind, mesh, animation_frames, joints, levels })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "kind": self.kind, "mesh": self.mesh,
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

/// The canonical sample-scene asset shipped with the engine.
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
