//! Deterministic audio reverb zones and impulse-response convolution.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// Serializable reverb zone with decay and wet mix.
#[derive(Debug, Clone, PartialEq)]
pub struct ReverbZone {
    pub id: String,
    pub center: Vec3,
    pub radius: f64,
    pub decay: f64,
    pub pre_delay: f64,
    pub wet: f64,
}

impl ReverbZone {
    pub fn new(
        id: &str, center: Vec3, radius: f64, decay: f64, pre_delay: f64, wet: f64,
    ) -> Result<Self> {
        if id.trim().is_empty() || !radius.is_finite() || radius <= 0.0
            || !decay.is_finite() || !(0.0..=1.0).contains(&decay)
            || !pre_delay.is_finite() || pre_delay < 0.0
            || !wet.is_finite() || !(0.0..=1.0).contains(&wet) {
            return Err(KeystoneError::invalid("reverb zone settings are invalid"));
        }
        center.require_finite("reverb zone center")?;
        Ok(Self { id: id.to_string(), center, radius, decay, pre_delay, wet })
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "center": self.center.as_array(), "radius": self.radius,
            "decay": self.decay, "pre_delay": self.pre_delay, "wet": self.wet})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let center = value.get("center").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("reverb zone needs a center"))?;
        if center.len() != 3 { return Err(KeystoneError::invalid("reverb center needs three axes")); }
        let number = |index: usize| center[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid("reverb center must be numeric"));
        Self::new(
            value.get("id").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("reverb zone needs an id"))?,
            Vec3::new(number(0)?, number(1)?, number(2)?),
            value.get("radius").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("reverb zone needs a radius"))?,
            value.get("decay").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("reverb zone needs a decay"))?,
            value.get("pre_delay").and_then(Value::as_f64).unwrap_or(0.0),
            value.get("wet").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("reverb zone needs a wet mix"))?,
        )
    }

    pub fn report(&self) -> Value {
        json!({"id": self.id, "radius": self.radius, "decay": self.decay, "wet": self.wet})
    }
}

/// Fixed-step reverb state with a deterministic impulse response.
#[derive(Debug, Clone, PartialEq)]
pub struct ReverbRuntime {
    sample_rate: usize,
    zones: Vec<ReverbZone>,
    impulse: Vec<f64>,
    tick: u64,
}

impl ReverbRuntime {
    pub fn new(sample_rate: usize, zones: Vec<ReverbZone>) -> Result<Self> {
        if sample_rate == 0 || zones.is_empty() {
            return Err(KeystoneError::invalid("reverb needs a sample rate and zones"));
        }
        let length = (sample_rate / 4).max(1);
        let mut impulse = Vec::with_capacity(length);
        let mut state = 0x9e3779b97f4a7c15u64;
        for index in 0..length {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let noise = ((state >> 33) as f64 / (u32::MAX as f64)) * 2.0 - 1.0;
            let envelope = (-(index as f64 / length as f64) * 5.0).exp();
            let zone_decay = zones.iter().map(|zone| zone.decay)
                .fold(0.0f64, f64::max);
            impulse.push(noise * envelope * zone_decay);
        }
        Ok(Self { sample_rate, zones, impulse, tick: 0 })
    }

    pub fn impulse(&self) -> &[f64] { &self.impulse }
    pub fn zones(&self) -> &[ReverbZone] { &self.zones }

    pub fn zone_gain(&self, listener: Vec3) -> f64 {
        self.zones.iter().map(|zone| {
            let distance = (listener - zone.center).length();
            if distance >= zone.radius { 0.0 } else { zone.wet * (1.0 - distance / zone.radius) }
        }).fold(0.0f64, f64::max)
    }

    pub fn apply(&self, input: &[f64]) -> Result<Vec<f64>> {
        if input.iter().any(|sample| !sample.is_finite()) {
            return Err(KeystoneError::invalid("reverb input must be finite"));
        }
        let mut output = vec![0.0f64; input.len()];
        for (index, sample) in input.iter().enumerate() {
            for (tap, kernel) in self.impulse.iter().enumerate() {
                if index + tap >= output.len() { break; }
                output[index + tap] += sample * kernel;
            }
        }
        Ok(output)
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("reverb step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1, "sample_rate": self.sample_rate,
            "zones": self.zones.iter().map(|zone| zone.to_json()).collect::<Vec<_>>(),
            "impulse": self.impulse, "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let zones = value.get("zones").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("reverb zones must be an array"))?
            .iter().map(ReverbZone::from_json).collect::<Result<Vec<_>>>()?;
        let mut runtime = Self::new(
            value.get("sample_rate").and_then(Value::as_u64).unwrap_or(0) as usize, zones)?;
        if let Some(impulse) = value.get("impulse").and_then(Value::as_array) {
            if impulse.len() != runtime.impulse.len() {
                return Err(KeystoneError::invalid("reverb impulse has the wrong length"));
            }
            for (index, entry) in impulse.iter().enumerate() {
                runtime.impulse[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("reverb impulse must be numeric"))?;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "zones": self.zones.len(),
            "sample_rate": self.sample_rate, "impulse_taps": self.impulse.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_step() {
        let mut runtime = ReverbRuntime::new(8000, vec![ReverbZone::new(
            "a", Vec3::ZERO, 4.0, 0.5, 0.0, 0.5).unwrap()]).unwrap();
        assert!(runtime.step(0.0).is_err());
    }

    #[test]
    fn apply_rejects_nonfinite_input() {
        let runtime = ReverbRuntime::new(8000, vec![ReverbZone::new(
            "a", Vec3::ZERO, 4.0, 0.5, 0.0, 0.5).unwrap()]).unwrap();
        assert!(runtime.apply(&[f64::NAN]).is_err());
    }
}
