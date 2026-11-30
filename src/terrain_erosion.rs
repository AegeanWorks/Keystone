//! Deterministic terrain thermal/hydraulic-lite erosion (CPU only).
//!
//! Heights relax towards the average of their four orthogonal neighbours in
//! Jacobi order: every pass reads from a snapshot, so cell update order cannot
//! change the result. All arithmetic uses fixed, finite f64 values converted
//! once to f32 for storage, so two runtimes with identical settings replay
//! bit-identically.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable settings for the CPU-only erosion solver.
#[derive(Debug, Clone, PartialEq)]
pub struct ErosionSettings {
    pub width: usize,
    pub height: usize,
    pub iterations: usize,
    pub strength: f64,
    pub capacity: f64,
}

impl ErosionSettings {
    pub fn new(
        width: usize,
        height: usize,
        iterations: usize,
        strength: f64,
        capacity: f64,
    ) -> Result<Self> {
        if !(2..=128).contains(&width)
            || !(2..=128).contains(&height)
            || !(1..=64).contains(&iterations)
            || !strength.is_finite() || strength <= 0.0 || strength > 100.0
            || !capacity.is_finite() || capacity <= 0.0 || capacity > 100.0 {
            return Err(KeystoneError::invalid("erosion settings are invalid"));
        }
        Ok(Self { width, height, iterations, strength, capacity })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "width": self.width,
            "height": self.height,
            "iterations": self.iterations,
            "strength": self.strength,
            "capacity": self.capacity,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("iterations").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("strength").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("capacity").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "width": self.width,
            "height": self.height,
            "iterations": self.iterations,
        })
    }
}

/// Fixed-step CPU erosion field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct ErosionRuntime {
    settings: ErosionSettings,
    heights: Vec<f32>,
    tick: u64,
}

impl ErosionRuntime {
    pub fn new(settings: ErosionSettings) -> Result<Self> {
        let cells = settings.width * settings.height;
        let mut raw = Vec::with_capacity(cells);
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        for y in 0..settings.height {
            for x in 0..settings.width {
                let fx = x as f64;
                let fy = y as f64;
                let value = (fx * 0.17).sin() * (fy * 0.11).cos()
                    + 0.5 * ((fx + fy) * 0.07).sin()
                    + 0.25 * (fx * 0.05 - fy * 0.09).cos();
                raw.push(value);
                min = min.min(value);
                max = max.max(value);
            }
        }
        let span = max - min;
        let heights = raw.iter().map(|value| {
            let normalized = if span > 0.0 { (value - min) / span } else { 0.5 };
            normalized.clamp(0.0, 1.0) as f32
        }).collect();
        Ok(Self { settings, heights, tick: 0 })
    }

    pub fn settings(&self) -> &ErosionSettings { &self.settings }
    pub fn heights(&self) -> &[f32] { &self.heights }

    /// Advance one tick: the configured number of Jacobi passes over the
    /// interior cells. Border cells are left untouched.
    pub fn step(&mut self) -> Result<Value> {
        let width = self.settings.width;
        let height = self.settings.height;
        let strength = self.settings.strength;
        let capacity = self.settings.capacity;
        for _ in 0..self.settings.iterations {
            let snapshot = self.heights.clone();
            let mut next_heights = snapshot.clone();
            for y in 1..height - 1 {
                for x in 1..width - 1 {
                    let index = y * width + x;
                    let average = (snapshot[index - 1] as f64
                        + snapshot[index + 1] as f64
                        + snapshot[index - width] as f64
                        + snapshot[index + width] as f64) * 0.25;
                    let current = snapshot[index] as f64;
                    let delta = ((average - current) * strength).clamp(-capacity, capacity);
                    let next = (current + delta).max(0.0).min(1.0) as f32;
                    next_heights[index] = next;
                }
            }
            if next_heights.iter().any(|height| !height.is_finite()) {
                return Err(KeystoneError::state("erosion produced a non-finite height"));
            }
            self.heights = next_heights;
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "heights": self.heights,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("erosion snapshot needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported erosion schema: {schema}")));
        }
        let settings = ErosionSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("erosion settings required"))?,
        )?;
        let mut runtime = Self::new(settings)?;
        let heights = value.get("heights").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("erosion heights required"))?;
        if heights.len() != runtime.heights.len() {
            return Err(KeystoneError::invalid("erosion height array has wrong size"));
        }
        for (target, source) in runtime.heights.iter_mut().zip(heights.iter()) {
            let height = source.as_f64()
                .ok_or_else(|| KeystoneError::invalid("erosion height must be numeric"))?;
            if !height.is_finite() || height < 0.0 || height > f32::MAX as f64 {
                return Err(KeystoneError::invalid(
                    "erosion height must be finite and non-negative"));
            }
            *target = height as f32;
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("erosion tick required"))?;
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        let mut sum = 0.0;
        for height in &self.heights {
            let value = *height as f64;
            min = min.min(value);
            max = max.max(value);
            sum += value;
        }
        json!({
            "schema": 1,
            "tick": self.tick,
            "cells": self.heights.len(),
            "min": min,
            "max": max,
            "mean": sum / self.heights.len() as f64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_dims() {
        assert!(ErosionSettings::new(1, 16, 4, 0.2, 0.05).is_err());
        assert!(ErosionSettings::new(16, 1, 4, 0.2, 0.05).is_err());
        assert!(ErosionSettings::new(129, 16, 4, 0.2, 0.05).is_err());
        assert!(ErosionSettings::new(16, 129, 4, 0.2, 0.05).is_err());
        assert!(ErosionSettings::new(16, 16, 0, 0.2, 0.05).is_err());
        assert!(ErosionSettings::new(16, 16, 65, 0.2, 0.05).is_err());
        assert!(ErosionSettings::new(16, 16, 4, f64::NAN, 0.05).is_err());
        assert!(ErosionSettings::new(16, 16, 4, 0.0, 0.05).is_err());
        assert!(ErosionSettings::new(16, 16, 4, 0.2, f64::INFINITY).is_err());
        assert!(ErosionSettings::new(16, 16, 4, 0.2, 0.0).is_err());
        assert!(ErosionSettings::new(2, 2, 1, 0.2, 0.05).is_ok());
        assert!(ErosionSettings::new(128, 128, 64, 0.2, 0.05).is_ok());
    }

    #[test]
    fn erosion_is_deterministic() {
        let settings = ErosionSettings::new(16, 16, 4, 0.2, 0.05).unwrap();
        let mut first = ErosionRuntime::new(settings.clone()).unwrap();
        let mut second = ErosionRuntime::new(settings).unwrap();
        assert_eq!(first.to_json(), second.to_json());
        for _ in 0..3 {
            assert_eq!(first.step().unwrap(), second.step().unwrap());
        }
        assert_eq!(first.to_json(), second.to_json());
        let replay = ErosionRuntime::from_json(&first.to_json()).unwrap();
        assert_eq!(replay.to_json(), first.to_json());
        assert_eq!(replay.report(), first.report());
    }
}
