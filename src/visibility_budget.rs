//! Deterministic, CPU-only visibility budget scheduler.
//!
//! Candidates are ranked by priority with a small hysteresis bonus for the
//! previously selected set, then truncated to a fixed budget. No wall clock,
//! GPU timestamp or device is consulted: two runtimes fed the same candidates
//! always report and serialize identically.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// One visibility request tagged with its distance and importance score.
#[derive(Debug, Clone, PartialEq)]
pub struct VisibilityCandidate {
    pub id: u64,
    pub distance: f64,
    pub score: f64,
}

impl VisibilityCandidate {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "distance": self.distance,
            "score": self.score,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("visibility candidate needs an id"))?;
        let distance = value.get("distance").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("visibility candidate needs a distance"))?;
        let score = value.get("score").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("visibility candidate needs a score"))?;
        if !distance.is_finite() || !score.is_finite() {
            return Err(KeystoneError::invalid(
                "visibility candidate needs finite distance and score"));
        }
        Ok(Self { id, distance, score })
    }
}

/// Validated bounds and hysteresis weight for a visibility budget runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct VisibilitySettings {
    pub budget: usize,
    pub max_candidates: usize,
    pub hysteresis: f64,
}

impl VisibilitySettings {
    pub fn new(budget: usize, max_candidates: usize, hysteresis: f64) -> Result<Self> {
        if budget == 0 {
            return Err(KeystoneError::invalid("visibility budget must be positive"));
        }
        if max_candidates == 0 {
            return Err(KeystoneError::invalid("visibility max_candidates must be positive"));
        }
        if !hysteresis.is_finite() || !(0.0..=1.0).contains(&hysteresis) {
            return Err(KeystoneError::invalid(
                "visibility hysteresis must be finite and within 0..=1"));
        }
        Ok(Self { budget, max_candidates, hysteresis })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "budget": self.budget,
            "max_candidates": self.max_candidates,
            "hysteresis": self.hysteresis,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let budget = value.get("budget").and_then(Value::as_u64)
            .and_then(|raw| usize::try_from(raw).ok())
            .ok_or_else(|| KeystoneError::invalid("visibility settings need a budget"))?;
        let max_candidates = value.get("max_candidates").and_then(Value::as_u64)
            .and_then(|raw| usize::try_from(raw).ok())
            .ok_or_else(|| KeystoneError::invalid("visibility settings need max_candidates"))?;
        let hysteresis = value.get("hysteresis").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("visibility settings need hysteresis"))?;
        Self::new(budget, max_candidates, hysteresis)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// Fixed-step owner of the bounded candidate set and the selected id list.
pub struct VisibilityRuntime {
    settings: VisibilitySettings,
    candidates: BTreeMap<u64, VisibilityCandidate>,
    selected: Vec<u64>,
    tick: u64,
}

impl VisibilityRuntime {
    pub fn new(settings: VisibilitySettings) -> Self {
        Self { settings, candidates: BTreeMap::new(), selected: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &VisibilitySettings { &self.settings }
    pub fn candidates(&self) -> &BTreeMap<u64, VisibilityCandidate> { &self.candidates }
    pub fn selected(&self) -> &[u64] { &self.selected }

    /// Submit a candidate for the next step. Rejects non-finite values,
    /// duplicate ids and submissions beyond the configured capacity.
    pub fn submit(&mut self, candidate: VisibilityCandidate) -> Result<()> {
        if !candidate.distance.is_finite() || !candidate.score.is_finite() {
            return Err(KeystoneError::invalid(
                "visibility candidate needs finite distance and score"));
        }
        if self.candidates.contains_key(&candidate.id) {
            return Err(KeystoneError::invalid("duplicate visibility candidate id"));
        }
        if self.candidates.len() >= self.settings.max_candidates {
            return Err(KeystoneError::invalid("visibility candidate capacity exceeded"));
        }
        self.candidates.insert(candidate.id, candidate);
        Ok(())
    }

    /// Drop all candidates and the current selection (tick is preserved).
    pub fn clear(&mut self) {
        self.candidates.clear();
        self.selected.clear();
    }

    /// Close the current tick and recompute the selection. `dt` is validated
    /// but deliberately unused: ranking depends only on submitted candidates.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("visibility step must be positive and finite"));
        }
        let mut ranked: Vec<(f64, f64, u64)> = self.candidates.values()
            .map(|candidate| {
                let bonus = if self.selected.contains(&candidate.id) {
                    self.settings.hysteresis
                } else {
                    0.0
                };
                (candidate.score + bonus, candidate.distance, candidate.id)
            })
            .collect();
        ranked.sort_by(|a, b| {
            b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal)
                .then_with(|| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
                .then_with(|| a.2.cmp(&b.2))
        });
        ranked.truncate(self.settings.budget);
        self.selected = ranked.into_iter().map(|(_, _, id)| id).collect();
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "candidates": self.candidates.len(),
            "selected": self.selected.len(),
            "budget": self.settings.budget,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "candidates": self.candidates.values().map(VisibilityCandidate::to_json)
                .collect::<Vec<_>>(),
            "selected": self.selected,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("visibility state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!(
                "unsupported visibility schema: {schema}")));
        }
        let settings = VisibilitySettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("visibility state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        if let Some(items) = value.get("candidates").and_then(Value::as_array) {
            if items.len() > runtime.settings.max_candidates {
                return Err(KeystoneError::invalid(
                    "visibility candidate history exceeds capacity"));
            }
            for item in items {
                let candidate = VisibilityCandidate::from_json(item)?;
                if runtime.candidates.insert(candidate.id, candidate).is_some() {
                    return Err(KeystoneError::invalid("duplicate visibility candidate id"));
                }
            }
        }
        if let Some(items) = value.get("selected").and_then(Value::as_array) {
            for item in items {
                let id = item.as_u64()
                    .ok_or_else(|| KeystoneError::invalid("visibility selected id must be numeric"))?;
                if !runtime.candidates.contains_key(&id) {
                    return Err(KeystoneError::invalid(
                        "visibility selected id is not a submitted candidate"));
                }
                runtime.selected.push(id);
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("visibility state needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_budget() {
        assert!(VisibilitySettings::new(0, 64, 0.2).is_err());
        assert!(VisibilitySettings::new(8, 0, 0.2).is_err());
        assert!(VisibilitySettings::new(8, 64, -0.1).is_err());
        assert!(VisibilitySettings::new(8, 64, 1.1).is_err());
        assert!(VisibilitySettings::new(8, 64, f64::NAN).is_err());
        assert!(VisibilitySettings::new(8, 64, f64::INFINITY).is_err());
        let settings = VisibilitySettings::new(8, 64, 0.2).unwrap();
        assert_eq!(settings.report()["budget"], 8);
        assert_eq!(settings.report()["max_candidates"], 64);
        assert_eq!(settings.report()["hysteresis"].as_f64().unwrap(), 0.2);
        assert_eq!(VisibilitySettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn selection_is_bounded() {
        let mut runtime = VisibilityRuntime::new(VisibilitySettings::new(2, 8, 0.2).unwrap());
        for id in 0..5 {
            runtime.submit(VisibilityCandidate {
                id,
                distance: id as f64,
                score: 1.0 - id as f64 * 0.1,
            }).unwrap();
        }
        assert!(runtime.submit(VisibilityCandidate {
            id: 0, distance: 1.0, score: 1.0,
        }).is_err(), "duplicate ids must be rejected");
        assert!(runtime.submit(VisibilityCandidate {
            id: 99, distance: f64::NAN, score: 1.0,
        }).is_err(), "non-finite input must be rejected");
        let report = runtime.step(1.0 / 60.0).unwrap();
        assert_eq!(report["schema"], 1);
        assert_eq!(report["tick"], 1);
        assert_eq!(report["candidates"], 5);
        assert_eq!(report["budget"], 2);
        assert!(runtime.selected().len() <= 2, "selection must respect the budget");
        assert_eq!(runtime.selected(), &[0u64, 1], "ranking is by (-score, distance, id)");
        assert!(runtime.step(0.0).is_err(), "non-positive dt must be rejected");
        assert_eq!(runtime.report()["tick"], 1, "a rejected step must not advance the tick");
        runtime.clear();
        assert!(runtime.candidates().is_empty());
        assert!(runtime.selected().is_empty());
    }
}
