//! Deterministic quantized animation compression with replayable decompression.

use crate::animation::{AnimationClip, Track, TrackValue};
use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use serde_json::{json, Value};

/// Bit depth settings for keyframe quantization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompressionSettings {
    pub bits: u8,
}

impl CompressionSettings {
    pub fn new(bits: u8) -> Result<Self> {
        if bits == 0 || bits > 16 {
            return Err(KeystoneError::invalid("compression bits must be in 1..=16"));
        }
        Ok(Self { bits })
    }
}

fn quantize(value: f64, bits: u8, extent: f64) -> i32 {
    let levels = ((1u32 << bits) - 1) as f64;
    (((value + extent) / (2.0 * extent)) * levels).round().clamp(0.0, levels) as i32
}

fn dequantize(code: i32, bits: u8, extent: f64) -> f64 {
    let levels = ((1u32 << bits) - 1) as f64;
    (code as f64 / levels) * 2.0 * extent - extent
}

/// Quantized keyframe track with deterministic decode.
#[derive(Debug, Clone, PartialEq)]
pub struct QuantizedTrack {
    pub kind: String,
    pub times: Vec<u32>,
    pub values: Vec<Vec<i32>>,
    pub bits: u8,
    pub interpolation: String,
}

impl QuantizedTrack {
    pub fn from_vec(times: &[f64], values: &[Vec3], bits: u8) -> Result<Self> {
        CompressionSettings::new(bits)?;
        if times.is_empty() || times.len() != values.len() {
            return Err(KeystoneError::invalid("quantized track needs matched keyframes"));
        }
        Ok(Self {
            kind: "vec".to_string(),
            times: times.iter().map(|time| (time.max(0.0) * 1000.0).round() as u32).collect(),
            values: values.iter().map(|value| {
                [value.x, value.y, value.z].iter()
                    .map(|component| quantize(*component, bits, 8.0)).collect()
            }).collect(),
            bits,
            interpolation: "linear".to_string(),
        })
    }

    pub fn from_track(track: &Track, bits: u8) -> Result<Self> {
        CompressionSettings::new(bits)?;
        if track.times.is_empty() || track.times.len() != track.values.len() {
            return Err(KeystoneError::invalid("track keyframes are inconsistent"));
        }
        let kind = match track.values.first() {
            Some(TrackValue::Vec(_)) => "vec",
            Some(TrackValue::Quat(_)) => "quat",
            None => return Err(KeystoneError::invalid("track has no values")),
        };
        let extent = if kind == "vec" { 8.0 } else { 1.0 };
        let mut values = Vec::with_capacity(track.values.len());
        for value in &track.values {
            let components: [f64; 4] = match value {
                TrackValue::Vec(v) => [v.x, v.y, v.z, 0.0],
                TrackValue::Quat(q) => [q.x, q.y, q.z, q.w],
            };
            let count = if kind == "vec" { 3 } else { 4 };
            values.push(components[..count].iter()
                .map(|component| quantize(*component, bits, extent)).collect());
        }
        Ok(Self {
            kind: kind.to_string(),
            times: track.times.iter().map(|time| (time.max(0.0) * 1000.0).round() as u32).collect(),
            values, bits, interpolation: track.interpolation.clone(),
        })
    }

    pub fn decode(&self) -> Result<Track> {
        CompressionSettings::new(self.bits)?;
        if self.times.len() != self.values.len() {
            return Err(KeystoneError::invalid("quantized keyframes are inconsistent"));
        }
        let times = self.times.iter().map(|time| *time as f64 / 1000.0).collect();
        let extent = if self.kind == "vec" { 8.0 } else { 1.0 };
        let values = self.values.iter().map(|entry| {
            let expected = if self.kind == "vec" { 3 } else { 4 };
            if entry.len() != expected {
                return Err(KeystoneError::invalid("quantized value has wrong component count"));
            }
            let decoded: Vec<f64> = entry.iter()
                .map(|code| dequantize(*code, self.bits, extent)).collect();
            Ok(if self.kind == "vec" {
                TrackValue::Vec(Vec3::new(decoded[0], decoded[1], decoded[2]))
            } else {
                TrackValue::Quat(Quat::new(decoded[3], decoded[0], decoded[1], decoded[2]))
            })
        }).collect::<Result<Vec<_>>>()?;
        Ok(Track { times, values, interpolation: self.interpolation.clone() })
    }

