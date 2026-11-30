//! Deterministic CPU-only AI cover-point selection with replayable state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const TAU: f64 = std::f64::consts::PI * 2.0;

/// Smallest absolute separation between two headings, folded into [0, PI].
fn angle_distance(a: f64, b: f64) -> f64 {
    let delta = (a - b).rem_euclid(TAU);
    delta.min(TAU - delta)
}

fn validate_point(point: &CoverPoint) -> Result<()> {
    if !point.x.is_finite() || !point.y.is_finite() || !point.z.is_finite()
        || !point.quality.is_finite() || !(0.0..=1.0).contains(&point.quality) {
        return Err(KeystoneError::invalid(
            "cover point needs finite coordinates and quality in [0,1]"));
    }
    Ok(())
}

/// A candidate cover location with a desirability quality in [0,1].
#[derive(Debug, Clone, PartialEq)]
pub struct CoverPoint {
    pub id: u64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub quality: f64,
}

impl CoverPoint {
    pub fn new(id: u64, x: f64, y: f64, z: f64, quality: f64) -> Result<Self> {
        let point = Self { id, x, y, z, quality };
        validate_point(&point)?;
        Ok(point)
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "x": self.x, "y": self.y,
            "z": self.z, "quality": self.quality})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("id").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("cover point needs an id"))?,
            value.get("x").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("cover point needs x"))?,
            value.get("y").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("cover point needs y"))?,
            value.get("z").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("cover point needs z"))?,
            value.get("quality").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("cover point needs quality"))?,
        )
    }
}

/// Serializable selection limits.
#[derive(Debug, Clone, PartialEq)]
pub struct CoverSettings {
    pub max_points: usize,
    pub min_quality: f64,
}

impl CoverSettings {
    pub fn new(max_points: usize, min_quality: f64) -> Result<Self> {
        if max_points == 0 || !min_quality.is_finite() || !(0.0..=1.0).contains(&min_quality) {
            return Err(KeystoneError::invalid("cover settings are invalid"));
        }
        Ok(Self { max_points, min_quality })
    }

    pub fn to_json(&self) -> Value {
        json!({"max_points": self.max_points, "min_quality": self.min_quality})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("max_points").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("cover settings need max_points"))? as usize,
            value.get("min_quality").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("cover settings need min_quality"))?,
        )
    }

    pub fn report(&self) -> Value {
        json!({"max_points": self.max_points, "min_quality": self.min_quality})
    }
}

/// Fixed-capacity cover-point registry with deterministic selection.
#[derive(Debug, Clone, PartialEq)]
pub struct CoverRuntime {
    settings: CoverSettings,
    points: BTreeMap<u64, CoverPoint>,
    selected: Option<u64>,
    tick: u64,
}

impl CoverRuntime {
    pub fn new(settings: CoverSettings) -> Result<Self> {
        Ok(Self { settings, points: BTreeMap::new(), selected: None, tick: 0 })
    }

    pub fn settings(&self) -> &CoverSettings { &self.settings }
    pub fn points(&self) -> &BTreeMap<u64, CoverPoint> { &self.points }
    pub fn selected(&self) -> Option<u64> { self.selected }

    /// Insert a point; ids are unique and the registry never exceeds capacity.
    pub fn add(&mut self, point: CoverPoint) -> Result<()> {
        validate_point(&point)?;
        if self.points.contains_key(&point.id) {
            return Err(KeystoneError::invalid("cover point id already exists"));
        }
        if self.points.len() >= self.settings.max_points {
            return Err(KeystoneError::invalid("cover point capacity reached"));
        }
        self.points.insert(point.id, point);
        Ok(())
    }

