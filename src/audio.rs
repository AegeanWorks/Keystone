//! Deterministic mono PCM clips, synthesis and a named-bus mixer.
//! Port of `keystone.audio`.

use crate::error::{KeystoneError, Result};
use crate::py_random::PyRandom;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::f64::consts::PI;

pub const SAMPLE_RATE: usize = 22050;
pub const MIN_PITCH: f64 = 1e-4;

/// Immutable mono PCM clip in `[-1, 1]` with a fixed sample rate.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioClip {
    pub samples: Vec<f64>,
    pub sample_rate: usize,
    pub name: String,
}

impl AudioClip {
    pub fn new(samples: Vec<f64>, sample_rate: usize, name: &str) -> Result<Self> {
        if sample_rate == 0 { return Err(KeystoneError::invalid("sample rate must be a positive integer")); }
        if name.trim().is_empty() { return Err(KeystoneError::invalid("clip name must be non-blank")); }
        for sample in &samples {
            if !sample.is_finite() || !(-1.0..=1.0).contains(sample) {
                return Err(KeystoneError::invalid("samples must be finite and within [-1, 1]"));
            }
        }
        Ok(Self { samples, sample_rate, name: name.to_string() })
    }

    pub fn silence() -> Self { Self { samples: Vec::new(), sample_rate: SAMPLE_RATE, name: "silence".to_string() } }
    pub fn duration(&self) -> f64 {
        if self.samples.is_empty() { 0.0 } else { self.samples.len() as f64 / self.sample_rate as f64 }
    }

    pub fn with_gain(&self, gain: f64) -> Result<Self> {
        if !gain.is_finite() || gain < 0.0 { return Err(KeystoneError::invalid("gain must be non-negative")); }
        Self::new(
            self.samples.iter().map(|sample| (*sample * gain).clamp(-1.0, 1.0)).collect(),
            self.sample_rate, &self.name,
        )
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "name": self.name, "sample_rate": self.sample_rate, "samples": self.samples})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("audio clip document must be a mapping"))?;
        let schema = obj.get("schema").and_then(Value::as_i64).unwrap_or(1);
        if schema != 1 { return Err(KeystoneError::invalid("unsupported audio clip schema")); }
        let samples = match obj.get("samples") {
            Some(Value::Array(items)) => items.iter().map(|v| v.as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| KeystoneError::invalid("audio samples must be numeric"))).collect::<Result<Vec<_>>>()?,
            _ => return Err(KeystoneError::invalid("audio clip samples must be a list")),
        };
        let rate = obj.get("sample_rate").and_then(Value::as_u64).unwrap_or(SAMPLE_RATE as u64) as usize;
        let name = obj.get("name").and_then(Value::as_str).unwrap_or("clip");
        Self::new(samples, rate, name)
    }
}

/// Generate a sine wave clip.
pub fn sine(frequency: f64, duration: f64, sample_rate: usize) -> Result<AudioClip> {
    if !frequency.is_finite() || !duration.is_finite() || frequency <= 0.0 || duration <= 0.0 || sample_rate == 0 {
        return Err(KeystoneError::invalid("frequency, duration and sample rate must be positive"));
    }
    let count = (duration * sample_rate as f64) as usize;
    let samples = (0..count).map(|index| {
        (2.0 * PI * frequency * index as f64 / sample_rate as f64).sin()
    }).collect();
    AudioClip::new(samples, sample_rate, "sine")
}

/// Generate a square wave clip.
pub fn square(frequency: f64, duration: f64, sample_rate: usize) -> Result<AudioClip> {
    if !frequency.is_finite() || !duration.is_finite() || frequency <= 0.0 || duration <= 0.0 || sample_rate == 0 {
        return Err(KeystoneError::invalid("frequency, duration and sample rate must be positive"));
    }
    let count = (duration * sample_rate as f64) as usize;
    let samples = (0..count).map(|index| {
        if (2.0 * PI * frequency * index as f64 / sample_rate as f64).sin() >= 0.0 { 1.0 } else { -1.0 }
    }).collect();
    AudioClip::new(samples, sample_rate, "square")
}

/// Generate seeded noise using CPython's random stream.
pub fn noise(duration: f64, seed: u64, sample_rate: usize) -> Result<AudioClip> {
    if !duration.is_finite() || duration <= 0.0 || sample_rate == 0 {
        return Err(KeystoneError::invalid("duration and sample rate must be positive"));
    }
    let count = (duration * sample_rate as f64) as usize;
    let mut rng = PyRandom::new(seed);
    let mut samples = Vec::with_capacity(count);
    for _ in 0..count { samples.push(rng.uniform(-1.0, 1.0)?); }
    AudioClip::new(samples, sample_rate, "noise")
}

