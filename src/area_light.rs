//! Deterministic rectangular area lights with a replayable CPU irradiance pass.
//!
//! Wave 7 is CPU-only: no GPU backend participates. Each emitter is integrated
//! with a fixed golden-ratio sample sequence onto a flat z=0 receiver grid, so
//! identical inputs always produce identical irradiance texels.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// A single rectangular emitter, oriented by its normal and tangent frame.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaLight {
    pub id: u32,
    pub center: [f64; 3],
    pub normal: [f64; 3],
    pub tangent: [f64; 3],
    pub half_width: f64,
    pub half_height: f64,
    pub intensity: f64,
}

impl AreaLight {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "center": self.center,
            "normal": self.normal,
            "tangent": self.tangent,
            "half_width": self.half_width,
            "half_height": self.half_height,
            "intensity": self.intensity,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        fn vec3(value: &Value, key: &str) -> Result<[f64; 3]> {
            let array = value.get(key).and_then(Value::as_array).ok_or_else(|| {
                KeystoneError::invalid(format!("area light {} must be an array", key))
            })?;
            if array.len() != 3 {
                return Err(KeystoneError::invalid(format!(
                    "area light {} must have three components", key)));
            }
            let mut out = [0.0; 3];
            for (slot, entry) in out.iter_mut().zip(array.iter()) {
                *slot = entry.as_f64().ok_or_else(|| {
                    KeystoneError::invalid(format!("area light {} must be numeric", key))
                })?;
            }
            Ok(out)
        }

        Ok(Self {
            id: value.get("id").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("area light id required"))? as u32,
            center: vec3(value, "center")?,
            normal: vec3(value, "normal")?,
            tangent: vec3(value, "tangent")?,
            half_width: value.get("half_width").and_then(Value::as_f64).unwrap_or(f64::NAN),
            half_height: value.get("half_height").and_then(Value::as_f64).unwrap_or(f64::NAN),
            intensity: value.get("intensity").and_then(Value::as_f64).unwrap_or(f64::NAN),
        })
    }
}

/// Serializable receiver-grid settings for the area-light pass.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaLightSettings {
    pub width: usize,
    pub height: usize,
    pub samples: usize,
}

impl AreaLightSettings {
    pub fn new(width: usize, height: usize, samples: usize) -> Result<Self> {
        if width == 0 || height == 0 || !(4..=32).contains(&samples) {
            return Err(KeystoneError::invalid("area light settings are invalid"));
        }
        Ok(Self { width, height, samples })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "samples": self.samples})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("samples").and_then(Value::as_u64).unwrap_or(0) as usize,
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "samples": self.samples})
    }
}

/// Fixed-step, replayable area-light irradiance accumulator.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaLightRuntime {
    settings: AreaLightSettings,
    lights: Vec<AreaLight>,
    irradiance: Vec<f32>,
    tick: u64,
}