    /// Pick the lowest-score qualifying point, breaking ties by lowest id.
    pub fn select(&mut self, x: f64, y: f64, z: f64, facing: f64) -> Result<Option<u64>> {
        if !x.is_finite() || !y.is_finite() || !z.is_finite() || !facing.is_finite() {
            return Err(KeystoneError::invalid("cover selection inputs must be finite"));
        }
        let mut best: Option<(f64, u64)> = None;
        for (&id, point) in &self.points {
            if point.quality < self.settings.min_quality { continue; }
            let dx = point.x - x;
            let dy = point.y - y;
            let dz = point.z - z;
            let heading = dx.atan2(-dz);
            let score = dx * dx + dy * dy + dz * dz
                + 4.0 * angle_distance(heading, facing);
            let candidate = (score, id);
            if best.map_or(true, |current| candidate < current) {
                best = Some(candidate);
            }
        }
        self.selected = best.map(|(_, id)| id);
        Ok(self.selected)
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("cover step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "points": self.points.len(),
            "selected": self.selected})
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "points": self.points.values().map(|point| point.to_json()).collect::<Vec<_>>(),
            "selected": self.selected,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("cover state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid("cover state schema is not supported"));
        }
        let settings = CoverSettings::from_json(
            value.get("settings").ok_or_else(
                || KeystoneError::invalid("cover state needs settings"))?)?;
        let entries = value.get("points").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("cover state needs points"))?;
        let mut points = BTreeMap::new();
        for entry in entries {
            let point = CoverPoint::from_json(entry)?;
            if points.contains_key(&point.id) {
                return Err(KeystoneError::invalid("duplicate cover point id"));
            }
            points.insert(point.id, point);
        }
        if points.len() > settings.max_points {
            return Err(KeystoneError::invalid("cover state exceeds capacity"));
        }
        let selected = match value.get("selected") {
            Some(Value::Null) => None,
            Some(entry) => Some(entry.as_u64().ok_or_else(
                || KeystoneError::invalid("cover selected id must be an integer"))?),
            None => return Err(KeystoneError::invalid("cover state needs selected")),
        };
        if let Some(id) = selected {
            if !points.contains_key(&id) {
                return Err(KeystoneError::invalid("cover selected id is unknown"));
            }
        }
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("cover state needs a tick"))?;
        Ok(Self { settings, points, selected, tick })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_quality() {
        assert!(CoverSettings::new(16, 0.25).is_ok());
        assert!(CoverSettings::new(0, 0.25).is_err());
        assert!(CoverSettings::new(16, -0.1).is_err());
        assert!(CoverSettings::new(16, 1.1).is_err());
        assert!(CoverSettings::new(16, f64::NAN).is_err());
        assert!(CoverSettings::new(16, f64::INFINITY).is_err());
        let settings = CoverSettings::new(16, 0.25).unwrap();
        assert_eq!(CoverSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_points"], 16);
        assert_eq!(settings.report()["min_quality"], 0.25);
        assert!(CoverSettings::from_json(&json!({"max_points": 16})).is_err());
    }

    #[test]
    fn selects_best_cover() {
        let mut runtime = CoverRuntime::new(CoverSettings::new(8, 0.2).unwrap()).unwrap();
        runtime.add(CoverPoint::new(1, 0.0, 0.0, -1.0, 0.9).unwrap()).unwrap();
        runtime.add(CoverPoint::new(2, 0.0, 0.0, 1.0, 0.9).unwrap()).unwrap();
        runtime.add(CoverPoint::new(3, 2.0, 0.0, -1.0, 0.8).unwrap()).unwrap();
        runtime.add(CoverPoint::new(4, 0.0, 0.0, -0.5, 0.1).unwrap()).unwrap();
        assert_eq!(runtime.select(0.0, 0.0, 0.0, 0.0).unwrap(), Some(1));
        assert_eq!(runtime.selected(), Some(1));
        assert!(runtime.add(CoverPoint::new(1, 0.0, 0.0, -2.0, 0.9).unwrap()).is_err());
        assert!(runtime.add(CoverPoint::new(5, f64::NAN, 0.0, 0.0, 0.9).unwrap()).is_err());
        assert!(runtime.select(f64::NAN, 0.0, 0.0, 0.0).is_err());
        assert!(runtime.step(0.0).is_err());
        runtime.add(CoverPoint::new(5, 0.0, 0.0, -0.25, 0.95).unwrap()).unwrap();
        assert_eq!(runtime.select(0.0, 0.0, 0.0, 0.0).unwrap(), Some(5));
        assert_eq!(runtime.step(0.1).unwrap()["tick"], 1);

        let mut ties = CoverRuntime::new(CoverSettings::new(4, 0.2).unwrap()).unwrap();
        ties.add(CoverPoint::new(7, 0.0, 0.0, -1.0, 0.5).unwrap()).unwrap();
        ties.add(CoverPoint::new(2, 0.0, 0.0, -1.0, 0.5).unwrap()).unwrap();
        assert_eq!(ties.select(0.0, 0.0, 0.0, 0.0).unwrap(), Some(2));

        let mut empty = CoverRuntime::new(CoverSettings::new(4, 1.0).unwrap()).unwrap();
        empty.add(CoverPoint::new(1, 0.0, 0.0, -1.0, 0.5).unwrap()).unwrap();
        assert_eq!(empty.select(0.0, 0.0, 0.0, 0.0).unwrap(), None);
        assert_eq!(empty.selected(), None);
    }
}
