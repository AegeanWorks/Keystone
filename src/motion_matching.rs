//! Deterministic CPU-only motion matching over a fixed-size feature database.
//! Port of the Wave 14 motion_matching capability report: every distance is a
//! weighted sum in declaration order, every tie breaks on the sample id, and
//! every runtime state can be serialized and replayed exactly.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

fn finite(label: &str, value: f64) -> Result<f64> {
    if !value.is_finite() {
        return Err(KeystoneError::invalid(format!("{label} must be a finite number")));
    }
    Ok(value)
}

fn check_schema(value: &Value, label: &str) -> Result<()> {
    let schema = value.get("schema").and_then(Value::as_i64).unwrap_or(1);
    if schema != 1 {
        return Err(KeystoneError::invalid(format!("{label} has unsupported schema {schema}")));
    }
    Ok(())
}

fn check_keys(obj: &serde_json::Map<String, Value>, allowed: &[&str], label: &str) -> Result<()> {
    if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(KeystoneError::invalid(format!("{label} has unknown fields: {key}")));
    }
    Ok(())
}

fn feature_list(label: &str, value: Option<&Value>) -> Result<Vec<f64>> {
    let entries = value.and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid(format!("{label} must be an array")))?;
    entries.iter().map(|entry| {
        entry.as_f64().filter(|number| number.is_finite())
            .ok_or_else(|| KeystoneError::invalid(format!("{label} entries must be finite numbers")))
    }).collect()
}

/// One indexed pose feature vector from a named clip and clip time.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionSample {
    pub id: u32,
    pub clip: String,
    pub time: f64,
    pub features: Vec<f64>,
}

impl MotionSample {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "clip": self.clip, "time": self.time, "features": self.features,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object()
            .ok_or_else(|| KeystoneError::invalid("motion sample must be a JSON object"))?;
        check_keys(obj, &["id", "clip", "time", "features"], "motion sample")?;
        let id = obj.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("motion sample id must be a non-negative integer"))?;
        let id = u32::try_from(id)
            .map_err(|_| KeystoneError::invalid("motion sample id must fit in u32"))?;
        let clip = obj.get("clip").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("motion sample needs a clip"))?;
        if clip.trim().is_empty() {
            return Err(KeystoneError::invalid("motion sample clip must be non-blank"));
        }
        let time = obj.get("time").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("motion sample time must be a number"))?;
        Ok(Self {
            id,
            clip: clip.to_string(),
            time: finite("motion sample time", time)?,
            features: feature_list("motion sample features", obj.get("features"))?,
        })
    }
}

/// Validated limits and non-negative feature weights, serialized under
/// max_samples, top_k and features.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionMatchSettings {
    pub max_samples: usize,
    pub top_k: usize,
    pub weights: Vec<f64>,
}

impl MotionMatchSettings {
    pub fn new(max_samples: usize, top_k: usize, weights: Vec<f64>) -> Result<Self> {
        if max_samples == 0 {
            return Err(KeystoneError::invalid("motion max_samples must be positive"));
        }
        if top_k == 0 {
            return Err(KeystoneError::invalid("motion top_k must be positive"));
        }
        if weights.is_empty() {
            return Err(KeystoneError::invalid("motion feature weights must be non-empty"));
        }
        for weight in &weights {
            finite("motion feature weight", *weight)?;
            if *weight < 0.0 {
                return Err(KeystoneError::invalid("motion feature weights must be non-negative"));
            }
        }
        Ok(Self { max_samples, top_k, weights })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "max_samples": self.max_samples,
            "top_k": self.top_k,
            "features": self.weights,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object()
            .ok_or_else(|| KeystoneError::invalid("motion match settings must be a JSON object"))?;
        check_keys(obj, &["schema", "max_samples", "top_k", "features"], "motion match settings")?;
        check_schema(value, "motion match settings")?;
        let count = |key: &str| -> Result<usize> {
            let number = obj.get(key).and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid(format!("motion {key} must be a non-negative integer")))?;
            usize::try_from(number)
                .map_err(|_| KeystoneError::invalid(format!("motion {key} is too large")))
        };
        let weights = feature_list("motion feature weights", obj.get("features"))?;
        Self::new(count("max_samples")?, count("top_k")?, weights)
    }

    pub fn report(&self) -> Value {
        json!({
            "max_samples": self.max_samples,
            "top_k": self.top_k,
            "features": self.weights,
        })
    }
}

/// One ranked neighbour returned by MotionMatchRuntime::query.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchResult {
    pub sample_id: u32,
    pub clip: String,
    pub time: f64,
    pub distance: f64,
}

impl MatchResult {
    pub fn to_json(&self) -> Value {
        json!({
            "sample_id": self.sample_id, "clip": self.clip,
            "time": self.time, "distance": self.distance,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object()
            .ok_or_else(|| KeystoneError::invalid("match result must be a JSON object"))?;
        check_keys(obj, &["sample_id", "clip", "time", "distance"], "match result")?;
        let id = obj.get("sample_id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("match result sample_id must be an integer"))?;
        let clip = obj.get("clip").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("match result needs a clip"))?;
        let number = |key: &str| -> Result<f64> {
            let raw = obj.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid(format!("match result {key} must be a number")))?;
            finite(&format!("match result {key}"), raw)
        };
        Ok(Self {
            sample_id: u32::try_from(id)
                .map_err(|_| KeystoneError::invalid("match result sample_id must fit in u32"))?,
            clip: clip.to_string(),
            time: number("time")?,
            distance: number("distance")?,
        })
    }
}

/// Fixed-step, CPU-only motion matching runtime with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionMatchRuntime {
    settings: MotionMatchSettings,
    samples: Vec<MotionSample>,
    tick: u64,
}

