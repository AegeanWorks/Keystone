//! Deterministic, CPU-only camera target lock.
//!
//! Targets live in an id-keyed `BTreeMap`, so selection is stable regardless of
//! insertion order. `update` scores each in-range target by angular distance
//! from the camera heading plus a normalized distance penalty. Keeping the
//! current lock skips `switch_cost`, which supplies hysteresis without any
//! state beyond the active id. No GPU or device resources are used.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Schema version shared by the settings document and the runtime state.
pub const CAMERA_TARGET_LOCK_SCHEMA: i32 = 1;

fn r(value: f64) -> f64 { (value * 1e6).round() / 1e6 }

fn finite(label: &str, value: f64) -> Result<f64> {
    if !value.is_finite() {
        return Err(KeystoneError::invalid(format!("camera target lock {label} must be finite")));
    }
    Ok(value)
}

/// One lockable world-space point.
#[derive(Debug, Clone, PartialEq)]
pub struct LockTarget {
    pub id: u64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl LockTarget {
    fn require_finite(&self) -> Result<()> {
        finite("target x", self.x)?;
        finite("target y", self.y)?;
        finite("target z", self.z)?;
        Ok(())
    }

    fn to_json(&self) -> Value {
        json!({"id": self.id, "x": r(self.x), "y": r(self.y), "z": r(self.z)})
    }

    fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("camera target lock target needs an id"))?;
        let number = |key: &str| -> Result<f64> {
            let raw = value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid(format!("camera target lock target needs {key}")))?;
            finite(key, raw)
        };
        Ok(Self { id, x: number("x")?, y: number("y")?, z: number("z")? })
    }
}

/// Fixed capacities and hysteresis tuning for a lock runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct LockSettings {
    pub max_targets: usize,
    pub switch_cost: f64,
    pub max_distance: f64,
}

impl LockSettings {
    pub fn new(max_targets: usize, switch_cost: f64, max_distance: f64) -> Result<Self> {
        if max_targets == 0 {
            return Err(KeystoneError::invalid("camera target lock max_targets must be positive"));
        }
        finite("switch_cost", switch_cost)?;
        if switch_cost < 0.0 {
            return Err(KeystoneError::invalid("camera target lock switch_cost must be non-negative"));
        }
        finite("max_distance", max_distance)?;
        if max_distance <= 0.0 {
            return Err(KeystoneError::invalid("camera target lock max_distance must be positive"));
        }
        Ok(Self { max_targets, switch_cost, max_distance })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_targets": self.max_targets,
            "switch_cost": r(self.switch_cost),
            "max_distance": r(self.max_distance),
        })
    }

    /// Missing `switch_cost` defaults to zero; the two documented keys are
    /// always accepted, while a serialized `to_json` document round-trips the
    /// hysteresis tuning exactly.
    pub fn from_json(value: &Value) -> Result<Self> {
        let max_targets = value.get("max_targets").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("camera target lock settings need max_targets"))?;
        let max_targets = usize::try_from(max_targets)
            .map_err(|_| KeystoneError::invalid("camera target lock max_targets is too large"))?;
        let switch_cost = match value.get("switch_cost") {
            None => 0.0,
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            _ => return Err(KeystoneError::invalid("camera target lock switch_cost must be numeric")),
        };
        let max_distance = value.get("max_distance").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("camera target lock settings need max_distance"))?;
        Self::new(max_targets, switch_cost, max_distance)
    }

    /// Stable summary used by the engine; the two documented keys are reported.
    pub fn report(&self) -> Value {
        json!({
            "max_targets": self.max_targets,
            "max_distance": r(self.max_distance),
        })
    }
}

/// CPU-only lock state. Iteration follows id order for deterministic ties.
#[derive(Debug, Clone, PartialEq)]
pub struct LockRuntime {
    settings: LockSettings,
    targets: BTreeMap<u64, LockTarget>,
    active: Option<u64>,
    tick: u64,
}

impl LockRuntime {
    pub fn new(settings: LockSettings) -> Self {
        Self { settings, targets: BTreeMap::new(), active: None, tick: 0 }
    }

    pub fn settings(&self) -> &LockSettings { &self.settings }

    pub fn targets(&self) -> &BTreeMap<u64, LockTarget> { &self.targets }

    pub fn active(&self) -> Option<u64> { self.active }

    /// Register a finite target with a fresh id, respecting capacity.
    pub fn add(&mut self, target: LockTarget) -> Result<()> {
        target.require_finite()?;
        if self.targets.contains_key(&target.id) {
            return Err(KeystoneError::invalid(format!(
                "camera target lock duplicate target id: {}", target.id
            )));
        }
        if self.targets.len() >= self.settings.max_targets {
            return Err(KeystoneError::invalid("camera target lock capacity reached"));
        }
        self.targets.insert(target.id, target);
        Ok(())
    }

