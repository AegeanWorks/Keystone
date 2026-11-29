//! Deterministic, CPU-only frame budget tracker.
//!
//! Stage costs are recorded as immutable samples and closed with a fixed-step
//! step call. No wall clock, GPU timestamp or device is consulted: two runtimes
//! fed the same records always report and serialize identically.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// One recorded stage cost, tagged with the tick active at record time.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameSample {
    pub tick: u64,
    pub stage: String,
    pub micros: u64,
}

impl FrameSample {
    pub fn to_json(&self) -> Value {
        json!({
            "tick": self.tick,
            "stage": self.stage,
            "micros": self.micros,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("frame sample needs a tick"))?;
        let stage = value.get("stage").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("frame sample needs a stage"))?;
        if stage.trim().is_empty() {
            return Err(KeystoneError::invalid("frame sample stage must be non-blank"));
        }
        let micros = value.get("micros").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("frame sample needs micros"))?;
        Ok(Self { tick, stage: stage.to_string(), micros })
    }
}

/// Validated bounds and warning threshold for a frame budget runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct BudgetSettings {
    pub budget_micros: u64,
    pub max_samples: usize,
    pub warn_ratio: f64,
}

impl BudgetSettings {
    pub fn new(budget_micros: u64, max_samples: usize, warn_ratio: f64) -> Result<Self> {
        if budget_micros == 0 {
            return Err(KeystoneError::invalid("frame budget must be positive"));
        }
        if max_samples == 0 {
            return Err(KeystoneError::invalid("frame budget max_samples must be positive"));
        }
        if !warn_ratio.is_finite() || !(0.0..=1.0).contains(&warn_ratio) {
            return Err(KeystoneError::invalid(
                "frame budget warn_ratio must be finite and within 0..=1"));
        }
        Ok(Self { budget_micros, max_samples, warn_ratio })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "budget_micros": self.budget_micros,
            "max_samples": self.max_samples,
            "warn_ratio": self.warn_ratio,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let budget_micros = value.get("budget_micros").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("frame budget settings need budget_micros"))?;
        let max_samples = value.get("max_samples").and_then(Value::as_u64)
            .and_then(|raw| usize::try_from(raw).ok())
            .ok_or_else(|| KeystoneError::invalid("frame budget settings need max_samples"))?;
        let warn_ratio = value.get("warn_ratio").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("frame budget settings need warn_ratio"))?;
        Self::new(budget_micros, max_samples, warn_ratio)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// Fixed-step owner of the bounded sample history and over-budget counter.
pub struct BudgetRuntime {
    settings: BudgetSettings,
    samples: Vec<FrameSample>,
    tick: u64,
    over_budget: u64,
}

impl BudgetRuntime {
    pub fn new(settings: BudgetSettings) -> Self {
        Self { settings, samples: Vec::new(), tick: 0, over_budget: 0 }
    }

    pub fn settings(&self) -> &BudgetSettings { &self.settings }
    pub fn samples(&self) -> &[FrameSample] { &self.samples }
    pub fn over_budget(&self) -> u64 { self.over_budget }

    /// Record a stage cost for the current tick. Returns whether the stage
    /// reached the configured warning threshold (budget times warn_ratio).
    pub fn record(&mut self, stage: String, micros: u64) -> Result<bool> {
        if stage.trim().is_empty() {
            return Err(KeystoneError::invalid("frame budget stage must be non-blank"));
        }
        // Fixed-point (1/1000) comparison: the threshold is derived from the
        // f64 ratio once, then compared as integers so boundary decisions are
        // stable across runs and overflow-free for large microsecond values.
        let threshold = (self.settings.budget_micros as f64 * self.settings.warn_ratio * 1000.0) as u64;
        let expensive = (micros as u128) * 1000 >= threshold as u128;
        if self.samples.len() >= self.settings.max_samples {
            self.samples.remove(0);
        }
        self.samples.push(FrameSample { tick: self.tick, stage, micros });
        Ok(expensive)
    }

    /// Close the current tick. dt is validated but deliberately unused: the
    /// tracker counts recorded microseconds, not elapsed wall-clock time.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("frame budget step must be positive and finite"));
        }
        let total: u128 = self.samples.iter()
            .filter(|sample| sample.tick == self.tick)
            .map(|sample| sample.micros as u128)
            .sum();
        if total > self.settings.budget_micros as u128 {
            self.over_budget += 1;
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "samples": self.samples.len(),
            "over_budget": self.over_budget,
            "warn_ratio": self.settings.warn_ratio,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "samples": self.samples.iter().map(FrameSample::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
            "over_budget": self.over_budget,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("frame budget state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported frame budget schema: {schema}")));
        }
        let settings = BudgetSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("frame budget state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        if let Some(items) = value.get("samples").and_then(Value::as_array) {
            if items.len() > runtime.settings.max_samples {
                return Err(KeystoneError::invalid("frame budget sample history exceeds capacity"));
            }
            for item in items {
                runtime.samples.push(FrameSample::from_json(item)?);
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("frame budget state needs a tick"))?;
        runtime.over_budget = value.get("over_budget").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("frame budget state needs over_budget"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_budget() {
        assert!(BudgetSettings::new(0, 64, 0.8).is_err());
        assert!(BudgetSettings::new(16_000, 0, 0.8).is_err());
        assert!(BudgetSettings::new(16_000, 64, -0.1).is_err());
        assert!(BudgetSettings::new(16_000, 64, 1.1).is_err());
        assert!(BudgetSettings::new(16_000, 64, f64::NAN).is_err());
        assert!(BudgetSettings::new(16_000, 64, f64::INFINITY).is_err());
        let settings = BudgetSettings::new(16_000, 64, 0.8).unwrap();
        assert_eq!(settings.report()["budget_micros"], 16_000);
        assert_eq!(BudgetSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn record_flags_expensive_stage() {
        let mut runtime = BudgetRuntime::new(BudgetSettings::new(16_000, 64, 0.8).unwrap());
        assert!(!runtime.record("cheap".to_string(), 1_000).unwrap());
        assert!(runtime.record("expensive".to_string(), 12_800).unwrap());
        assert_eq!(runtime.samples().len(), 2);
        assert_eq!(runtime.samples()[1].stage, "expensive");
        assert_eq!(runtime.samples()[1].tick, 0);
        assert!(runtime.record("  ".to_string(), 100).is_err());
        assert_eq!(runtime.samples().len(), 2, "a rejected record must not mutate state");
    }
}
