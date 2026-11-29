//! Deterministic auto-exposure with replayable luminance adaptation.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable auto-exposure settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ExposureSettings {
    pub width: usize,
    pub height: usize,
    pub bins: usize,
    pub min_ev: f64,
    pub max_ev: f64,
    pub adaptation: f64,
}

impl ExposureSettings {
    pub fn new(
        width: usize, height: usize, bins: usize, min_ev: f64, max_ev: f64, adaptation: f64,
    ) -> Result<Self> {
        if width == 0 || height == 0 || !(8..=256).contains(&bins)
            || !min_ev.is_finite() || !max_ev.is_finite() || max_ev <= min_ev
            || !adaptation.is_finite() || adaptation <= 0.0 || adaptation > 1.0 {
            return Err(KeystoneError::invalid("auto-exposure settings are invalid"));
        }
        Ok(Self { width, height, bins, min_ev, max_ev, adaptation })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "width": self.width,
            "height": self.height,
            "bins": self.bins,
            "min_ev": self.min_ev,
            "max_ev": self.max_ev,
            "adaptation": self.adaptation,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("bins").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("min_ev").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("max_ev").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("adaptation").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "bins": self.bins})
    }
}

/// Fixed-step luminance histogram with temporal EV adaptation.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoExposureRuntime {
    settings: ExposureSettings,
    luminance: Vec<f32>,
    histogram: Vec<u32>,
    ev: f64,
    time: f64,
    tick: u64,
}

impl AutoExposureRuntime {
    pub fn new(settings: ExposureSettings) -> Result<Self> {
        let ev = (settings.min_ev + settings.max_ev) * 0.5;
        let texels = settings.width * settings.height;
        let bins = settings.bins;
        Ok(Self {
            settings,
            luminance: vec![0.0; texels],
            histogram: vec![0; bins],
            ev,
            time: 0.0,
            tick: 0,
        })
    }

    pub fn settings(&self) -> &ExposureSettings { &self.settings }
    pub fn luminance(&self) -> &[f32] { &self.luminance }
    pub fn histogram(&self) -> &[u32] { &self.histogram }
    pub fn ev(&self) -> f64 { self.ev }
    pub fn exposure(&self) -> f64 { 2f64.powf(-self.ev.clamp(-64.0, 64.0)) }
    pub fn time(&self) -> f64 { self.time }

    pub fn step(&mut self, time: f64) -> Result<Value> {
        if !time.is_finite() {
            return Err(KeystoneError::invalid("auto-exposure time must be finite"));
        }
        let s = &self.settings;
        let texels = s.width * s.height;
        self.luminance.resize(texels, 0.0);
        self.histogram = vec![0u32; s.bins];
        let mut weighted = 0.0f64;
        for y in 0..s.height {
            for x in 0..s.width {
                let lum = 0.5 + 0.45 * ((x as f64) * 0.11 + time).sin()
                    * ((y as f64) * 0.09).cos();
                let index = y * s.width + x;
                self.luminance[index] = lum as f32;
                let bin = (lum * s.bins as f64).floor()
                    .clamp(0.0, (s.bins - 1) as f64) as usize;
                self.histogram[bin] += 1;
                weighted += bin as f64;
            }
        }
        let mean_bin = weighted / texels as f64;
        let target_ev = s.min_ev + (s.max_ev - s.min_ev) * (mean_bin + 0.5) / s.bins as f64;
        self.ev += (target_ev - self.ev) * s.adaptation;
        self.time = time;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "luminance": self.luminance,
            "histogram": self.histogram,
            "ev": self.ev,
            "time": self.time,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = ExposureSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("auto-exposure settings required"))?,
        )?;
        let time = value.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN);
        let mut runtime = Self::new(settings)?;
        runtime.step(time)?;
        let ev = value.get("ev").and_then(Value::as_f64).unwrap_or(f64::NAN);
        if !ev.is_finite() {
            return Err(KeystoneError::invalid("auto-exposure EV must be finite"));
        }
        runtime.ev = ev;
        if let Some(luminance) = value.get("luminance").and_then(Value::as_array) {
            if !luminance.is_empty() {
                if luminance.len() != runtime.luminance.len() {
                    return Err(KeystoneError::invalid("auto-exposure luminance has wrong size"));
                }
                for (index, entry) in luminance.iter().enumerate() {
                    runtime.luminance[index] = entry.as_f64()
                        .ok_or_else(|| KeystoneError::invalid("auto-exposure luminance must be numeric"))?
                        as f32;
                }
            }
        }
        if let Some(histogram) = value.get("histogram").and_then(Value::as_array) {
            if !histogram.is_empty() {
                if histogram.len() != runtime.histogram.len() {
                    return Err(KeystoneError::invalid("auto-exposure histogram has wrong size"));
                }
                for (index, entry) in histogram.iter().enumerate() {
                    runtime.histogram[index] = entry.as_u64()
                        .ok_or_else(|| KeystoneError::invalid("auto-exposure histogram must be integral"))?
                        as u32;
                }
            }
        }
        runtime.time = time;
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "tick": self.tick,
            "ev": self.ev,
            "time": self.time,
            "bins": self.settings.bins,
            "texels": self.luminance.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_time() {
        let mut runtime = AutoExposureRuntime::new(
            ExposureSettings::new(64, 48, 64, -4.0, 4.0, 0.25).unwrap(),
        ).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
        assert!(runtime.step(f64::INFINITY).is_err());
    }

    #[test]
    fn settings_reject_invalid_adaptation() {
        assert!(ExposureSettings::new(64, 48, 64, -4.0, 4.0, 1.5).is_err());
        assert!(ExposureSettings::new(64, 48, 64, -4.0, 4.0, 0.0).is_err());
    }
}
