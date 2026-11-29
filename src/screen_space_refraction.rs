//! Deterministic screen-space refraction with replayable offsets and tint.
//!
//! CPU-only wave: no GPU compute/present path is wired yet. The transmitted
//! ray is marched against a procedural depth proxy and the result is stored
//! as one offset pair plus an absorption tint per texel.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable screen-space refraction configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct RefractionSettings {
    pub width: usize,
    pub height: usize,
    pub max_distance: usize,
    pub ior: f64,
    pub thickness: f64,
    pub dispersion: f64,
}

impl RefractionSettings {
    pub fn new(
        width: usize, height: usize, max_distance: usize,
        ior: f64, thickness: f64, dispersion: f64,
    ) -> Result<Self> {
        if width == 0 || height == 0 || max_distance == 0
            || !ior.is_finite() || ior <= 1.0
            || !thickness.is_finite() || thickness <= 0.0
            || !dispersion.is_finite() || dispersion < 0.0 {
            return Err(KeystoneError::invalid("refraction settings are invalid"));
        }
        Ok(Self { width, height, max_distance, ior, thickness, dispersion })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "max_distance": self.max_distance, "ior": self.ior,
            "thickness": self.thickness, "dispersion": self.dispersion})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("max_distance").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("ior").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("thickness").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("dispersion").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "ior": self.ior})
    }
}

/// Normalize a 3-component proxy vector; the z component is never zero here.
fn normalize(vector: [f64; 3]) -> [f64; 3] {
    let length = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt();
    let length = if length.is_finite() && length > 0.0 { length } else { 1.0 };
    [vector[0] / length, vector[1] / length, vector[2] / length]
}

/// Fixed-step refraction state with replayable screen-space results.
#[derive(Debug, Clone, PartialEq)]
pub struct RefractionRuntime {
    settings: RefractionSettings,
    offsets: Vec<(f32, f32)>,
    tint: Vec<f32>,
    tick: u64,
}

impl RefractionRuntime {
    pub fn new(settings: RefractionSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self {
            settings,
            offsets: vec![(0.0, 0.0); texels],
            tint: vec![0.0; texels],
            tick: 0,
        })
    }

    pub fn settings(&self) -> &RefractionSettings { &self.settings }
    pub fn offsets(&self) -> &[(f32, f32)] { &self.offsets }
    pub fn tint(&self) -> &[f32] { &self.tint }

    pub fn step(&mut self) -> Result<Value> {
        let settings = self.settings.clone();
        let eta = 1.0 / settings.ior;
        for y in 0..settings.height {
            for x in 0..settings.width {
                let index = y * settings.width + x;
                let u = x as f64 / settings.width as f64;
                let v = y as f64 / settings.height as f64;
                let view = normalize([u - 0.5, v - 0.5, 1.0]);
                let normal = normalize([
                    0.2 * (u * 6.2831853).sin(),
                    0.2 * (v * 6.2831853).cos(),
                    1.0,
                ]);
                let cosi = -(view[0] * normal[0] + view[1] * normal[1] + view[2] * normal[2]);
                let k = 1.0 - eta * eta * (1.0 - cosi * cosi);
                if k < 0.0 {
                    self.offsets[index] = (0.0, 0.0);
                    self.tint[index] = 1.0;
                    continue;
                }
                let sqrt_k = k.sqrt();
                let transmitted = [
                    eta * view[0] + (eta * cosi - sqrt_k) * normal[0],
                    eta * view[1] + (eta * cosi - sqrt_k) * normal[1],
                    eta * view[2] + (eta * cosi - sqrt_k) * normal[2],
                ];
                let mut hit = false;
                for step_count in 1..=settings.max_distance {
                    let reach = step_count as f64 * settings.thickness;
                    let su = (u + transmitted[0] * reach / settings.width as f64).clamp(0.0, 1.0);
                    let sv = (v + transmitted[1] * reach / settings.height as f64).clamp(0.0, 1.0);
                    let depth = 0.5 + 0.5 * (su * 10.0).sin() * (sv * 8.0).cos();
                    let threshold = v + step_count as f64 / settings.max_distance as f64 * 0.1;
                    if depth >= threshold {
                        self.offsets[index] = ((su - u) as f32, (sv - v) as f32);
                        let absorption =
                            (-settings.thickness * step_count as f64 / settings.max_distance as f64).exp();
                        // Dispersion would scale the R/G/B offsets by
                        // [1.0, 1.0 + 0.01*d, 1.0 + 0.02*d]. This wave keeps a
                        // single offset pair, so the mean wavelength spread is
                        // folded into tint as attenuation (tint stays <= 1).
                        let scales = [
                            1.0,
                            1.0 + 0.01 * settings.dispersion,
                            1.0 + 0.02 * settings.dispersion,
                        ];
                        let mean_scale = (scales[0] + scales[1] + scales[2]) / 3.0;
                        self.tint[index] = (absorption / mean_scale) as f32;
                        hit = true;
                        break;
                    }
                }
                if !hit {
                    self.offsets[index] = (0.0, 0.0);
                    self.tint[index] = 1.0;
                }
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "offsets": self.offsets.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(),
            "tint": self.tint, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = RefractionSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("refraction settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(offsets) = value.get("offsets").and_then(Value::as_array) {
            if offsets.len() != runtime.offsets.len() {
                return Err(KeystoneError::invalid("refraction offsets have the wrong size"));
            }
            for (index, entry) in offsets.iter().enumerate() {
                let pair = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("refraction offset must be a pair"))?;
                if pair.len() != 2 {
                    return Err(KeystoneError::invalid("refraction offset needs two axes"));
                }
                runtime.offsets[index] = (
                    pair[0].as_f64().unwrap_or(0.0) as f32,
                    pair[1].as_f64().unwrap_or(0.0) as f32,
                );
            }
        }
        if let Some(tint) = value.get("tint").and_then(Value::as_array) {
            if tint.len() != runtime.tint.len() {
                return Err(KeystoneError::invalid("refraction tint has the wrong size"));
            }
            for (index, entry) in tint.iter().enumerate() {
                runtime.tint[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("refraction tint must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "ior": self.settings.ior,
            "max_distance": self.settings.max_distance, "texels": self.offsets.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_ior_one() {
        assert!(RefractionSettings::new(8, 8, 16, 1.0, 0.5, 0.1).is_err());
    }

    #[test]
    fn offsets_are_bounded() {
        let mut runtime = RefractionRuntime::new(
            RefractionSettings::new(16, 12, 16, 1.33, 0.5, 0.1).unwrap()).unwrap();
        runtime.step().unwrap();
        assert_eq!(runtime.offsets().len(), 16 * 12);
        assert!(runtime.offsets().iter().all(|(dx, dy)|
            dx.is_finite() && dy.is_finite() && dx.abs() <= 1.0 && dy.abs() <= 1.0));
        assert!(runtime.tint().iter().all(|value|
            value.is_finite() && *value >= 0.0 && *value <= 1.0));
    }
}
