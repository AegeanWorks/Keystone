//! Deterministic biquad audio filtering from the Wave 5 research report.
//!
//! RBJ cookbook coefficients, f64 math and an explicit sample-by-sample
//! state machine: no device, no audio backend and no GPU path. Identical
//! settings and inputs always produce identical output.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::f64::consts::PI;

/// Supported biquad responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    LowPass,
    HighPass,
    BandPass,
}

impl FilterKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FilterKind::LowPass => "lowpass",
            FilterKind::HighPass => "highpass",
            FilterKind::BandPass => "bandpass",
        }
    }

    pub fn from_str(text: &str) -> Result<Self> {
        match text {
            "lowpass" => Ok(FilterKind::LowPass),
            "highpass" => Ok(FilterKind::HighPass),
            "bandpass" => Ok(FilterKind::BandPass),
            _ => Err(KeystoneError::invalid("unknown filter kind")),
        }
    }
}

/// Normalized RBJ biquad coefficients (divided by a0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiquadCoefficients {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

/// Serializable filter design parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct FilterSettings {
    pub kind: FilterKind,
    pub cutoff: f64,
    pub q: f64,
    pub sample_rate: usize,
}

impl FilterSettings {
    pub fn new(kind: FilterKind, cutoff: f64, q: f64, sample_rate: usize) -> Result<Self> {
        if sample_rate <= 1 {
            return Err(KeystoneError::invalid("filter sample rate must exceed one"));
        }
        if !cutoff.is_finite() || cutoff <= 0.0 || cutoff >= (sample_rate as f64) / 2.0 {
            return Err(KeystoneError::invalid("filter cutoff must be within (0, nyquist)"));
        }
        if !q.is_finite() || q <= 0.0 {
            return Err(KeystoneError::invalid("filter Q must be positive and finite"));
        }
        Ok(Self { kind, cutoff, q, sample_rate })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "kind": self.kind.as_str(),
            "cutoff": self.cutoff,
            "q": self.q,
            "sample_rate": self.sample_rate,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let kind = FilterKind::from_str(
            value.get("kind").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("filter settings need a kind"))?,
        )?;
        let number = |key: &str| -> Result<f64> {
            value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("filter settings need numeric fields"))
        };
        let sample_rate = value.get("sample_rate").and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .ok_or_else(|| KeystoneError::invalid("filter settings need an integer sample rate"))?;
        Self::new(kind, number("cutoff")?, number("q")?, sample_rate)
    }

    pub fn report(&self) -> Value {
        json!({
            "kind": self.kind.as_str(),
            "cutoff": self.cutoff,
            "sample_rate": self.sample_rate,
        })
    }

    /// RBJ cookbook design: w0 = 2*pi*f0/fs, alpha = sin(w0)/(2*Q).
    pub fn coefficients(&self) -> Result<BiquadCoefficients> {
        let w0 = 2.0 * PI * self.cutoff / (self.sample_rate as f64);
        let alpha = w0.sin() / (2.0 * self.q);
        let c = w0.cos();
        let (b0, b1, b2) = match self.kind {
            FilterKind::LowPass => ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0),
            FilterKind::HighPass => ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0),
            FilterKind::BandPass => (alpha, 0.0, -alpha),
        };
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * c;
        let a2 = 1.0 - alpha;
        Ok(BiquadCoefficients {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        })
    }
}

/// Delay lines of the direct-form-I biquad.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BiquadState {
    pub x1: f64,
    pub x2: f64,
    pub y1: f64,
    pub y2: f64,
}

impl BiquadState {
    fn to_json(self) -> Value {
        json!({"x1": self.x1, "x2": self.x2, "y1": self.y1, "y2": self.y2})
    }

    fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> Result<f64> {
            let v = value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("filter state must be numeric"))?;
            if !v.is_finite() {
                return Err(KeystoneError::invalid("filter state must be finite"));
            }
            Ok(v)
        };
        Ok(Self {
            x1: number("x1")?,
            x2: number("x2")?,
            y1: number("y1")?,
            y2: number("y2")?,
        })
    }
}

/// Fixed-step filter runtime with hard output limiting and replayable state.
#[derive(Debug, Clone)]
pub struct FilterRuntime {
    settings: FilterSettings,
    coeff: BiquadCoefficients,
    state: BiquadState,
    tick: u64,
    frames: u64,
    clipped: u64,
}

impl FilterRuntime {
    pub fn new(settings: FilterSettings) -> Result<Self> {
        let coeff = settings.coefficients()?;
        Ok(Self { settings, coeff, state: BiquadState::default(), tick: 0, frames: 0, clipped: 0 })
    }

    pub fn settings(&self) -> &FilterSettings { &self.settings }
    pub fn state(&self) -> &BiquadState { &self.state }
    pub fn frames(&self) -> u64 { self.frames }
    pub fn clipped(&self) -> u64 { self.clipped }

    /// Filter one chunk of samples; state advances only on valid input.
    pub fn process(&mut self, samples: &[f64]) -> Result<Vec<f64>> {
        if samples.iter().any(|sample| !sample.is_finite()) {
            return Err(KeystoneError::invalid("filter input samples must be finite"));
        }
        let mut output = Vec::with_capacity(samples.len());
        for &x in samples {
            let s = &self.coeff;
            let mut y = s.b0 * x + s.b1 * self.state.x1 + s.b2 * self.state.x2
                - s.a1 * self.state.y1 - s.a2 * self.state.y2;
            self.state.x2 = self.state.x1;
            self.state.x1 = x;
            self.state.y2 = self.state.y1;
            self.state.y1 = y;
            if y < -1.0 || y > 1.0 {
                self.clipped += 1;
                y = y.clamp(-1.0, 1.0);
            }
            if y == 0.0 { y = 0.0; } // normalize -0.0
            output.push(y);
        }
        self.frames += samples.len() as u64;
        Ok(output)
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("filter step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "state": self.state.to_json(),
            "tick": self.tick,
            "frames": self.frames,
            "clipped": self.clipped,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = FilterSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("filter runtime needs settings"))?,
        )?;
        let mut runtime = Self::new(settings)?;
        runtime.state = BiquadState::from_json(
            value.get("state")
                .ok_or_else(|| KeystoneError::invalid("filter runtime needs state"))?,
        )?;
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        runtime.frames = value.get("frames").and_then(Value::as_u64).unwrap_or(0);
        runtime.clipped = value.get("clipped").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "frames": self.frames,
            "kind": self.settings.kind.as_str(),
            "cutoff": self.settings.cutoff,
            "clipped": self.clipped,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_nyquist() {
        assert!(FilterSettings::new(FilterKind::LowPass, 11025.0, 0.7071, 22050).is_err());
        assert!(FilterSettings::new(FilterKind::HighPass, 22050.0, 0.7071, 22050).is_err());
        assert!(FilterSettings::new(FilterKind::BandPass, 8000.0, 0.0, 22050).is_err());
        assert!(FilterSettings::new(FilterKind::LowPass, 8000.0, 0.7071, 22050).is_ok());
    }

    #[test]
    fn lowpass_dc_passes() {
        let mut runtime = FilterRuntime::new(
            FilterSettings::new(FilterKind::LowPass, 1000.0, 0.7071, 44100).unwrap(),
        ).unwrap();
        let output = runtime.process(&[0.5; 1024]).unwrap();
        assert!((output.last().copied().unwrap() - 0.5).abs() < 1e-6);
        assert_eq!(runtime.frames(), 1024);
    }
}
