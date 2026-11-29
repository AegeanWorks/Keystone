//! Deterministic advanced waveform synthesis: sine, square, saw, triangle and
//! a harmonic wavetable.
//!
//! All math is `f64` and self-contained: no audio device, no backend and no
//! GPU path. The same settings always produce the same samples and reports.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::f64::consts::PI;

const TAU: f64 = 2.0 * PI;
const MAX_FRAMES: usize = 65_536;
const DEFAULT_AMPLITUDE: f64 = 1.0;
const DEFAULT_TABLE_SIZE: usize = 64;

/// Sample generators offered by the synthesizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveformKind {
    Sine,
    Square,
    Saw,
    Triangle,
    Wavetable,
}

impl WaveformKind {
    pub fn as_str(self) -> &'static str {
        match self {
            WaveformKind::Sine => "sine",
            WaveformKind::Square => "square",
            WaveformKind::Saw => "saw",
            WaveformKind::Triangle => "triangle",
            WaveformKind::Wavetable => "wavetable",
        }
    }

    pub fn from_str(text: &str) -> Result<Self> {
        match text {
            "sine" => Ok(WaveformKind::Sine),
            "square" => Ok(WaveformKind::Square),
            "saw" => Ok(WaveformKind::Saw),
            "triangle" => Ok(WaveformKind::Triangle),
            "wavetable" => Ok(WaveformKind::Wavetable),
            _ => Err(KeystoneError::invalid("unknown waveform kind")),
        }
    }
}

/// Serializable synthesis parameters; every field is validated at construction.
#[derive(Debug, Clone, PartialEq)]
pub struct SynthSettings {
    pub kind: WaveformKind,
    pub frequency: f64,
    pub sample_rate: usize,
    pub amplitude: f64,
    pub table_size: usize,
}

impl SynthSettings {
    pub fn new(
        kind: WaveformKind,
        frequency: f64,
        sample_rate: usize,
        amplitude: f64,
        table_size: usize,
    ) -> Result<Self> {
        if sample_rate <= 1 {
            return Err(KeystoneError::invalid("synth sample rate must exceed one"));
        }
        if !frequency.is_finite() || frequency <= 0.0 || frequency >= sample_rate as f64 / 2.0 {
            return Err(KeystoneError::invalid("synth frequency must be within (0, nyquist)"));
        }
        if !amplitude.is_finite() || amplitude < 0.0 {
            return Err(KeystoneError::invalid("synth amplitude must be finite and non-negative"));
        }
        if !(16..=1024).contains(&table_size) {
            return Err(KeystoneError::invalid("synth table size must be within [16, 1024]"));
        }
        Ok(Self { kind, frequency, sample_rate, amplitude, table_size })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "kind": self.kind.as_str(),
            "frequency": self.frequency,
            "sample_rate": self.sample_rate,
            "amplitude": self.amplitude,
            "table_size": self.table_size,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let kind = WaveformKind::from_str(
            value.get("kind").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("synth settings need a kind"))?,
        )?;
        let frequency = value.get("frequency").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("synth settings need a numeric frequency"))?;
        let sample_rate = value.get("sample_rate").and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .ok_or_else(|| KeystoneError::invalid("synth settings need an integer sample rate"))?;
        let amplitude = match value.get("amplitude") {
            Some(value) => value.as_f64()
                .ok_or_else(|| KeystoneError::invalid("synth amplitude must be numeric"))?,
            None => DEFAULT_AMPLITUDE,
        };
        let table_size = match value.get("table_size") {
            Some(value) => value.as_u64().and_then(|v| usize::try_from(v).ok())
                .ok_or_else(|| KeystoneError::invalid("synth table size must be an integer"))?,
            None => DEFAULT_TABLE_SIZE,
        };
        Self::new(kind, frequency, sample_rate, amplitude, table_size)
    }

    pub fn report(&self) -> Value {
        json!({
            "kind": self.kind.as_str(),
            "frequency": self.frequency,
            "sample_rate": self.sample_rate,
        })
    }
}

