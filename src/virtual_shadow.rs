//! Deterministic virtual shadow atlas settings and light/page assignment.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::physics::AABB;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Serializable virtual shadow map configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualShadowSettings {
    pub atlas_size: u32,
    pub page_size: u32,
    pub max_lights: usize,
    pub bias: f64,
}

impl VirtualShadowSettings {
    pub fn new(atlas_size: u32, page_size: u32, max_lights: usize, bias: f64) -> Result<Self> {
        if atlas_size == 0 || page_size == 0 || max_lights == 0
            || !bias.is_finite() || bias < 0.0 || page_size > atlas_size {
            return Err(KeystoneError::invalid("virtual shadow settings are invalid"));
        }
        Ok(Self { atlas_size, page_size, max_lights, bias })
    }

    pub fn to_json(&self) -> Value {
        json!({"atlas_size": self.atlas_size, "page_size": self.page_size,
            "max_lights": self.max_lights, "bias": self.bias})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("atlas_size").and_then(Value::as_u64).unwrap_or(0) as u32,
            value.get("page_size").and_then(Value::as_u64).unwrap_or(0) as u32,
            value.get("max_lights").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("bias").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"atlas_size": self.atlas_size, "page_size": self.page_size,
            "max_lights": self.max_lights})
    }
}

/// One bounded light requesting virtual shadow pages.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowLight {
    pub id: u64,
    pub center: Vec3,
    pub radius: f64,
    pub intensity: f64,
}

impl ShadowLight {
    pub fn new(id: u64, center: Vec3, radius: f64, intensity: f64) -> Result<Self> {
        center.require_finite("shadow light center")?;
        if !radius.is_finite() || radius <= 0.0 || !intensity.is_finite() || intensity < 0.0 {
            return Err(KeystoneError::invalid("shadow light needs finite radius and intensity"));
        }
        Ok(Self { id, center, radius, intensity })
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "center": self.center.as_array(),
            "radius": self.radius, "intensity": self.intensity})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let center = value.get("center").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("shadow light needs a center"))?;
        if center.len() != 3 { return Err(KeystoneError::invalid("shadow center needs three axes")); }
        let number = |index: usize| center[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid("shadow center must be numeric"));
        Self::new(
            value.get("id").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("shadow light needs an id"))?,
            Vec3::new(number(0)?, number(1)?, number(2)?),
            value.get("radius").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("shadow light needs a radius"))?,
            value.get("intensity").and_then(Value::as_f64).unwrap_or(1.0),
        )
    }
}

/// Serializable page assignments produced by deterministic caster culling.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualShadowRuntime {
    settings: VirtualShadowSettings,
    lights: Vec<ShadowLight>,
    pages: BTreeMap<u64, Vec<u64>>,
    tick: u64,
}

impl VirtualShadowRuntime {
    pub fn new(settings: VirtualShadowSettings, lights: Vec<ShadowLight>) -> Result<Self> {
        if lights.is_empty() || lights.len() > settings.max_lights {
            return Err(KeystoneError::invalid("shadow light count is invalid"));
        }
        let mut ids = std::collections::BTreeSet::new();
        for light in &lights {
            if !ids.insert(light.id) {
                return Err(KeystoneError::invalid("shadow light ids must be unique"));
            }
        }
        Ok(Self { settings, lights, pages: BTreeMap::new(), tick: 0 })
    }

    pub fn lights(&self) -> &[ShadowLight] { &self.lights }

    /// Assign caster indices to every light by radius, in stable light order.
    pub fn assign(&mut self, casters: &[AABB]) -> Result<Value> {
        self.pages.clear();
        for light in &self.lights {
            let assigned = casters.iter().enumerate()
                .filter(|(_, box_)| (box_.center - light.center).length() <= light.radius)
                .map(|(index, _)| index as u64)
                .collect::<Vec<_>>();
            self.pages.insert(light.id, assigned);
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1, "settings": self.settings.to_json(),
            "lights": self.lights.iter().map(|light| light.to_json()).collect::<Vec<_>>(),
            "pages": self.pages, "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = VirtualShadowSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("shadow settings required"))?)?;
        let lights = value.get("lights").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("shadow lights must be an array"))?
            .iter().map(ShadowLight::from_json).collect::<Result<Vec<_>>>()?;
        let mut runtime = Self::new(settings, lights)?;
        if let Some(pages) = value.get("pages").and_then(Value::as_object) {
            for (id, entries) in pages {
                let light_id = id.parse::<u64>()
                    .map_err(|_| KeystoneError::invalid("shadow page key must be numeric"))?;
                let assigned = entries.as_array()
                    .ok_or_else(|| KeystoneError::invalid("shadow pages must be an array"))?
                    .iter().filter_map(|entry| entry.as_u64()).collect();
                runtime.pages.insert(light_id, assigned);
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "tick": self.tick, "lights": self.lights.len(),
            "pages": self.lights.iter().map(|light|
                self.pages.get(&light.id).map(Vec::len).unwrap_or(0)).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_too_many_lights() {
        let settings = VirtualShadowSettings::new(64, 16, 1, 0.0).unwrap();
        let lights = vec![
            ShadowLight::new(1, Vec3::ZERO, 1.0, 1.0).unwrap(),
            ShadowLight::new(2, Vec3::RIGHT, 1.0, 1.0).unwrap(),
        ];
        assert!(VirtualShadowRuntime::new(settings, lights).is_err());
    }
}