impl AreaLightRuntime {
    pub fn new(settings: AreaLightSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self {
            settings,
            lights: Vec::new(),
            irradiance: vec![0.0; texels],
            tick: 0,
        })
    }

    pub fn settings(&self) -> &AreaLightSettings { &self.settings }
    pub fn lights(&self) -> &[AreaLight] { &self.lights }
    pub fn irradiance(&self) -> &[f32] { &self.irradiance }

    /// Adds an emitter with finite, positive extents and a unique id.
    pub fn add_light(&mut self, light: AreaLight) -> Result<()> {
        if !light.half_width.is_finite() || !light.half_height.is_finite()
            || light.half_width <= 0.0 || light.half_height <= 0.0 {
            return Err(KeystoneError::invalid(
                "area light extents must be finite and greater than zero"));
        }
        if self.lights.iter().any(|existing| existing.id == light.id) {
            return Err(KeystoneError::invalid("duplicate area light id"));
        }
        self.lights.push(light);
        Ok(())
    }

    /// Integrates every emitter into every texel and advances the tick.
    pub fn step(&mut self) -> Result<Value> {
        let width = self.settings.width;
        let height = self.settings.height;
        let samples = self.settings.samples;

        // bitangent = normalize(cross(normal, tangent)), computed once per light.
        // A degenerate frame falls back to a stable axis so the buffer stays finite.
        let bitangents: Vec<[f64; 3]> = self.lights.iter().map(|light| {
            let x = light.normal[1] * light.tangent[2] - light.normal[2] * light.tangent[1];
            let y = light.normal[2] * light.tangent[0] - light.normal[0] * light.tangent[2];
            let z = light.normal[0] * light.tangent[1] - light.normal[1] * light.tangent[0];
            let length = (x * x + y * y + z * z).sqrt();
            if length > 1e-12 { [x / length, y / length, z / length] } else { [0.0, 1.0, 0.0] }
        }).collect();

        for y in 0..height {
            for x in 0..width {
                let surface_x = x as f64 / width as f64;
                let surface_y = y as f64 / height as f64;
                let mut energy = 0.0;

                for (light, bitangent) in self.lights.iter().zip(bitangents.iter()) {
                    for sample in 0..samples {
                        let u = ((sample + 1) as f64 * 0.618033988749895).fract();
                        let v = ((sample + 1) as f64 * 0.4142135623730951).fract();
                        let along = (2.0 * u - 1.0) * light.half_width;
                        let across = (2.0 * v - 1.0) * light.half_height;
                        let px = light.center[0] + light.tangent[0] * along + bitangent[0] * across;
                        let py = light.center[1] + light.tangent[1] * along + bitangent[1] * across;
                        let pz = light.center[2] + light.tangent[2] * along + bitangent[2] * across;

                        let lx = px - surface_x;
                        let ly = py - surface_y;
                        let lz = pz; // receiver sits at z=0
                        let distance = (lx * lx + ly * ly + lz * lz).sqrt();
                        if distance < 1e-6 { continue; }

                        let ndl = (lz / distance).max(0.0);
                        let lnd = (-(light.normal[0] * lx + light.normal[1] * ly
                            + light.normal[2] * lz) / distance).max(0.0);
                        let falloff = 1.0 / (1.0 + distance * distance);
                        energy += light.intensity * ndl * lnd * falloff / samples as f64;
                    }
                }
                self.irradiance[y * width + x] = energy.clamp(0.0, 1.0) as f32;
            }
        }

        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        let lights: Vec<Value> = self.lights.iter().map(|light| light.to_json()).collect();
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "lights": lights,
            "irradiance": self.irradiance,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = AreaLightSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("area light settings required"))?)?;
        let mut runtime = Self::new(settings)?;

        if let Some(lights) = value.get("lights").and_then(Value::as_array) {
            runtime.lights.clear();
            for entry in lights {
                runtime.add_light(AreaLight::from_json(entry)?)?;
            }
        }
        if let Some(irradiance) = value.get("irradiance").and_then(Value::as_array) {
            if irradiance.len() != runtime.irradiance.len() {
                return Err(KeystoneError::invalid("area light irradiance has wrong size"));
            }
            for (slot, entry) in runtime.irradiance.iter_mut().zip(irradiance.iter()) {
                *slot = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("area light irradiance must be numeric"))?
                    as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "lights": self.lights.len(),
            "samples": self.settings.samples,
            "texels": self.irradiance.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_samples() {
        assert!(AreaLightSettings::new(64, 48, 2).is_err());
        assert!(AreaLightSettings::new(64, 48, 33).is_err());
        assert!(AreaLightSettings::new(0, 48, 8).is_err());
        assert!(AreaLightSettings::new(64, 48, 4).is_ok());
        assert!(AreaLightSettings::new(64, 48, 32).is_ok());
    }

    #[test]
    fn light_reject_zero_extent() {
        let mut runtime = AreaLightRuntime::new(AreaLightSettings::new(4, 4, 4).unwrap()).unwrap();
        let mut light = AreaLight {
            id: 1,
            center: [0.5, 0.5, 1.0],
            normal: [0.0, 0.0, -1.0],
            tangent: [1.0, 0.0, 0.0],
            half_width: 0.0,
            half_height: 0.25,
            intensity: 1.0,
        };
        assert!(runtime.add_light(light.clone()).is_err());
        light.half_width = 0.25;
        assert!(runtime.add_light(light.clone()).is_ok());
        assert!(runtime.add_light(light).is_err());
    }
}
