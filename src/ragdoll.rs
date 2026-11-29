//! Deterministic, CPU-only ragdoll joints from the Wave 7 physics report.
//!
//! A ragdoll is a flat set of point masses linked to one parent each. A single
//! fixed pass in ascending bone-id order applies a mass-weighted positional
//! correction, then every bone integrates damping and gravity. No World/ECS,
//! device, or GPU path participates: identical settings and state always
//! produce identical frames, including after a JSON round-trip.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Kind of constraint joining a bone to its parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RagdollJointKind {
    Ball,
    Hinge,
}

impl RagdollJointKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RagdollJointKind::Ball => "ball",
            RagdollJointKind::Hinge => "hinge",
        }
    }

    pub fn from_str(text: &str) -> Result<Self> {
        match text {
            "ball" => Ok(RagdollJointKind::Ball),
            "hinge" => Ok(RagdollJointKind::Hinge),
            _ => Err(KeystoneError::invalid("unknown ragdoll joint kind")),
        }
    }
}

/// One point mass and its link to a parent bone.
#[derive(Debug, Clone, PartialEq)]
pub struct RagdollBone {
    pub id: u32,
    pub name: String,
    pub parent: Option<u32>,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub mass: f64,
    pub joint: RagdollJointKind,
    pub stiffness: f64,
    pub damping: f64,
}

impl RagdollBone {
    /// Reject non-finite state and non-positive mass before it reaches a solver.
    pub fn validate(&self) -> Result<()> {
        let numbers = [
            self.x, self.y, self.z, self.vx, self.vy, self.vz,
            self.mass, self.stiffness, self.damping,
        ];
        if !numbers.iter().all(|value| value.is_finite()) {
            return Err(KeystoneError::invalid("ragdoll bone fields must be finite"));
        }
        if self.mass <= 0.0 || self.mass < 1e-6 {
            return Err(KeystoneError::invalid("ragdoll bone mass must be positive and non-tiny"));
        }
        if !(0.0..=1.0).contains(&self.damping) || !(0.0..=1.0).contains(&self.stiffness) {
            return Err(KeystoneError::invalid("ragdoll damping and stiffness must be in [0,1]"));
        }
        if self.parent == Some(self.id) {
            return Err(KeystoneError::invalid("ragdoll bone cannot parent itself"));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "parent": self.parent,
            "x": self.x, "y": self.y, "z": self.z,
            "vx": self.vx, "vy": self.vy, "vz": self.vz,
            "mass": self.mass,
            "joint": self.joint.as_str(),
            "stiffness": self.stiffness,
            "damping": self.damping,
        })
    }
    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> Result<f64> {
            value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid(format!("ragdoll bone needs numeric {key}")))
        };
        let id = value.get("id").and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| KeystoneError::invalid("ragdoll bone needs an id"))?;
        let parent = match value.get("parent") {
            None | Some(Value::Null) => None,
            Some(entry) => Some(
                entry.as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or_else(|| KeystoneError::invalid("ragdoll parent must be an id"))?,
            ),
        };
        let bone = Self {
            id,
            name: value.get("name").and_then(Value::as_str).unwrap_or("bone").to_string(),
            parent,
            x: number("x")?,
            y: number("y")?,
            z: number("z")?,
            vx: number("vx")?,
            vy: number("vy")?,
            vz: number("vz")?,
            mass: number("mass")?,
            joint: RagdollJointKind::from_str(
                value.get("joint").and_then(Value::as_str).unwrap_or("ball"),
            )?,
            stiffness: value.get("stiffness").and_then(Value::as_f64).unwrap_or(0.0),
            damping: value.get("damping").and_then(Value::as_f64).unwrap_or(0.0),
        };
        bone.validate()?;
        Ok(bone)
    }
}

/// Solver settings; beta blends each correction and gravity pulls along -Y.
#[derive(Debug, Clone, PartialEq)]
pub struct RagdollSettings {
    pub beta: f64,
    pub gravity: f64,
    pub max_correction: f64,
}