/// Mix `(clip, gain, pitch)` voices deterministically.
pub fn mix_clips(voices: &[(AudioClip, f64, f64)]) -> Result<AudioClip> {
    if voices.is_empty() { return Ok(AudioClip::silence()); }
    let rate = voices[0].0.sample_rate;
    for (clip, gain, pitch) in voices {
        if clip.sample_rate != rate { return Err(KeystoneError::invalid("all mixed clips must share one sample rate")); }
        if !gain.is_finite() || *gain < 0.0 { return Err(KeystoneError::invalid("gain must be non-negative")); }
        if !pitch.is_finite() || *pitch < MIN_PITCH { return Err(KeystoneError::invalid("pitch must be positive")); }
    }
    let lengths: Vec<usize> = voices.iter().map(|(clip, _, pitch)| (clip.samples.len() as f64 / pitch) as usize).collect();
    let total = lengths.iter().copied().max().unwrap_or(0);
    let mut mixed = vec![0.0f64; total];
    for (clip, gain, pitch) in voices {
        for index in 0..(clip.samples.len() as f64 / pitch) as usize {
            let source_index = (index as f64 * pitch) as usize;
            if let Some(value) = mixed.get_mut(index) {
                if let Some(sample) = clip.samples.get(source_index) { *value += *sample * gain; }
            }
        }
    }
    AudioClip::new(mixed.into_iter().map(|value| value.clamp(-1.0, 1.0)).collect(), rate, "mix")
}

/// Named-bus mixer routing voices through per-bus gains.
#[derive(Debug, Clone)]
pub struct Mixer {
    pub sample_rate: usize,
    pub buses: BTreeMap<String, f64>,
    voices: Vec<(AudioClip, String, f64, f64)>,
}

impl Default for Mixer {
    fn default() -> Self {
        let mut buses = BTreeMap::new();
        buses.insert("master".to_string(), 1.0);
        buses.insert("music".to_string(), 0.8);
        buses.insert("sfx".to_string(), 0.9);
        Self { sample_rate: SAMPLE_RATE, buses, voices: Vec::new() }
    }
}

impl Mixer {
    pub fn with_buses(sample_rate: usize, buses: BTreeMap<String, f64>) -> Self {
        Self { sample_rate, buses, voices: Vec::new() }
    }

    pub fn set_bus(&mut self, bus: &str, gain: f64) -> Result<()> {
        if bus.trim().is_empty() || !gain.is_finite() || gain < 0.0 {
            return Err(KeystoneError::invalid("bus gain must be named and non-negative"));
        }
        self.buses.insert(bus.to_string(), gain);
        Ok(())
    }

    pub fn play(&mut self, clip: AudioClip, bus: &str, gain: f64, pitch: f64) -> Result<()> {
        if clip.sample_rate != self.sample_rate { return Err(KeystoneError::invalid("clip sample rate must match the mixer")); }
        if !self.buses.contains_key(bus) { return Err(KeystoneError::invalid(format!("unknown bus {bus:?}"))); }
        if !gain.is_finite() || gain < 0.0 || !pitch.is_finite() || pitch < MIN_PITCH {
            return Err(KeystoneError::invalid("voice gain and pitch are out of range"));
        }
        self.voices.push((clip, bus.to_string(), gain, pitch));
        Ok(())
    }

    pub fn clear(&mut self) { self.voices.clear(); }
    pub fn voice_count(&self) -> usize { self.voices.len() }

    pub fn render(&self) -> Result<AudioClip> {
        let master = self.buses.get("master").copied().unwrap_or(1.0);
        let mut parts = Vec::new();
        for (clip, bus, gain, pitch) in &self.voices {
            let bus_gain = if bus == "master" { master } else { self.buses.get(bus).copied().unwrap_or(0.0) * master };
            parts.push((clip.clone(), gain * bus_gain, *pitch));
        }
        if parts.is_empty() { return Ok(AudioClip::silence()); }
        let mut result = mix_clips(&parts)?;
        result.name = "mixdown".to_string();
        Ok(result)
    }
}

/// A stable JSON summary of an audio clip and mixer state.
pub fn audio_report(clip: &AudioClip, voices: usize, buses: &BTreeMap<String, f64>) -> Value {
    let r = |value: f64| (value * 1e4).round() / 1e4;
    let peak = clip.samples.iter().map(|sample| sample.abs()).fold(0.0f64, f64::max);
    let rms = (clip.samples.iter().map(|sample| sample * sample).sum::<f64>()
        / clip.samples.len().max(1) as f64).sqrt();
    json!({
        "schema": 1,
        "name": clip.name,
        "sample_rate": clip.sample_rate,
        "frames": clip.samples.len(),
        "duration": r(clip.duration()),
        "peak": r(peak),
        "rms": r(rms),
        "voices": voices,
        "buses": buses,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesizes_deterministic_clips() {
        let a = sine(440.0, 0.01, 22050).unwrap();
        let b = sine(440.0, 0.01, 22050).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.samples.len(), 220);
        assert_eq!(square(440.0, 0.01, 22050).unwrap().samples[0], 1.0);
        assert_eq!(noise(0.01, 7, 22050).unwrap(), noise(0.01, 7, 22050).unwrap());
        assert_eq!(AudioClip::from_json(&a.to_json()).unwrap(), a);
    }

    #[test]
    fn mixer_routes_through_buses() {
        let mut mixer = Mixer::default();
        mixer.play(sine(220.0, 0.01, SAMPLE_RATE).unwrap(), "sfx", 1.0, 1.0).unwrap();
        assert_eq!(mixer.voice_count(), 1);
        let mix = mixer.render().unwrap();
        assert_eq!(mix.name, "mixdown");
        assert_eq!(mix.sample_rate, SAMPLE_RATE);
        assert_eq!(audio_report(&mix, 1, &mixer.buses)["schema"], 1);
        mixer.clear();
        assert!(mixer.render().unwrap().samples.is_empty());
        assert!(mixer.set_bus("master", -1.0).is_err());
    }
}