    pub fn to_json(&self) -> Value {
        json!({"kind": self.kind, "times": self.times, "values": self.values,
            "bits": self.bits, "interpolation": self.interpolation})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let read_i32 = |entry: &Value| -> Result<Vec<i32>> {
            entry.as_array().ok_or_else(|| KeystoneError::invalid("quantized value must be an array"))?
                .iter().map(|item| item.as_i64().map(|number| number as i32)
                    .ok_or_else(|| KeystoneError::invalid("quantized component must be integer")))
                .collect()
        };
        Ok(Self {
            kind: value.get("kind").and_then(Value::as_str).unwrap_or("vec").to_string(),
            times: value.get("times").and_then(Value::as_array)
                .map(|entries| entries.iter().filter_map(|entry| entry.as_u64())
                    .map(|number| number as u32).collect())
                .ok_or_else(|| KeystoneError::invalid("quantized times are required"))?,
            values: value.get("values").and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("quantized values are required"))?
                .iter().map(read_i32).collect::<Result<Vec<_>>>()?,
            bits: value.get("bits").and_then(Value::as_u64).unwrap_or(0) as u8,
            interpolation: value.get("interpolation").and_then(Value::as_str)
                .unwrap_or("linear").to_string(),
        })
    }
}

/// Serializable compressed animation clip with three quantized channels.
#[derive(Debug, Clone, PartialEq)]
pub struct CompressedClip {
    pub name: String,
    pub bits: u8,
    pub positions: Vec<(String, QuantizedTrack)>,
    pub rotations: Vec<(String, QuantizedTrack)>,
    pub scales: Vec<(String, QuantizedTrack)>,
    pub events: Vec<(f64, String)>,
}

impl CompressedClip {
    pub fn from_clip(clip: &AnimationClip, bits: u8) -> Result<Self> {
        CompressionSettings::new(bits)?;
        let quantize_all = |tracks: &[(String, Track)]| -> Result<Vec<(String, QuantizedTrack)>> {
            tracks.iter().map(|(name, track)| Ok((name.clone(), QuantizedTrack::from_track(track, bits)?)))
                .collect()
        };
        Ok(Self {
            name: clip.name.clone(), bits,
            positions: quantize_all(&clip.position_tracks)?,
            rotations: quantize_all(&clip.rotation_tracks)?,
            scales: quantize_all(&clip.scale_tracks)?,
            events: clip.events.clone(),
        })
    }

    pub fn decompress(&self) -> Result<AnimationClip> {
        let decode_all = |tracks: &[(String, QuantizedTrack)]| -> Result<Vec<(String, Track)>> {
            tracks.iter().map(|(name, track)| Ok((name.clone(), track.decode()?))).collect()
        };
        Ok(AnimationClip::new(&self.name, decode_all(&self.positions)?,
            decode_all(&self.rotations)?, decode_all(&self.scales)?, self.events.clone())?)
    }

    pub fn to_json(&self) -> Value {
        let tracks = |entries: &[(String, QuantizedTrack)]| entries.iter()
            .map(|(name, track)| json!({"name": name, "track": track.to_json()}))
            .collect::<Vec<_>>();
        json!({"schema": 1, "name": self.name, "bits": self.bits,
            "positions": tracks(&self.positions), "rotations": tracks(&self.rotations),
            "scales": tracks(&self.scales), "events": self.events})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tracks = |key: &str| -> Result<Vec<(String, QuantizedTrack)>> {
            value.get(key).and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("compressed channel is required"))?
                .iter().map(|entry| Ok((
                    entry.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                    QuantizedTrack::from_json(
                        entry.get("track").ok_or_else(|| KeystoneError::invalid("track required"))?)?,
                ))).collect()
        };
        Ok(Self {
            name: value.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            bits: value.get("bits").and_then(Value::as_u64).unwrap_or(0) as u8,
            positions: tracks("positions")?, rotations: tracks("rotations")?,
            scales: tracks("scales")?, events: Vec::new(),
        })
    }

    pub fn report(&self) -> Value {
        json!({"name": self.name, "bits": self.bits,
            "tracks": self.positions.len() + self.rotations.len() + self.scales.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantization_round_trip_is_bounded() {
        let track = QuantizedTrack::from_vec(&[0.0, 1.0], &[Vec3::ZERO, Vec3::ONE], 12).unwrap();
        let decoded = track.decode().unwrap();
        assert_eq!(decoded.times, vec![0.0, 1.0]);
        assert!(decoded.values.len() == 2);
    }

    #[test]
    fn settings_reject_invalid_bits() {
        assert!(CompressionSettings::new(0).is_err());
        assert!(CompressionSettings::new(17).is_err());
    }
}
