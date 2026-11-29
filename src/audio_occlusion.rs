//! Deterministic CPU audio occlusion/obstruction for 2D listener geometry.
//!
//! Each occluder is an axis-aligned rectangle in the source/listener plane. A
//! trace walks the rectangles in id order, so a replay with the same occluders
//! always produces the same gain without picking, physics or GPU state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// A rectangular sound blocker between a source and a listener.
#[derive(Debug, Clone, PartialEq)]
pub struct Occluder {
    pub id: u32,
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub attenuation: f64,
}

/// Serializable audio-occlusion settings.
#[derive(Debug, Clone, PartialEq)]
pub struct OcclusionSettings {
    pub max_occluders: usize,
    pub min_attenuation: f64,
    pub smoothing: f64,
}

impl OcclusionSettings {
    pub fn new(max_occluders: usize, min_attenuation: f64, smoothing: f64) -> Result<Self> {
        if !(1..=64).contains(&max_occluders)
            || !min_attenuation.is_finite() || !(0.0..=1.0).contains(&min_attenuation)
            || !smoothing.is_finite() || !(0.0..=1.0).contains(&smoothing)
        {
            return Err(KeystoneError::invalid("audio-occlusion settings are invalid"));
        }
        Ok(Self { max_occluders, min_attenuation, smoothing })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_occluders": self.max_occluders,
            "min_attenuation": self.min_attenuation,
            "smoothing": self.smoothing,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("max_occluders").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("min_attenuation").and_then(Value::as_f64).unwrap_or(f64::NAN),
            // Smoothing is not a report key; a report-shaped document is still
            // a valid settings source, so default it when absent.
            value.get("smoothing").and_then(Value::as_f64).unwrap_or(0.0),
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "max_occluders": self.max_occluders,
            "min_attenuation": self.min_attenuation,
        })
    }
}

/// One deterministic occlusion result.
#[derive(Debug, Clone, PartialEq)]
pub struct OcclusionSample {
    pub source: [f64; 2],
    pub listener: [f64; 2],
    pub gain: f64,
    pub blocked: bool,
}

/// Slab test of a segment against an axis-aligned rectangle.
///
/// The interval starts as [0, 1] in segment parameter space and is clipped
/// by each axis, so endpoints and boundary touches count as hits.
fn segment_hits_aabb(source: [f64; 2], listener: [f64; 2], occluder: &Occluder) -> bool {
    let bounds = [[occluder.min_x, occluder.max_x], [occluder.min_y, occluder.max_y]];
    let mut t_min = 0.0f64;
    let mut t_max = 1.0f64;
    for axis in 0..2 {
        let start = source[axis];
        let delta = listener[axis] - start;
        if delta == 0.0 {
            if start < bounds[axis][0] || start > bounds[axis][1] {
                return false;
            }
            continue;
        }
        let mut near = (bounds[axis][0] - start) / delta;
        let mut far = (bounds[axis][1] - start) / delta;
        if near > far {
            std::mem::swap(&mut near, &mut far);
        }
        if near > t_min {
            t_min = near;
        }
        if far < t_max {
            t_max = far;
        }
        if t_min > t_max {
            return false;
        }
    }
    t_min <= t_max
}

fn read_f64(value: &Value, key: &str) -> Result<f64> {
    value.get(key).and_then(Value::as_f64).filter(|v| v.is_finite())
        .ok_or_else(|| KeystoneError::invalid(format!("{key} must be finite")))
}

fn read_pair(value: &Value, key: &str) -> Result<[f64; 2]> {
    let array = value.get(key).and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid(format!("{key} needs two coordinates")))?;
    if array.len() != 2 {
        return Err(KeystoneError::invalid(format!("{key} needs two coordinates")));
    }
    let first = array[0].as_f64().filter(|v| v.is_finite())
        .ok_or_else(|| KeystoneError::invalid(format!("{key} must be finite")))?;
    let second = array[1].as_f64().filter(|v| v.is_finite())
        .ok_or_else(|| KeystoneError::invalid(format!("{key} must be finite")))?;
    Ok([first, second])
}

/// Replayable occlusion state: occluders, traced samples and a tick counter.
#[derive(Debug, Clone, PartialEq)]
pub struct OcclusionRuntime {
    settings: OcclusionSettings,
    occluders: Vec<Occluder>,
    samples: Vec<OcclusionSample>,
    tick: u64,
}