/// Fixed-step synthesizer holding the replayable phase and counters.
#[derive(Debug, Clone)]
pub struct SynthRuntime {
    settings: SynthSettings,
    phase: f64,
    tick: u64,
    frames: u64,
}

impl SynthRuntime {
    pub fn new(settings: SynthSettings) -> Result<Self> {
        Ok(Self { settings, phase: 0.0, tick: 0, frames: 0 })
    }

    pub fn settings(&self) -> &SynthSettings { &self.settings }
    pub fn phase(&self) -> f64 { self.phase }

    /// Render a chunk of deterministic samples, advancing the wrapped phase.
    pub fn render(&mut self, frames: usize) -> Result<Vec<f64>> {
        if frames == 0 || frames > MAX_FRAMES {
            return Err(KeystoneError::invalid("synth frames must be within [1, 65536]"));
        }
        let increment = TAU * self.settings.frequency / self.settings.sample_rate as f64;
        let table: Vec<f64> = if self.settings.kind == WaveformKind::Wavetable {
            (0..self.settings.table_size).map(|index| {
                let base = TAU * index as f64 / self.settings.table_size as f64;
                (1..=4).map(|harmonic| (harmonic as f64 * base).sin() / harmonic as f64).sum()
            }).collect()
        } else {
            Vec::new()
        };
        let amplitude = self.settings.amplitude;
        let mut output = Vec::with_capacity(frames);
        for _ in 0..frames {
            let phase = self.phase;
            let raw = match self.settings.kind {
                WaveformKind::Sine => phase.sin(),
                WaveformKind::Square => if phase.sin() >= 0.0 { 1.0 } else { -1.0 },
                WaveformKind::Saw => 2.0 * (phase / TAU - (0.5 + phase / TAU).floor()),
                WaveformKind::Triangle => (2.0 / PI) * phase.sin().asin(),
                WaveformKind::Wavetable => {
                    let index = (phase / TAU * table.len() as f64) as usize;
                    table[index.min(table.len() - 1)]
                }
            };
            let mut sample = (raw * amplitude).clamp(-1.0, 1.0);
            if sample == 0.0 { sample = 0.0; }
            output.push(sample);
            self.phase = (phase + increment).rem_euclid(TAU);
        }
        self.frames += frames as u64;
        Ok(output)
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("synth step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "phase": self.phase,
            "tick": self.tick,
            "frames": self.frames,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = SynthSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("synth runtime needs settings"))?,
        )?;
        let phase = value.get("phase").and_then(Value::as_f64).unwrap_or(0.0);
        if !phase.is_finite() {
            return Err(KeystoneError::invalid("synth phase must be finite"));
        }
        let tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        let frames = value.get("frames").and_then(Value::as_u64).unwrap_or(0);
        Ok(Self { settings, phase: phase.rem_euclid(TAU), tick, frames })
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "kind": self.settings.kind.as_str(),
            "frames": self.frames,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_frequency() {
        assert!(SynthSettings::new(WaveformKind::Sine, 0.0, 22_050, 1.0, 64).is_err());
        assert!(SynthSettings::new(WaveformKind::Sine, -10.0, 22_050, 1.0, 64).is_err());
        assert!(SynthSettings::new(WaveformKind::Sine, 11_025.0, 22_050, 1.0, 64).is_err());
        assert!(SynthSettings::new(WaveformKind::Sine, f64::NAN, 22_050, 1.0, 64).is_err());
        assert!(SynthSettings::new(WaveformKind::Sine, 440.0, 22_050, 1.0, 64).is_ok());
    }

    #[test]
    fn saw_is_deterministic() {
        let settings = SynthSettings::new(WaveformKind::Saw, 220.0, 22_050, 0.9, 64).unwrap();
        let mut first = SynthRuntime::new(settings.clone()).unwrap();
        let mut replay = SynthRuntime::new(settings).unwrap();
        for _ in 0..3 {
            let samples = first.render(64).unwrap();
            assert_eq!(samples, replay.render(64).unwrap());
            assert!(samples.iter().all(|v| v.is_finite() && (-1.0..=1.0).contains(v)));
        }
    }
}