impl MotionMatchRuntime {
    pub fn new(settings: MotionMatchSettings) -> Self {
        Self { settings, samples: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &MotionMatchSettings { &self.settings }

    pub fn samples(&self) -> &[MotionSample] { &self.samples }

    pub fn tick(&self) -> u64 { self.tick }

    pub fn add_sample(&mut self, sample: MotionSample) -> Result<()> {
        if sample.clip.trim().is_empty() {
            return Err(KeystoneError::invalid("motion sample clip must be non-blank"));
        }
        if sample.features.len() != self.settings.weights.len() {
            return Err(KeystoneError::invalid(format!(
                "motion sample needs {} features, got {}", self.settings.weights.len(), sample.features.len()
            )));
        }
        for feature in &sample.features {
            finite("motion sample feature", *feature)?;
        }
        finite("motion sample time", sample.time)?;
        if self.samples.iter().any(|existing| existing.id == sample.id) {
            return Err(KeystoneError::invalid(format!("duplicate motion sample id {}", sample.id)));
        }
        if self.samples.len() >= self.settings.max_samples {
            return Err(KeystoneError::state("motion sample database is at capacity"));
        }
        let at = self.samples.partition_point(|existing| existing.id < sample.id);
        self.samples.insert(at, sample);
        Ok(())
    }

    /// Rank every sample by weighted squared distance in fixed feature order.
    /// Equal distances break on the lower sample id so insertion order never
    /// influences the result.
    pub fn query(&self, features: &[f64]) -> Result<Vec<MatchResult>> {
        if features.len() != self.settings.weights.len() {
            return Err(KeystoneError::invalid(format!(
                "motion query needs {} features, got {}", self.settings.weights.len(), features.len()
            )));
        }
        for feature in features {
            finite("motion query feature", *feature)?;
        }
        let mut ranked: Vec<MatchResult> = self.samples.iter().map(|sample| {
            let mut distance = 0.0;
            for index in 0..features.len() {
                let delta = features[index] - sample.features[index];
                distance += self.settings.weights[index] * delta * delta;
            }
            MatchResult {
                sample_id: sample.id,
                clip: sample.clip.clone(),
                time: sample.time,
                distance,
            }
        }).collect();
        ranked.sort_by(|a, b| {
            a.distance.total_cmp(&b.distance).then_with(|| a.sample_id.cmp(&b.sample_id))
        });
        ranked.truncate(self.settings.top_k);
        Ok(ranked)
    }

    /// Advance the fixed-step clock by one tick and return the frame report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("motion step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "samples": self.samples.iter().map(MotionSample::to_json).collect::<Vec<_>>(),
            "top_k": self.settings.top_k,
            "max_samples": self.settings.max_samples,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "samples": self.samples.iter().map(MotionSample::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object()
            .ok_or_else(|| KeystoneError::invalid("motion match runtime must be a JSON object"))?;
        check_keys(obj, &["schema", "settings", "samples", "tick"], "motion match runtime")?;
        check_schema(value, "motion match runtime")?;
        let settings = MotionMatchSettings::from_json(
            obj.get("settings").ok_or_else(|| KeystoneError::invalid("motion runtime needs settings"))?,
        )?;
        let raw_samples = obj.get("samples").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("motion runtime needs a samples array"))?;
        let mut runtime = Self::new(settings);
        for raw in raw_samples {
            runtime.add_sample(MotionSample::from_json(raw)?)?;
        }
        runtime.tick = match obj.get("tick") {
            None => 0,
            Some(Value::Number(number)) => number.as_u64()
                .ok_or_else(|| KeystoneError::invalid("motion runtime tick must be a non-negative integer"))?,
            Some(_) => return Err(KeystoneError::invalid("motion runtime tick must be an integer")),
        };
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_top_k() {
        let settings = MotionMatchSettings::new(64, 3, vec![1.0, 0.5]).unwrap();
        assert_eq!(MotionMatchSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_samples"], 64);
        assert!(MotionMatchSettings::new(64, 0, vec![1.0]).is_err());
        assert!(MotionMatchSettings::new(0, 1, vec![1.0]).is_err());
        assert!(MotionMatchSettings::new(64, 1, vec![]).is_err());
        assert!(MotionMatchSettings::new(64, 1, vec![f64::NAN]).is_err());
        assert!(MotionMatchSettings::new(64, 1, vec![-1.0]).is_err());
    }

    #[test]
    fn tie_break_by_id() {
        let settings = MotionMatchSettings::new(8, 2, vec![1.0, 1.0]).unwrap();
        let mut runtime = MotionMatchRuntime::new(settings);
        for (id, features) in [(9, vec![0.5, 0.5]), (4, vec![0.5, 0.5]), (2, vec![0.0, 1.0])] {
            runtime.add_sample(MotionSample {
                id,
                clip: format!("clip-{id}"),
                time: 0.0,
                features,
            }).unwrap();
        }
        assert_eq!(runtime.samples().iter().map(|sample| sample.id).collect::<Vec<_>>(), vec![2, 4, 9]);
        let ranked = runtime.query(&[0.5, 0.5]).unwrap();
        assert_eq!(ranked.iter().map(|result| result.sample_id).collect::<Vec<_>>(), vec![4, 9]);
        assert_eq!(ranked[0].distance, ranked[1].distance);
        assert!(runtime.query(&[0.5]).is_err());
    }
}
