//! Deterministic temporal upscaling with replayable jitter and history.
//!
//! CPU-only wave: a low-resolution frame is bilinearly upsampled with a
//! deterministic Halton offset, blended against a target-resolution history
//! buffer, and exposed as a schema-1 snapshot for exact replay.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable temporal upscaling settings.
#[derive(Debug, Clone, PartialEq)]
pub struct UpscaleSettings {
    pub source_width: usize,
    pub source_height: usize,
    pub target_width: usize,
    pub target_height: usize,
    pub sharpness: f64,
    pub history_blend: f64,
    pub jitter_scale: f64,
}

impl UpscaleSettings {
    pub fn new(
        source_width: usize,
        source_height: usize,
        target_width: usize,
        target_height: usize,
        sharpness: f64,
        history_blend: f64,
        jitter_scale: f64,
    ) -> Result<Self> {
        if source_width == 0
            || source_height == 0
            || target_width == 0
            || target_height == 0
            || target_width < source_width
            || target_height < source_height
            || !sharpness.is_finite()
            || !(0.0..=1.0).contains(&sharpness)
            || !history_blend.is_finite()
            || history_blend < 0.0
            || history_blend >= 1.0
            || !jitter_scale.is_finite()
            || jitter_scale < 0.0
        {
            return Err(KeystoneError::invalid("temporal upscale settings are invalid"));
        }
        Ok(Self {
            source_width,
            source_height,
            target_width,
            target_height,
            sharpness,
            history_blend,
            jitter_scale,
        })
    }

    fn scale(&self) -> f64 {
        self.target_width as f64 / self.source_width as f64
    }

