//! Deterministic stereo audio and amplitude envelopes.
//!
//! Panning uses an equal-power law so a centered mono voice keeps a stable
//! perceived loudness. Envelopes use integer sample counts instead of wall
//! clock time, so rendered audio is identical on every machine.

use crate::audio::{mix_clips, AudioClip};
use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::f64::consts::FRAC_PI_4;

/// A stereo clip with one sample vector per channel.
#[derive(Debug, Clone, PartialEq)]
pub struct StereoClip {
    pub left: Vec<f64>,
    pub right: Vec<f64>,
    pub sample_rate: usize,
    pub name: String,
}

impl StereoClip {
    pub fn new(left: Vec<f64>, right: Vec<f64>, sample_rate: usize, name: &str) -> Result<Self> {
        if sample_rate == 0 || name.trim().is_empty() {
            return Err(KeystoneError::invalid("stereo clip needs a sample rate and a name"));
        }
        if left.len() != right.len() {
            return Err(KeystoneError::invalid("stereo channels must have equal length"));
        }
        for sample in left.iter().chain(right.iter()) {
            if !sample.is_finite() || !(-1.0..=1.0).contains(sample) {
                return Err(KeystoneError::invalid("stereo samples must be finite and within [-1, 1]"));
            }
        }
        Ok(Self { left, right, sample_rate, name: name.to_string() })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "name": self.name,
            "sample_rate": self.sample_rate,
            "left": self.left,
            "right": self.right,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let object = value.as_object()
            .ok_or_else(|| KeystoneError::invalid("stereo clip document must be a mapping"))?;
        if object.get("schema").and_then(Value::as_i64).unwrap_or(1) != 1 {
            return Err(KeystoneError::invalid("unsupported stereo clip schema"));
        }
        let channel = |key: &str| -> Result<Vec<f64>> {
            let values = object.get(key).and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid(format!("stereo {key} must be a list")))?;
            values.iter().map(|entry| entry.as_f64()
                .filter(|sample| sample.is_finite())
                .ok_or_else(|| KeystoneError::invalid("stereo samples must be numeric")))
                .collect()
        };
        let rate = object.get("sample_rate").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("stereo sample_rate must be an integer"))? as usize;
        let name = object.get("name").and_then(Value::as_str).unwrap_or("clip");
        Self::new(channel("left")?, channel("right")?, rate, name)
    }

    pub fn samples_within_range(&self) -> bool {
        self.left.iter().chain(self.right.iter())
            .all(|sample| sample.is_finite() && (-1.0..=1.0).contains(sample))
    }
}

/// Attack, decay, sustain level and release times measured in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdsrEnvelope {
    attack: f64,
    decay: f64,
    sustain: f64,
    release: f64,
}

impl AdsrEnvelope {
    pub fn new(attack: f64, decay: f64, sustain: f64, release: f64) -> Result<Self> {
        let finite = |value: f64| value.is_finite() && value >= 0.0;
        if !finite(attack) || !finite(decay) || !finite(release) || !finite(sustain) || sustain > 1.0 {
            return Err(KeystoneError::invalid("ADSR times must be non-negative and sustain must be within [0, 1]"));
        }
        Ok(Self { attack, decay, sustain, release })
    }

    pub fn validate(&self, frames: usize, sample_rate: usize) -> Result<()> {
        if sample_rate == 0 {
            return Err(KeystoneError::invalid("ADSR sample rate must be positive"));
        }
        let rate = sample_rate as f64;
        let attack = (self.attack * rate) as usize;
        let decay = (self.decay * rate) as usize;
        let release = (self.release * rate) as usize;
        if attack.checked_add(decay).map(|sum| sum > frames).unwrap_or(true) || release > frames {
            return Err(KeystoneError::invalid("ADSR stages exceed the clip duration"));
        }
        Ok(())
    }

    fn factor(&self, index: usize, frames: usize, sample_rate: usize) -> f64 {
        let rate = sample_rate as f64;
        let attack = (self.attack * rate) as usize;
        let decay = (self.decay * rate) as usize;
        let release = (self.release * rate) as usize;
        if attack > 0 && index < attack {
            return index as f64 / attack as f64;
        }
        if decay > 0 && index < attack + decay {
            return 1.0 + (self.sustain - 1.0) * ((index - attack) as f64 / decay as f64);
        }
        if release > 0 && index >= frames - release {
            if release > 1 {
                return self.sustain * ((frames - 1 - index) as f64 / (release - 1) as f64);
            }
            return 0.0;
        }
        self.sustain
    }
}

/// Pan a mono clip using the equal-power cosine/sine law.
pub fn pan_mono(clip: &AudioClip, pan: f64) -> Result<StereoClip> {
    if !pan.is_finite() || !(-1.0..=1.0).contains(&pan) {
        return Err(KeystoneError::invalid("pan must be finite and within [-1, 1]"));
    }
    let angle = FRAC_PI_4 * (pan + 1.0);
    let left_gain = angle.cos();
    let right_gain = angle.sin();
    let left = clip.samples.iter().map(|sample| sample * left_gain).collect();
    let right = clip.samples.iter().map(|sample| sample * right_gain).collect();
    StereoClip::new(left, right, clip.sample_rate, &format!("{}-stereo", clip.name))
}