    /// Re-score every in-range target from `camera` and `heading` (radians,
    /// horizontal bearing). Out-of-range targets are ineligible; when none
    /// qualify the active lock is cleared. The current lock keeps its score
    /// free of `switch_cost`, so a rival must beat it by more than that cost.
    pub fn update(&mut self, camera: [f64; 3], heading: f64) -> Result<Option<u64>> {
        for (axis, value) in camera.iter().enumerate() {
            finite(&format!("camera[{axis}]"), *value)?;
        }
        finite("heading", heading)?;
        let full_turn = std::f64::consts::TAU;
        let half_turn = std::f64::consts::PI;
        let mut best: Option<(u64, f64)> = None;
        for (id, target) in &self.targets {
            let dx = target.x - camera[0];
            let dy = target.y - camera[1];
            let dz = target.z - camera[2];
            let distance = (dx * dx + dy * dy + dz * dz).sqrt();
            if distance > self.settings.max_distance { continue; }
            let angular = if distance < 1e-12 {
                0.0
            } else {
                let bearing = dx.atan2(-dz);
                let mut delta = (bearing - heading).rem_euclid(full_turn);
                if delta > half_turn { delta = full_turn - delta; }
                delta
            };
            let penalty = distance / self.settings.max_distance;
            let mut score = angular + penalty;
            if self.active != Some(*id) { score += self.settings.switch_cost; }
            if best.map_or(true, |(_, best_score)| score < best_score) {
                best = Some((*id, score));
            }
        }
        self.active = best.map(|(id, _)| id);
        Ok(self.active)
    }

    /// Release the current lock, keeping the registered targets.
    pub fn clear(&mut self) -> Result<()> {
        self.active = None;
        Ok(())
    }

    /// Advance the deterministic clock and return the current report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        finite("step dt", dt)?;
        if dt <= 0.0 {
            return Err(KeystoneError::invalid("camera target lock step dt must be positive"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": CAMERA_TARGET_LOCK_SCHEMA,
            "tick": self.tick,
            "targets": self.targets.len(),
            "active": self.active,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": CAMERA_TARGET_LOCK_SCHEMA,
            "settings": self.settings.to_json(),
            "targets": self.targets.values().map(LockTarget::to_json).collect::<Vec<_>>(),
            "active": self.active,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_i64)
            .ok_or_else(|| KeystoneError::invalid("camera target lock state needs a schema"))?;
        if schema != CAMERA_TARGET_LOCK_SCHEMA as i64 {
            return Err(KeystoneError::invalid(format!("unsupported camera target lock schema: {schema}")));
        }
        let settings = LockSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("camera target lock state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("targets").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_targets {
                return Err(KeystoneError::invalid("camera target lock targets exceed capacity"));
            }
            for entry in entries {
                runtime.add(LockTarget::from_json(entry)?)?;
            }
        }
        if let Some(active) = value.get("active") {
            if !active.is_null() {
                let id = active.as_u64()
                    .ok_or_else(|| KeystoneError::invalid("camera target lock active must be an id or null"))?;
                if !runtime.targets.contains_key(&id) {
                    return Err(KeystoneError::invalid("camera target lock active target is not registered"));
                }
                runtime.active = Some(id);
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("camera target lock state needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_distance() {
        assert!(LockSettings::new(16, 2.0, 0.0).is_err());
        assert!(LockSettings::new(16, 2.0, -1.0).is_err());
        assert!(LockSettings::new(16, 2.0, f64::NAN).is_err());
        assert!(LockSettings::new(16, 2.0, f64::INFINITY).is_err());
        assert!(LockSettings::new(0, 2.0, 50.0).is_err());
        assert!(LockSettings::new(16, -1.0, 50.0).is_err());
        assert!(LockSettings::new(16, f64::NAN, 50.0).is_err());
        assert!(LockSettings::new(16, 2.0, 50.0).is_ok());
    }

    #[test]
    fn selects_nearest_heading() {
        let mut runtime = LockRuntime::new(LockSettings::new(8, 2.0, 50.0).unwrap());
        runtime.add(LockTarget { id: 1, x: 0.0, y: 0.0, z: -10.0 }).unwrap();
        runtime.add(LockTarget { id: 2, x: 10.0, y: 0.0, z: 0.0 }).unwrap();
        assert_eq!(runtime.update([0.0, 0.0, 0.0], 0.0).unwrap(), Some(1));
        assert_eq!(runtime.active(), Some(1));
        assert!(runtime.update([f64::NAN, 0.0, 0.0], 0.0).is_err());
        assert!(runtime.update([0.0, 0.0, 0.0], f64::INFINITY).is_err());
    }
}