    pub fn to_json(&self) -> Value {
        json!({
            "source_width": self.source_width,
            "source_height": self.source_height,
            "target_width": self.target_width,
            "target_height": self.target_height,
            "sharpness": self.sharpness,
            "history_blend": self.history_blend,
            "jitter_scale": self.jitter_scale,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("source_width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("source_height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("target_width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("target_height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("sharpness").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("history_blend").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("jitter_scale").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "source_width": self.source_width,
            "target_width": self.target_width,
            "scale": self.scale(),
        })
    }
}

/// Radical-inverse (Halton) sequence value, one-based as required by the
/// temporal jitter contract.
fn halton(index: usize, base: usize) -> f64 {
    let mut value = 0.0;
    let mut fraction = 1.0 / base as f64;
    let mut remaining = index;
    while remaining > 0 {
        value += fraction * (remaining % base) as f64;
        remaining /= base;
        fraction /= base as f64;
    }
    value
}

/// Clamp-to-edge bilinear fetch in f64 arithmetic, rounded once on store.
fn bilinear(buffer: &[f32], width: usize, height: usize, x: f64, y: f64) -> f32 {
    let x = x.clamp(0.0, (width - 1) as f64);
    let y = y.clamp(0.0, (height - 1) as f64);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = x - x0 as f64;
    let fy = y - y0 as f64;
    let top = (1.0 - fx) * buffer[y0 * width + x0] as f64
        + fx * buffer[y0 * width + x1] as f64;
    let bottom = (1.0 - fx) * buffer[y1 * width + x0] as f64
        + fx * buffer[y1 * width + x1] as f64;
    ((1.0 - fy) * top + fy * bottom) as f32
}

fn restore(values: Option<&Vec<Value>>, target: &mut [f32], label: &str) -> Result<()> {
    let Some(values) = values else { return Ok(()); };
    if values.len() != target.len() {
        return Err(KeystoneError::invalid(format!("upscale {} has wrong size", label)));
    }
    for (slot, entry) in target.iter_mut().zip(values) {
        let value = entry
            .as_f64()
            .ok_or_else(|| KeystoneError::invalid(format!("upscale {} must be numeric", label)))?;
        if !value.is_finite() {
            return Err(KeystoneError::invalid(format!("upscale {} must be finite", label)));
        }
        *slot = value as f32;
    }
    Ok(())
}

/// Fixed-step temporal upscaler with deterministic, replayable accumulation.
#[derive(Debug, Clone, PartialEq)]
pub struct UpscaleRuntime {
    settings: UpscaleSettings,
    resolved: Vec<f32>,
    history: Vec<f32>,
    tick: u64,
}

impl UpscaleRuntime {
    pub fn new(settings: UpscaleSettings) -> Result<Self> {
        let texels = settings.target_width * settings.target_height;
        Ok(Self {
            settings,
            resolved: vec![0.0; texels],
            history: vec![0.0; texels],
            tick: 0,
        })
    }

    pub fn settings(&self) -> &UpscaleSettings { &self.settings }
    pub fn resolved(&self) -> &[f32] { &self.resolved }
    pub fn history(&self) -> &[f32] { &self.history }
    pub fn scale(&self) -> f64 { self.settings.scale() }

    pub fn step(&mut self, frame: &[f32]) -> Result<Value> {
        let expected = self.settings.source_width * self.settings.source_height;
        if frame.len() != expected || frame.iter().any(|value| !value.is_finite()) {
            return Err(KeystoneError::invalid(
                "upscale frame must be finite and match source dimensions",
            ));
        }

        let scale = self.scale();
        let sequence = ((self.tick % 8) + 1) as usize;
        let jitter_x = (halton(sequence, 2) - 0.5) * self.settings.jitter_scale;
        let jitter_y = (halton(sequence, 3) - 0.5) * self.settings.jitter_scale;
        let source_width = self.settings.source_width;
        let source_height = self.settings.source_height;
        let target_width = self.settings.target_width;
        let target_height = self.settings.target_height;
        let blend = self.settings.history_blend;
        let sharpness = self.settings.sharpness;

        for target_y in 0..target_height {
            for target_x in 0..target_width {
                let source_x = (target_x as f64 + 0.5) / scale - 0.5 + jitter_x;
                let source_y = (target_y as f64 + 0.5) / scale - 0.5 + jitter_y;
                let current = bilinear(frame, source_width, source_height, source_x, source_y);

                // History is stored at target resolution; sample the same
                // continuous image position in target-space coordinates.
                let history_x = target_x as f64 + jitter_x * scale;
                let history_y = target_y as f64 + jitter_y * scale;
                let previous = bilinear(
                    &self.history, target_width, target_height, history_x, history_y,
                );
                let accumulated = previous as f64 * blend + current as f64 * (1.0 - blend);

                // Sharpness mixes the accumulated sample toward the 3x3 mean of
                // the upsampled current frame around this target texel.
                let mut local_sum = 0.0;
                for offset_y in -1isize..=1 {
                    for offset_x in -1isize..=1 {
                        let neighbour_x = (target_x as isize + offset_x) as f64;
                        let neighbour_y = (target_y as isize + offset_y) as f64;
                        local_sum += bilinear(
                            frame,
                            source_width,
                            source_height,
                            (neighbour_x + 0.5) / scale - 0.5 + jitter_x,
                            (neighbour_y + 0.5) / scale - 0.5 + jitter_y,
                        ) as f64;
                    }
                }
                let local_mean = local_sum / 9.0;
                let value = (accumulated * (1.0 - sharpness) + local_mean * sharpness) as f32;

                let index = target_y * target_width + target_x;
                self.resolved[index] = value;
                self.history[index] = value;
            }
        }

        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "resolved": self.resolved,
            "history": self.history,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = UpscaleSettings::from_json(
            value
                .get("settings")
                .ok_or_else(|| KeystoneError::invalid("upscale settings required"))?,
        )?;
        let mut runtime = Self::new(settings)?;
        restore(
            value.get("resolved").and_then(Value::as_array),
            &mut runtime.resolved,
            "resolved",
        )?;
        restore(
            value.get("history").and_then(Value::as_array),
            &mut runtime.history,
            "history",
        )?;
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "scale": self.scale(),
            "texels": self.resolved.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_scale() {
        assert!(UpscaleSettings::new(64, 48, 32, 24, 0.2, 0.9, 1.0).is_err());
        assert!(UpscaleSettings::new(0, 24, 64, 48, 0.2, 0.9, 1.0).is_err());
    }

    #[test]
    fn halton_is_deterministic() {
        assert_eq!(halton(1, 2), halton(1, 2));
        assert_eq!(halton(3, 2), 0.75);
        assert!((halton(1, 3) - 1.0 / 3.0).abs() < 1e-12);
        assert!((halton(2, 3) - 2.0 / 3.0).abs() < 1e-12);
    }
}