/// Apply an ADSR envelope to a mono clip without changing its duration.
pub fn apply_envelope(clip: &AudioClip, envelope: &AdsrEnvelope) -> Result<AudioClip> {
    envelope.validate(clip.samples.len(), clip.sample_rate)?;
    let samples = clip.samples.iter().enumerate()
        .map(|(index, sample)| (sample * envelope.factor(index, clip.samples.len(), clip.sample_rate)).clamp(-1.0, 1.0))
        .collect();
    AudioClip::new(samples, clip.sample_rate, &format!("{}-env", clip.name))
}

/// Mix panned stereo voices with per-voice gains.
pub fn mix_stereo(voices: &[(StereoClip, f64)]) -> Result<StereoClip> {
    if voices.is_empty() {
        return StereoClip::new(Vec::new(), Vec::new(), 22050, "stereo-mix");
    }
    let sample_rate = voices[0].0.sample_rate;
    for (clip, gain) in voices {
        if clip.sample_rate != sample_rate {
            return Err(KeystoneError::invalid("all stereo clips must share one sample rate"));
        }
        if !gain.is_finite() || *gain < 0.0 {
            return Err(KeystoneError::invalid("stereo voice gain must be non-negative"));
        }
    }
    let frames = voices.iter().map(|(clip, _)| clip.left.len()).max().unwrap_or(0);
    let mut left = vec![0.0f64; frames];
    let mut right = vec![0.0f64; frames];
    for (clip, gain) in voices {
        for (index, sample) in clip.left.iter().enumerate() {
            left[index] += sample * gain;
        }
        for (index, sample) in clip.right.iter().enumerate() {
            right[index] += sample * gain;
        }
    }
    for value in left.iter_mut().chain(right.iter_mut()) {
        *value = value.clamp(-1.0, 1.0);
    }
    StereoClip::new(left, right, sample_rate, "stereo-mix")
}

/// A JSON-safe per-channel peak/RMS summary.
pub fn stereo_report(clip: &StereoClip) -> Value {
    let rounded = |value: f64| (value * 1e6).round() / 1e6;
    let channel = |samples: &[f64]| {
        let peak = samples.iter().map(|sample| sample.abs()).fold(0.0f64, f64::max);
        let rms = (samples.iter().map(|sample| sample * sample).sum::<f64>()
            / samples.len().max(1) as f64).sqrt();
        json!({"peak": rounded(peak), "rms": rounded(rms)})
    };
    json!({
        "schema": 1,
        "name": clip.name,
        "sample_rate": clip.sample_rate,
        "frames": clip.left.len(),
        "duration": rounded(clip.left.len() as f64 / clip.sample_rate as f64),
        "left": channel(&clip.left),
        "right": channel(&clip.right),
    })
}

/// Resample a clip with deterministic linear interpolation.
///
/// Source positions are scaled so the first and last output frames match the
/// first and last input frames, preserving the clip duration at the new rate.
pub fn resample(clip: &AudioClip, sample_rate: usize) -> Result<AudioClip> {
    if sample_rate == 0 {
        return Err(KeystoneError::invalid("resample rate must be positive"));
    }
    if clip.sample_rate == sample_rate {
        return Ok(clip.clone());
    }
    let frames = if clip.samples.is_empty() {
        0
    } else {
        ((clip.samples.len() as f64 * sample_rate as f64 / clip.sample_rate as f64).round() as usize).max(1)
    };
    let span = clip.samples.len().saturating_sub(1);
    let output_span = frames.saturating_sub(1);
    let samples = (0..frames)
        .map(|index| {
            let position = if output_span == 0 {
                0.0
            } else {
                index as f64 * span as f64 / output_span as f64
            };
            let lower = position.floor() as usize;
            let upper = (lower + 1).min(span);
            let fraction = position - lower as f64;
            clip.samples[lower] * (1.0 - fraction) + clip.samples[upper] * fraction
        })
        .collect();
    AudioClip::new(samples, sample_rate, &format!("{}-resampled", clip.name))
}

/// Align voices to the first clip's rate before deterministic mixing.
pub fn resample_mix(voices: &[(AudioClip, f64)]) -> Result<AudioClip> {
    if voices.is_empty() {
        return Ok(AudioClip::silence());
    }
    let sample_rate = voices[0].0.sample_rate;
    let mut aligned = Vec::with_capacity(voices.len());
    for (clip, gain) in voices {
        if !gain.is_finite() || *gain < 0.0 {
            return Err(KeystoneError::invalid("resample mix gains must be finite and non-negative"));
        }
        let fitted = if clip.sample_rate == sample_rate {
            clip.clone()
        } else {
            resample(clip, sample_rate)?
        };
        aligned.push((fitted, *gain, 1.0));
    }
    let mut mixed = mix_clips(&aligned)?;
    mixed.name = "resampled-mix".to_string();
    Ok(mixed)
}
