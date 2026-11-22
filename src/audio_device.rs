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

/// Real audio output device backed by cpal (feature `audio`).
#[cfg(feature = "audio")]
pub struct CpalAudioDevice {
    _stream: cpal::Stream,
    queue: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<f32>>>,
    played: Vec<f32>,
    sample_rate: u32,
}

#[cfg(feature = "audio")]
impl CpalAudioDevice {
    /// Open the system's default output device, or `None` when unavailable.
    pub fn new() -> Option<Self> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let device = host.default_output_device()?;
        let supported = device.default_output_config().ok()?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let sample_rate = config.sample_rate;

        let queue = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new()));
        let callback_queue = queue.clone();
        let error_callback = |error: cpal::Error| {
            eprintln!("audio stream error: {error}");
        };
        let stream = match format {
            cpal::SampleFormat::F32 => device.build_output_stream(
                config.clone(),
                move |data: &mut [f32], _| {
                    let mut source = callback_queue.lock().unwrap();
                    for sample in data.iter_mut() {
                        *sample = source.pop_front().unwrap_or(0.0);
                    }
                },
                error_callback, None,
            ).ok()?,
            cpal::SampleFormat::I16 => device.build_output_stream(
                config.clone(),
                move |data: &mut [i16], _| {
                    let mut source = callback_queue.lock().unwrap();
                    for sample in data.iter_mut() {
                        let value = source.pop_front().unwrap_or(0.0).clamp(-1.0, 1.0);
                        *sample = (value * i16::MAX as f32) as i16;
                    }
                },
                error_callback, None,
            ).ok()?,
            cpal::SampleFormat::U16 => device.build_output_stream(
                config.clone(),
                move |data: &mut [u16], _| {
                    let mut source = callback_queue.lock().unwrap();
                    for sample in data.iter_mut() {
                        let value = source.pop_front().unwrap_or(0.0).clamp(0.0, 1.0);
                        *sample = (value * u16::MAX as f32) as u16;
                    }
                },
                error_callback, None,
            ).ok()?,
            _ => return None,
        };
        stream.play().ok()?;
        Some(Self { _stream: stream, queue, played: Vec::new(), sample_rate })
    }

    pub fn sample_rate(&self) -> u32 { self.sample_rate }
}

#[cfg(feature = "audio")]
impl AudioDevice for CpalAudioDevice {
    fn name(&self) -> &str { "Keystone cpal Output" }

    fn play(&mut self, buffer: &AudioBuffer) -> Result<()> {
        if buffer.sample_rate != self.sample_rate {
            return Err(KeystoneError::invalid(format!(
                "buffer rate {} does not match device rate {}", buffer.sample_rate, self.sample_rate
            )));
        }
        self.queue.lock().unwrap().extend(buffer.samples.iter().copied());
        self.played.extend_from_slice(&buffer.samples);
        Ok(())
    }

    fn output(&self) -> &[f32] { &self.played }
}

/// Machine-readable device report.
pub fn report() -> Value {
    #[cfg(feature = "audio")]
    let device_name = CpalAudioDevice::new().map(|device| device.name().to_string())
        .unwrap_or_else(|| "Keystone In-Memory Audio".to_string());
    #[cfg(not(feature = "audio"))]
    let device_name = MemoryAudioDevice::default().name().to_string();
    json!({
        "schema": 1,
        "feature": "audio",
        "device": device_name,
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

    #[cfg(feature = "audio")]
    #[test]
    fn cpal_device_plays_when_available() {
        let Some(mut device) = CpalAudioDevice::new() else {
            println!("no audio output device available; skipping cpal check");
            return;
        };
        let buffer = AudioBuffer::new(device.sample_rate(), vec![0.0, 0.25, -0.25]).unwrap();
        device.play(&buffer).unwrap();
        assert_eq!(device.output(), &[0.0, 0.25, -0.25]);
        assert!(device.name().contains("cpal"));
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
