//! Deterministic decal definitions, lifetimes and projection state.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Serializable projected decal definition.
#[derive(Debug, Clone, PartialEq)]
pub struct DecalDefinition {
    pub id: String,
    pub position: Vec3,
    pub size: Vec3,
    pub color: Vec3,
    pub lifetime: f64,
    pub opacity: f64,
}

impl DecalDefinition {
    pub fn new(
        id: &str, position: Vec3, size: Vec3, color: Vec3, lifetime: f64, opacity: f64,
    ) -> Result<Self> {
        if id.trim().is_empty() || !lifetime.is_finite() || lifetime <= 0.0
            || !opacity.is_finite() || opacity <= 0.0 || opacity > 1.0
            || size.x <= 0.0 || size.y <= 0.0 || size.z <= 0.0 {
            return Err(KeystoneError::invalid("decal needs valid size, lifetime and opacity"));
        }
        position.require_finite("decal position")?;
        color.require_finite("decal color")?;
        Ok(Self { id: id.to_string(), position, size, color, lifetime, opacity })
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "position": self.position.as_array(),
            "size": self.size.as_array(), "color": self.color.as_array(),
            "lifetime": self.lifetime, "opacity": self.opacity})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let vec = |key: &str| -> Result<Vec3> {
            let array = value.get(key).and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("decal vector is required"))?;
            if array.len() != 3 { return Err(KeystoneError::invalid("decal vector needs three axes")); }
            let number = |index: usize| array[index].as_f64()
                .ok_or_else(|| KeystoneError::invalid("decal vector must be numeric"));
            Ok(Vec3::new(number(0)?, number(1)?, number(2)?))
        };
        Self::new(
            value.get("id").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("decal needs an id"))?,
            vec("position")?, vec("size")?, vec("color")?,
            value.get("lifetime").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("decal needs a lifetime"))?,
            value.get("opacity").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("decal needs an opacity"))?,
        )
    }

    pub fn report(&self) -> Value {
        json!({"id": self.id, "lifetime": self.lifetime, "opacity": self.opacity})
    }
}

#[derive(Debug, Clone, PartialEq)]
struct ActiveDecal {
    id: String,
    age: f64,
}

/// Fixed-step decal runtime with replayable emission and fading.
#[derive(Debug, Clone, PartialEq)]
pub struct DecalRuntime {
    definitions: BTreeMap<String, DecalDefinition>,
    active: Vec<ActiveDecal>,
    tick: u64,
}

impl DecalRuntime {
    pub fn new(definitions: Vec<DecalDefinition>) -> Result<Self> {
        if definitions.is_empty() {
            return Err(KeystoneError::invalid("decal runtime needs a definition"));
        }
        let mut table = BTreeMap::new();
        for definition in definitions {
            if table.contains_key(&definition.id) {
                return Err(KeystoneError::invalid("decal id already exists"));
            }
            table.insert(definition.id.clone(), definition);
        }
        Ok(Self { definitions: table, active: Vec::new(), tick: 0 })
    }

    pub fn definitions(&self) -> &BTreeMap<String, DecalDefinition> { &self.definitions }

    pub fn emit(&mut self, id: &str) -> Result<()> {
        if !self.definitions.contains_key(id) {
            return Err(KeystoneError::invalid("decal definition does not exist"));
        }
        self.active.push(ActiveDecal { id: id.to_string(), age: 0.0 });
        Ok(())
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("decal step must be positive and finite"));
        }
        for decal in &mut self.active { decal.age += dt; }
        self.active.retain(|decal| {
            self.definitions.get(&decal.id).map(|def| decal.age < def.lifetime).unwrap_or(false)
        });
        self.tick += 1;
        Ok(self.report())
    }

    /// GPU-ready projection parameters with deterministic fading.
    pub fn projected(&self) -> Vec<([f64; 4], [f64; 4])> {
        let mut out = Vec::with_capacity(self.active.len());
        for decal in &self.active {
            if let Some(definition) = self.definitions.get(&decal.id) {
                let fade = 1.0 - (decal.age / definition.lifetime).clamp(0.0, 1.0);
                out.push((
                    [definition.position.x, definition.position.y,
                        definition.size.x, definition.size.z],
                    [definition.color.x, definition.color.y, definition.color.z,
                        definition.opacity * fade],
                ));
            }
        }
        out
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "definitions": self.definitions.values().map(|def| def.to_json()).collect::<Vec<_>>(),
            "active": self.active.iter().map(|decal| json!({
                "id": decal.id, "age": decal.age })).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let definitions = value.get("definitions").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("decal definitions must be an array"))?
            .iter().map(DecalDefinition::from_json).collect::<Result<Vec<_>>>()?;
        let mut runtime = Self::new(definitions)?;
        if let Some(active) = value.get("active").and_then(Value::as_array) {
            for entry in active {
                runtime.active.push(ActiveDecal {
                    id: entry.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    age: entry.get("age").and_then(Value::as_f64).unwrap_or(0.0),
                });
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "active": self.active.len(),
            "definitions": self.definitions.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_step() {
        let mut runtime = DecalRuntime::new(vec![DecalDefinition::new(
            "a", Vec3::ZERO, Vec3::ONE, Vec3::ONE, 1.0, 0.5).unwrap()]).unwrap();
        assert!(runtime.step(0.0).is_err());
    }

    #[test]
    fn emission_is_bounded_by_lifetime() {
        let mut runtime = DecalRuntime::new(vec![DecalDefinition::new(
            "a", Vec3::ZERO, Vec3::ONE, Vec3::ONE, 0.2, 0.5).unwrap()]).unwrap();
        runtime.emit("a").unwrap();
        assert_eq!(runtime.report()["active"], 1);
        runtime.step(0.3).unwrap();
        assert_eq!(runtime.report()["active"], 0);
    }
}