impl OcclusionRuntime {
    pub fn new(settings: OcclusionSettings) -> Self {
        Self { settings, occluders: Vec::new(), samples: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &OcclusionSettings { &self.settings }
    pub fn occluders(&self) -> &[Occluder] { &self.occluders }
    pub fn samples(&self) -> &[OcclusionSample] { &self.samples }

    pub fn add_occluder(&mut self, occluder: Occluder) -> Result<()> {
        let values = [
            occluder.min_x, occluder.min_y, occluder.max_x, occluder.max_y,
            occluder.attenuation,
        ];
        if !values.iter().all(|value| value.is_finite()) {
            return Err(KeystoneError::invalid("occluder bounds and attenuation must be finite"));
        }
        if occluder.min_x >= occluder.max_x || occluder.min_y >= occluder.max_y {
            return Err(KeystoneError::invalid("occluder bounds must be ordered"));
        }
        if !(0.0..=1.0).contains(&occluder.attenuation) {
            return Err(KeystoneError::invalid("occluder attenuation must be within 0..=1"));
        }
        if self.occluders.iter().any(|item| item.id == occluder.id) {
            return Err(KeystoneError::state(format!("occluder id {} already exists", occluder.id)));
        }
        if self.occluders.len() >= self.settings.max_occluders {
            return Err(KeystoneError::state("occluder capacity reached"));
        }
        self.occluders.push(occluder);
        self.occluders.sort_by_key(|item| item.id);
        Ok(())
    }

    pub fn trace(&mut self, source: [f64; 2], listener: [f64; 2]) -> Result<OcclusionSample> {
        if !source.iter().chain(listener.iter()).all(|value| value.is_finite()) {
            return Err(KeystoneError::invalid("source and listener coordinates must be finite"));
        }
        let mut gain = 1.0f64;
        let mut blocked = false;
        for occluder in &self.occluders {
            if segment_hits_aabb(source, listener, occluder) {
                blocked = true;
                gain *= 1.0 - (1.0 - occluder.attenuation) * 0.5;
            }
        }
        if blocked {
            gain = gain.max(self.settings.min_attenuation);
        }
        let smoothing = self.settings.smoothing;
        if let Some(previous) = self.samples.last() {
            gain = previous.gain * smoothing + gain * (1.0 - smoothing);
        }
        let sample = OcclusionSample { source, listener, gain, blocked };
        self.samples.push(sample.clone());
        Ok(sample)
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("occlusion step dt must be finite and positive"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        let occluders: Vec<Value> = self.occluders.iter().map(|item| json!({
            "id": item.id,
            "min_x": item.min_x,
            "min_y": item.min_y,
            "max_x": item.max_x,
            "max_y": item.max_y,
            "attenuation": item.attenuation,
        })).collect();
        let samples: Vec<Value> = self.samples.iter().map(|sample| json!({
            "source": sample.source,
            "listener": sample.listener,
            "gain": sample.gain,
            "blocked": sample.blocked,
        })).collect();
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "occluders": occluders,
            "samples": samples,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = OcclusionSettings::from_json(
            value.get("settings").ok_or_else(||
                KeystoneError::invalid("audio-occlusion settings required"))?,
        )?;
        let mut runtime = Self::new(settings);
        if let Some(items) = value.get("occluders").and_then(Value::as_array) {
            for item in items {
                let id = item.get("id").and_then(Value::as_u64)
                    .filter(|id| *id <= u32::MAX as u64)
                    .ok_or_else(|| KeystoneError::invalid("occluder id must be a u32"))? as u32;
                let occluder = Occluder {
                    id,
                    min_x: read_f64(item, "min_x")?,
                    min_y: read_f64(item, "min_y")?,
                    max_x: read_f64(item, "max_x")?,
                    max_y: read_f64(item, "max_y")?,
                    attenuation: read_f64(item, "attenuation")?,
                };
                runtime.add_occluder(occluder)?;
            }
        }
        if let Some(items) = value.get("samples").and_then(Value::as_array) {
            for item in items {
                let source = read_pair(item, "source")?;
                let listener = read_pair(item, "listener")?;
                let gain = read_f64(item, "gain")?;
                let blocked = item.get("blocked").and_then(Value::as_bool)
                    .ok_or_else(|| KeystoneError::invalid("sample blocked must be boolean"))?;
                runtime.samples.push(OcclusionSample { source, listener, gain, blocked });
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        let mean_gain = if self.samples.is_empty() {
            0.0
        } else {
            self.samples.iter().map(|sample| sample.gain).sum::<f64>()
                / self.samples.len() as f64
        };
        json!({
            "schema": 1,
            "tick": self.tick,
            "occluders": self.occluders.len(),
            "samples": self.samples.len(),
            "mean_gain": mean_gain,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_attenuation() {
        assert!(OcclusionSettings::new(16, -0.1, 0.5).is_err());
        assert!(OcclusionSettings::new(16, 1.1, 0.5).is_err());
        assert!(OcclusionSettings::new(16, f64::NAN, 0.5).is_err());
        assert!(OcclusionSettings::new(16, 0.2, -0.01).is_err());
        assert!(OcclusionSettings::new(0, 0.2, 0.5).is_err());
        assert_eq!(OcclusionSettings::new(16, 0.2, 0.5).unwrap().min_attenuation, 0.2);
    }

    #[test]
    fn occluder_rejects_bad_bounds() {
        let mut runtime = OcclusionRuntime::new(OcclusionSettings::new(16, 0.2, 0.5).unwrap());
        let reversed = Occluder {
            id: 1, min_x: 2.0, min_y: -1.0, max_x: 1.0, max_y: 1.0, attenuation: 0.5,
        };
        assert!(runtime.add_occluder(reversed).is_err());
        let non_finite = Occluder {
            id: 2, min_x: f64::NAN, min_y: -1.0, max_x: 1.0, max_y: 1.0, attenuation: 0.5,
        };
        assert!(runtime.add_occluder(non_finite).is_err());
        let bad_attenuation = Occluder {
            id: 3, min_x: -1.0, min_y: -1.0, max_x: 1.0, max_y: 1.0, attenuation: 1.5,
        };
        assert!(runtime.add_occluder(bad_attenuation).is_err());
        assert!(runtime.occluders().is_empty());
    }
}
