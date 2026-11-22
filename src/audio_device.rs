//! Opt-in audio device tier (`--features audio`).
//!
//! The default engine mixes audio offline for deterministic replay. This
//! module defines the device boundary and ships an in-memory implementation;
//! a real cpal backend can implement [`AudioDevice`] without touching mixer
//! logic or replay hashes.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// One mono PCM buffer at a fixed sample rate.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

impl AudioBuffer {
    pub fn new(sample_rate: u32, samples: Vec<f32>) -> Result<Self> {
        if sample_rate == 0 { return Err(KeystoneError::invalid("sample rate must be positive")); }
        if samples.iter().any(|sample| !sample.is_finite() || !(-1.0..=1.0).contains(sample)) {
            return Err(KeystoneError::invalid("samples must be finite and within [-1, 1]"));
        }
        Ok(Self { sample_rate, samples })
    }

    pub fn duration_seconds(&self) -> f64 {
        self.samples.len() as f64 / self.sample_rate as f64
    }
}

/// Pluggable audio output device.
pub trait AudioDevice {
    fn name(&self) -> &str;
    fn play(&mut self, buffer: &AudioBuffer) -> Result<()>;
    fn output(&self) -> &[f32];
}

/// In-memory device accumulating every played buffer in order.
#[derive(Debug, Clone, Default)]
pub struct MemoryAudioDevice {
    output: Vec<f32>,
}

impl AudioDevice for MemoryAudioDevice {
    fn name(&self) -> &str { "Keystone In-Memory Audio" }

    fn play(&mut self, buffer: &AudioBuffer) -> Result<()> {
        self.output.extend_from_slice(&buffer.samples);
        Ok(())
    }

    fn output(&self) -> &[f32] { &self.output }
}

/// Machine-readable device report.
pub fn report() -> Value {
    json!({
        "schema": 1,
        "feature": "audio",
        "device": MemoryAudioDevice::default().name(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_device_accumulates_samples() {
        let mut device = MemoryAudioDevice::default();
        device.play(&AudioBuffer::new(44100, vec![0.0, 0.5, -0.5]).unwrap()).unwrap();
        device.play(&AudioBuffer::new(44100, vec![1.0]).unwrap()).unwrap();
        assert_eq!(device.output(), &[0.0, 0.5, -0.5, 1.0]);
        assert_eq!(report()["feature"], "audio");
    }

    #[test]
    fn audio_buffers_are_validated() {
        assert!(AudioBuffer::new(0, vec![]).is_err());
        assert!(AudioBuffer::new(44100, vec![2.0]).is_err());
        assert!(AudioBuffer::new(44100, vec![f32::NAN]).is_err());
        let buffer = AudioBuffer::new(2, vec![0.0, 1.0]).unwrap();
        assert_eq!(buffer.duration_seconds(), 1.0);
    }
}
