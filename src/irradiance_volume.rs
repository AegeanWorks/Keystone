//! Deterministic irradiance volume with replayable ambient samples.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable irradiance-volume settings.
#[derive(Debug, Clone, PartialEq)]
pub struct VolumeSettings {
    pub cols: usize,
    pub rows: usize,
    pub spacing: f64,
    pub intensity: f64,
}

impl VolumeSettings {
    pub fn new(cols: usize, rows: usize, spacing: f64, intensity: f64) -> Result<Self> {
        if cols == 0 || rows == 0 || !spacing.is_finite() || spacing <= 0.0
            || !intensity.is_finite() || intensity < 0.0 {
            return Err(KeystoneError::invalid("irradiance-volume settings are invalid"));
        }
        Ok(Self { cols, rows, spacing, intensity })
    }

    pub fn to_json(&self) -> Value {
        json!({"cols": self.cols, "rows": self.rows, "spacing": self.spacing,
            "intensity": self.intensity})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("cols").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("rows").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("spacing").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("intensity").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"cols": self.cols, "rows": self.rows, "spacing": self.spacing})
    }
}

/// Fixed-step irradiance grid with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct IrradianceRuntime {
    settings: VolumeSettings,
    samples: Vec<f32>,
    tick: u64,
}

impl IrradianceRuntime {
    pub fn new(settings: VolumeSettings) -> Result<Self> {
        let cells = settings.cols * settings.rows;
        let mut runtime = Self { settings, samples: vec![0.0; cells], tick: 0 };
        runtime.step(0.0)?;
        Ok(runtime)
    }

    pub fn settings(&self) -> &VolumeSettings { &self.settings }
    pub fn samples(&self) -> &[f32] { &self.samples }

    pub fn step(&mut self, phase: f64) -> Result<Value> {
        if !phase.is_finite() {
            return Err(KeystoneError::invalid("irradiance phase must be finite"));
        }
        let s = &self.settings;
        for y in 0..s.rows {
            for x in 0..s.cols {
                let u = x as f64 / s.cols as f64 * s.spacing;
                let v = y as f64 / s.rows as f64 * s.spacing;
                let ambient = 0.5 + 0.25 * (u + phase).sin() + 0.25 * (v - phase).cos();
                self.samples[y * s.cols + x] = (ambient * s.intensity).clamp(0.0, 1.0) as f32;
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "samples": self.samples, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = VolumeSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("irradiance settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(samples) = value.get("samples").and_then(Value::as_array) {
            if samples.len() != runtime.samples.len() {
                return Err(KeystoneError::invalid("irradiance samples have wrong size"));
            }
            for (index, entry) in samples.iter().enumerate() {
                runtime.samples[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("irradiance samples must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "spacing": self.settings.spacing,
            "cells": self.samples.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_nonfinite_phase() {
        let mut runtime = IrradianceRuntime::new(
            VolumeSettings::new(4, 4, 0.5, 1.0).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
    }

    #[test]
    fn settings_reject_zero_spacing() {
        assert!(VolumeSettings::new(4, 4, 0.0, 1.0).is_err());
    }
}
