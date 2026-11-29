//! Deterministic animation retargeting with serialized skeleton mappings.

use crate::animation::AnimationClip;
use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use crate::scene::Transform;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// One source-to-target bone mapping with scale and rest rotation.
#[derive(Debug, Clone, PartialEq)]
pub struct BoneMapping {
    pub source: String,
    pub target: String,
    pub translation_scale: f64,
    pub rotation: Quat,
}

impl BoneMapping {
    pub fn new(source: &str, target: &str, translation_scale: f64, rotation: Quat) -> Result<Self> {
        if source.trim().is_empty() || target.trim().is_empty()
            || !translation_scale.is_finite() || translation_scale <= 0.0 {
            return Err(KeystoneError::invalid("bone mapping needs names and a positive scale"));
        }
        Ok(Self { source: source.to_string(), target: target.to_string(),
            translation_scale, rotation })
    }

    pub fn to_json(&self) -> Value {
        json!({"source": self.source, "target": self.target,
            "translation_scale": self.translation_scale,
            "rotation": [self.rotation.w, self.rotation.x, self.rotation.y, self.rotation.z]})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let rotation = value.get("rotation").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("bone rotation is required"))?;
        if rotation.len() != 4 { return Err(KeystoneError::invalid("bone rotation needs four components")); }
        let number = |index: usize| rotation[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid("bone rotation must be numeric"));
        Self::new(
            value.get("source").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("bone source is required"))?,
            value.get("target").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("bone target is required"))?,
            value.get("translation_scale").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("bone scale is required"))?,
            Quat::new(number(0)?, number(1)?, number(2)?, number(3)?),
        )
    }
}

/// Serializable skeleton mapping profile.
#[derive(Debug, Clone, PartialEq)]
pub struct RetargetProfile {
    pub name: String,
    pub mappings: Vec<BoneMapping>,
}

impl RetargetProfile {
    pub fn new(name: &str, mappings: Vec<BoneMapping>) -> Result<Self> {
        if name.trim().is_empty() || mappings.is_empty() {
            return Err(KeystoneError::invalid("retarget profile needs a name and mappings"));
        }
        let mut sources = std::collections::BTreeSet::new();
        let mut targets = std::collections::BTreeSet::new();
        for mapping in &mappings {
            if !sources.insert(mapping.source.as_str()) || !targets.insert(mapping.target.as_str()) {
                return Err(KeystoneError::invalid("retarget bone names must be unique"));
            }
        }
        Ok(Self { name: name.to_string(), mappings })
    }

    pub fn to_json(&self) -> Value {
        json!({"name": self.name,
            "mappings": self.mappings.iter().map(|mapping| mapping.to_json()).collect::<Vec<_>>()})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("retarget profile needs a name"))?;
        let mappings = value.get("mappings").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("retarget mappings must be an array"))?
            .iter().map(BoneMapping::from_json).collect::<Result<Vec<_>>>()?;
        Self::new(name, mappings)
    }

    pub fn report(&self) -> Value {
        json!({"name": self.name, "mappings": self.mappings.len()})
    }
}

/// Fixed-step retarget runtime evaluating a source clip into the target skeleton.
#[derive(Debug, Clone, PartialEq)]
pub struct RetargetRuntime {
    profile: RetargetProfile,
    clip: AnimationClip,
    time: f64,
    tick: u64,
    pose: BTreeMap<String, Transform>,
}

impl RetargetRuntime {
    pub fn new(profile: RetargetProfile, clip: AnimationClip) -> Result<Self> {
        Ok(Self { profile, clip, time: 0.0, tick: 0, pose: BTreeMap::new() })
    }

    pub fn pose(&self) -> &BTreeMap<String, Transform> { &self.pose }
    pub fn profile(&self) -> &RetargetProfile { &self.profile }

    /// Sample the source clip and retarget every mapped bone for one fixed step.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("retarget step must be positive and finite"));
        }
        self.time += dt;
        if self.clip.node_ids().is_empty() {
            self.pose.clear();
            self.tick += 1;
            return Ok(self.report());
        }
        let duration = self.clip.duration();
        if duration > 0.0 { self.time %= duration; }
        let sampled = self.clip.sample(self.time)?;
        let mut pose = BTreeMap::new();
        for mapping in &self.profile.mappings {
            let source = sampled.get(&mapping.source)
                .ok_or_else(|| KeystoneError::invalid("mapped source bone is missing"))?;
            let scaled = source.position * mapping.translation_scale;
            let position = mapping.rotation.rotate(scaled).unwrap_or(scaled);
            let rotation = mapping.rotation * source.rotation;
            let scale = source.scale * mapping.translation_scale;
            pose.insert(mapping.target.clone(), Transform::new(position, rotation, scale)?);
        }
        self.pose = pose;
        self.tick += 1;
        Ok(self.report())
    }

    fn transform_json(transform: &Transform) -> Value {
        json!({
            "position": transform.position.as_array(),
            "rotation": [transform.rotation.w, transform.rotation.x,
                transform.rotation.y, transform.rotation.z],
            "scale": transform.scale.as_array(),
        })
    }

    fn transform_from_json(value: &Value) -> Result<Transform> {
        let vec = |key: &str| -> Result<Vec3> {
            let array = value.get(key).and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("transform vector is required"))?;
            if array.len() != 3 { return Err(KeystoneError::invalid("transform vector needs three axes")); }
            let number = |index: usize| array[index].as_f64()
                .ok_or_else(|| KeystoneError::invalid("transform vector must be numeric"));
            Ok(Vec3::new(number(0)?, number(1)?, number(2)?))
        };
        let rotation = value.get("rotation").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("transform rotation is required"))?;
        if rotation.len() != 4 { return Err(KeystoneError::invalid("transform rotation needs four components")); }
        let number = |index: usize| rotation[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid("transform rotation must be numeric"));
        Transform::new(vec("position")?,
            Quat::new(number(0)?, number(1)?, number(2)?, number(3)?), vec("scale")?)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1, "profile": self.profile.to_json(), "clip": self.clip.to_json(),
            "time": self.time, "tick": self.tick,
            "pose": self.pose.iter().map(|(name, transform)| {
                json!({"name": name, "transform": Self::transform_json(transform)})
            }).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let profile = RetargetProfile::from_json(
            value.get("profile").ok_or_else(|| KeystoneError::invalid("retarget profile is required"))?)?;
        let clip = AnimationClip::from_json(
            value.get("clip").ok_or_else(|| KeystoneError::invalid("retarget clip is required"))?)?;
        let mut runtime = Self::new(profile, clip)?;
        runtime.time = value.get("time").and_then(Value::as_f64).unwrap_or(0.0);
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        if let Some(pose) = value.get("pose").and_then(Value::as_array) {
            for entry in pose {
                let name = entry.get("name").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("retarget pose bone is required"))?;
                let transform = Self::transform_from_json(
                    entry.get("transform").ok_or_else(|| KeystoneError::invalid("pose transform is required"))?)?;
                runtime.pose.insert(name.to_string(), transform);
            }
        }
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "tick": self.tick, "time": self.time,
            "mappings": self.profile.mappings.len(), "bones": self.pose.len(),
            "pose": self.pose.iter().map(|(name, transform)| {
                json!({"name": name, "position": transform.position.as_array()})
            }).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_requires_mappings() {
        let clip = AnimationClip::empty("empty").unwrap();
        let profile = RetargetProfile::new("p", vec![BoneMapping::new(
            "a", "b", 1.0, Quat::IDENTITY).unwrap()]).unwrap();
        assert!(RetargetRuntime::new(profile, clip).is_ok());
    }
}