impl RagdollSettings {
    pub fn new(beta: f64, gravity: f64, max_correction: f64) -> Result<Self> {
        if !beta.is_finite() || !(0.0..=1.0).contains(&beta) {
            return Err(KeystoneError::invalid("ragdoll beta must be within [0, 1]"));
        }
        if !gravity.is_finite() {
            return Err(KeystoneError::invalid("ragdoll gravity must be finite"));
        }
        if !max_correction.is_finite() || max_correction <= 0.0 {
            return Err(KeystoneError::invalid("ragdoll max correction must be positive"));
        }
        Ok(Self { beta, gravity, max_correction })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "beta": self.beta,
            "gravity": self.gravity,
            "max_correction": self.max_correction,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| value.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
        Self::new(number("beta"), number("gravity"), number("max_correction"))
    }

    pub fn report(&self) -> Value {
        json!({"beta": self.beta, "gravity": self.gravity})
    }
}
/// Replayable ragdoll state. Bones are always stored in ascending id order.
#[derive(Debug, Clone, PartialEq)]
pub struct RagdollRuntime {
    settings: RagdollSettings,
    bones: Vec<RagdollBone>,
    tick: u64,
}

impl RagdollRuntime {
    /// Construct an empty runtime; settings were already validated by new.
    pub fn new(settings: RagdollSettings) -> Self {
        Self { settings, bones: Vec::new(), tick: 0 }
    }

    /// Fallible variant for settings assembled outside the constructor.
    pub fn try_new(settings: RagdollSettings) -> Result<Self> {
        let _ = RagdollSettings::from_json(&settings.to_json())?;
        Ok(Self::new(settings))
    }

    pub fn settings(&self) -> &RagdollSettings { &self.settings }
    pub fn bones(&self) -> &[RagdollBone] { &self.bones }
    pub fn tick(&self) -> u64 { self.tick }

    /// Insert one validated bone, keeping the id-ordered invariant.
    pub fn add_bone(&mut self, bone: RagdollBone) -> Result<()> {
        bone.validate()?;
        if self.bones.iter().any(|entry| entry.id == bone.id) {
            return Err(KeystoneError::invalid("ragdoll bone id must be unique"));
        }
        if let Some(parent) = bone.parent {
            if !self.bones.iter().any(|entry| entry.id == parent) {
                return Err(KeystoneError::invalid("ragdoll parent must already exist"));
            }
        }
        let position = self.bones.binary_search_by_key(&bone.id, |entry| entry.id)
            .unwrap_or_else(|position| position);
        self.bones.insert(position, bone);
        Ok(())
    }

    /// Total kinetic plus gravitational potential energy of all bones.
    pub fn energy(&self) -> f64 {
        let mut energy = 0.0;
        for bone in &self.bones {
            energy += 0.5 * bone.mass
                * (bone.vx * bone.vx + bone.vy * bone.vy + bone.vz * bone.vz);
            energy += bone.mass * self.settings.gravity * bone.y;
        }
        energy
    }

