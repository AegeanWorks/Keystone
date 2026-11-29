//! Deterministic reflection probe streaming with serialized settings.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// Bounded reflection probe streaming configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamingSettings {
    pub capacity: usize,
    pub max_distance: f64,
    pub priority_scale: f64,
}

impl StreamingSettings {
    pub fn new(capacity: usize, max_distance: f64, priority_scale: f64) -> Result<Self> {
        if capacity == 0 || !max_distance.is_finite() || max_distance <= 0.0
            || !priority_scale.is_finite() || priority_scale <= 0.0 {
            return Err(KeystoneError::invalid("reflection streaming settings are invalid"));
        }
        Ok(Self { capacity, max_distance, priority_scale })
    }

    pub fn to_json(&self) -> Value {
        json!({"capacity": self.capacity, "max_distance": self.max_distance,
            "priority_scale": self.priority_scale})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("capacity").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("max_distance").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("priority_scale").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"capacity": self.capacity, "max_distance": self.max_distance})
    }
}

/// One reflection probe source with an influence radius.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeSource {
    pub id: u64,
    pub position: Vec3,
    pub radius: f64,
}

impl ProbeSource {
    pub fn new(id: u64, position: Vec3, radius: f64) -> Result<Self> {
        position.require_finite("probe source position")?;
        if !radius.is_finite() || radius <= 0.0 {
            return Err(KeystoneError::invalid("probe source needs a positive radius"));
        }
        Ok(Self { id, position, radius })
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "position": self.position.as_array(), "radius": self.radius})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let position = value.get("position").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("probe source needs a position"))?;
        if position.len() != 3 { return Err(KeystoneError::invalid("probe source needs three axes")); }
        let number = |index: usize| position[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid("probe position must be numeric"));
        Self::new(
            value.get("id").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("probe source needs an id"))?,
            Vec3::new(number(0)?, number(1)?, number(2)?),
            value.get("radius").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("probe source needs a radius"))?,
        )
    }
}

/// Fixed-step probe cache driven by camera priority.
#[derive(Debug, Clone, PartialEq)]
pub struct ReflectionStreamRuntime {
    settings: StreamingSettings,
    sources: Vec<ProbeSource>,
    resident: Vec<u64>,
    evicted: Vec<u64>,
    tick: u64,
}

impl ReflectionStreamRuntime {
    pub fn new(settings: StreamingSettings, sources: Vec<ProbeSource>) -> Result<Self> {
        if sources.is_empty() {
            return Err(KeystoneError::invalid("reflection streaming needs sources"));
        }
        let mut ids = std::collections::BTreeSet::new();
        for source in &sources {
            if !ids.insert(source.id) {
                return Err(KeystoneError::invalid("probe source ids must be unique"));
            }
        }
        Ok(Self { settings, sources, resident: Vec::new(), evicted: Vec::new(), tick: 0 })
    }

    pub fn settings(&self) -> &StreamingSettings { &self.settings }

    pub fn priority(&self, camera: Vec3, source: &ProbeSource) -> f64 {
        let distance = (source.position - camera).length();
        if distance >= self.settings.max_distance { return 0.0; }
        self.settings.priority_scale * source.radius / (1.0 + distance)
    }

    pub fn step(&mut self, camera: Vec3, dt: f64) -> Result<Value> {
        camera.require_finite("stream camera")?;
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("reflection stream step must be positive"));
        }
        let mut ranked: Vec<(f64, u64)> = self.sources.iter()
            .map(|source| (self.priority(camera, source), source.id))
            .filter(|(priority, _)| *priority > 0.0)
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        ranked.truncate(self.settings.capacity);
        let previous = self.resident.clone();
        self.resident = ranked.into_iter().map(|(_, id)| id).collect();
        self.evicted = previous.into_iter().filter(|id| !self.resident.contains(id)).collect();
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1, "settings": self.settings.to_json(),
            "sources": self.sources.iter().map(|source| source.to_json()).collect::<Vec<_>>(),
            "resident": self.resident, "evicted": self.evicted, "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = StreamingSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("stream settings required"))?)?;
        let sources = value.get("sources").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("stream sources must be an array"))?
            .iter().map(ProbeSource::from_json).collect::<Result<Vec<_>>>()?;
        let mut runtime = Self::new(settings, sources)?;
        let read = |key: &str| value.get(key).and_then(Value::as_array)
            .map(|entries| entries.iter().filter_map(|entry| entry.as_u64()).collect())
            .unwrap_or_default();
        runtime.resident = read("resident");
        runtime.evicted = read("evicted");
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "capacity": self.settings.capacity,
            "resident": self.resident, "evicted": self.evicted})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_step() {
        let mut runtime = ReflectionStreamRuntime::new(
            StreamingSettings::new(1, 24.0, 1.0).unwrap(),
            vec![ProbeSource::new(1, Vec3::ZERO, 1.0).unwrap()]).unwrap();
        assert!(runtime.step(Vec3::ZERO, 0.0).is_err());
    }

    #[test]
    fn sources_reject_duplicate_ids() {
        let source = ProbeSource::new(1, Vec3::ZERO, 1.0).unwrap();
        assert!(ReflectionStreamRuntime::new(
            StreamingSettings::new(1, 24.0, 1.0).unwrap(), vec![source.clone(), source]).is_err());
    }
}