    /// Advance one fixed tick and return the resulting report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("ragdoll step must be finite and positive"));
        }
        let beta = self.settings.beta;
        let max_correction = self.settings.max_correction;

        // Single constraint pass in ascending id order: each child reads its
        // parent's current position, then the parent takes half the opposite
        // displacement. The pass is never reordered, so replay is exact.
        for index in 0..self.bones.len() {
            let parent_id = match self.bones[index].parent {
                Some(id) => id,
                None => continue,
            };
            let parent_index = self.bones.binary_search_by_key(&parent_id, |bone| bone.id)
                .map_err(|_| KeystoneError::state("ragdoll parent is missing"))?;
            if parent_index == index {
                return Err(KeystoneError::state("ragdoll bone cannot parent itself"));
            }
            let (px, py, pz, parent_mass) = {
                let parent = &self.bones[parent_index];
                (parent.x, parent.y, parent.z, parent.mass)
            };
            let (error_x, error_y, error_z, weight, joint_factor, stiffness) = {
                let child = &self.bones[index];
                let joint_factor = match child.joint {
                    RagdollJointKind::Ball => 1.0,
                    RagdollJointKind::Hinge => 0.5,
                };
                (child.x - px, child.y - py, child.z - pz,
                 1.0 / child.mass, joint_factor, child.stiffness)
            };
            let parent_weight = 1.0 / parent_mass;
            let scale = beta * weight / (weight + parent_weight)
                * joint_factor * (0.5 + stiffness * 0.5);
            let cx = (-error_x * scale).clamp(-max_correction, max_correction);
            let cy = (-error_y * scale).clamp(-max_correction, max_correction);
            let cz = (-error_z * scale).clamp(-max_correction, max_correction);
            {
                let child = &mut self.bones[index];
                child.x += cx;
                child.y += cy;
                child.z += cz;
            }
            {
                let parent = &mut self.bones[parent_index];
                parent.x -= 0.5 * cx;
                parent.y -= 0.5 * cy;
                parent.z -= 0.5 * cz;
            }
        }
        // Integrate every bone, roots included, in the same id order.
        let gravity = self.settings.gravity;
        for bone in &mut self.bones {
            let keep = 1.0 - bone.damping;
            bone.vx *= keep;
            bone.vy *= keep;
            bone.vz *= keep;
            bone.vy -= gravity * dt;
            bone.x += bone.vx * dt;
            bone.y += bone.vy * dt;
            bone.z += bone.vz * dt;
        }

        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        let joints = self.bones.iter().filter(|bone| bone.parent.is_some()).count();
        json!({
            "schema": 1,
            "tick": self.tick,
            "bones": self.bones.len(),
            "joints": joints,
            "energy": self.energy(),
            "beta": self.settings.beta,
            "gravity": self.settings.gravity,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "bones": self.bones.iter().map(RagdollBone::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        if let Some(schema) = value.get("schema") {
            if schema.as_u64() != Some(1) {
                return Err(KeystoneError::invalid("unsupported ragdoll schema"));
            }
        }
        let settings = RagdollSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("ragdoll settings required"))?,
        )?;
        let entries = value.get("bones").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("ragdoll bones must be an array"))?;
        let mut bones = Vec::with_capacity(entries.len());
        let mut ids = Vec::with_capacity(entries.len());
        for entry in entries {
            let bone = RagdollBone::from_json(entry)?;
            if ids.contains(&bone.id) {
                return Err(KeystoneError::invalid("ragdoll bone ids must be unique"));
            }
            ids.push(bone.id);
            bones.push(bone);
        }
        bones.sort_by_key(|bone| bone.id);
        for bone in &bones {
            if let Some(parent) = bone.parent {
                if !ids.contains(&parent) {
                    return Err(KeystoneError::invalid("ragdoll parent is missing"));
                }
            }
        }
        let tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(Self { settings, bones, tick })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_beta() {
        assert!(RagdollSettings::new(1.5, 9.8, 1.0).is_err());
        assert!(RagdollSettings::new(-0.1, 9.8, 1.0).is_err());
        assert!(RagdollSettings::new(f64::NAN, 9.8, 1.0).is_err());
        assert!(RagdollSettings::new(0.2, f64::INFINITY, 1.0).is_err());
        assert!(RagdollSettings::new(0.2, 9.8, 0.0).is_err());
        assert!(RagdollSettings::new(0.0, 9.8, 1.0).is_ok());
        assert!(RagdollSettings::new(1.0, 9.8, 1.0).is_ok());
    }

    #[test]
    fn bone_rejects_zero_mass() {
        let make = |mass: f64| RagdollBone {
            id: 1,
            name: "root".to_string(),
            parent: None,
            x: 0.0, y: 0.0, z: 0.0,
            vx: 0.0, vy: 0.0, vz: 0.0,
            mass,
            joint: RagdollJointKind::Ball,
            stiffness: 1.0,
            damping: 0.1,
        };
        let mut runtime = RagdollRuntime::new(RagdollSettings::new(0.2, 9.8, 1.0).unwrap());
        assert!(runtime.add_bone(make(0.0)).is_err());
        assert!(runtime.add_bone(make(-1.0)).is_err());
        assert!(runtime.add_bone(make(f64::NAN)).is_err());
        assert!(RagdollBone::from_json(&make(0.0).to_json()).is_err());
        assert!(runtime.add_bone(make(1.0)).is_ok());
        assert!(runtime.add_bone(make(2.0)).is_err()); // duplicate id
    }
}
