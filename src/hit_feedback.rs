//! Deterministic, CPU-only hit feedback / damage-number tracker with capped replayable events.
//!
//! Every hit is recorded as an immutable event and folded into a per-target
//! total. Kind multipliers are applied at record time so two runtimes fed the
//! same hits and steps produce identical reports and JSON snapshots. There is
//! no GPU path and no dependency on another gameplay runtime.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// Category of a hit, which selects the applied damage multiplier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitKind {
    Normal,
    Critical,
    Blocked,
    Miss,
}

impl HitKind {
    /// Stable wire name used by JSON snapshots and reports.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Critical => "critical",
            Self::Blocked => "blocked",
            Self::Miss => "miss",
        }
    }

    /// Parse a wire name, rejecting anything unknown.
    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "normal" => Ok(Self::Normal),
            "critical" => Ok(Self::Critical),
            "blocked" => Ok(Self::Blocked),
            "miss" => Ok(Self::Miss),
            other => Err(KeystoneError::invalid(format!("unknown hit kind: {other}"))),
        }
    }
}

/// One immutable record in the retained hit event stream. The amount is the
/// raw incoming amount; the multiplier is applied when the event is recorded.
#[derive(Debug, Clone, PartialEq)]
pub struct HitEvent {
    pub tick: u64,
    pub target: u64,
    pub amount: f64,
    pub kind: HitKind,
}

impl HitEvent {
    pub fn to_json(&self) -> Value {
        json!({
            "tick": self.tick,
            "target": self.target,
            "amount": self.amount,
            "kind": self.kind.as_str(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = read_u64(value, "tick")?;
        let target = read_u64(value, "target")?;
        let amount = value.get("amount").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("hit event needs a numeric amount"))?;
        if !amount.is_finite() || amount < 0.0 {
            return Err(KeystoneError::invalid("hit event amount must be finite and non-negative"));
        }
        let kind = HitKind::from_str(value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("hit event needs a kind"))?)?;
        Ok(Self { tick, target, amount, kind })
    }
}

/// Event capacity and the multipliers used for critical and blocked hits.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedbackSettings {
    pub max_events: usize,
    pub crit_multiplier: f64,
    pub block_multiplier: f64,
}

impl FeedbackSettings {
    pub fn new(max_events: usize, crit_multiplier: f64, block_multiplier: f64) -> Result<Self> {
        if max_events == 0 {
            return Err(KeystoneError::invalid("feedback capacity must be positive"));
        }
        if !crit_multiplier.is_finite() || crit_multiplier <= 0.0 {
            return Err(KeystoneError::invalid("critical multiplier must be positive and finite"));
        }
        if !block_multiplier.is_finite() || block_multiplier <= 0.0 {
            return Err(KeystoneError::invalid("block multiplier must be positive and finite"));
        }
        Ok(Self { max_events, crit_multiplier, block_multiplier })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_events": self.max_events,
            "crit_multiplier": self.crit_multiplier,
            "block_multiplier": self.block_multiplier,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_events = read_usize(value, "max_events")?;
        let crit_multiplier = value.get("crit_multiplier").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("feedback settings need crit_multiplier"))?;
        let block_multiplier = value.get("block_multiplier").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("feedback settings need block_multiplier"))?;
        Self::new(max_events, crit_multiplier, block_multiplier)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// Fixed-step hit feedback state. One step advances the tick by exactly one.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedbackRuntime {
    settings: FeedbackSettings,
    events: Vec<HitEvent>,
    totals: BTreeMap<u64, f64>,
    tick: u64,
}

impl FeedbackRuntime {
    pub fn new(settings: FeedbackSettings) -> Self {
        Self { settings, events: Vec::new(), totals: BTreeMap::new(), tick: 0 }
    }

    pub fn settings(&self) -> &FeedbackSettings { &self.settings }

    pub fn events(&self) -> &[HitEvent] { &self.events }

    pub fn totals(&self) -> &BTreeMap<u64, f64> { &self.totals }

    /// Record a hit at the current tick and return the applied amount.
    /// The event history is a FIFO capped at max_events.
    pub fn record(&mut self, target: u64, amount: f64, kind: HitKind) -> Result<f64> {
        if !amount.is_finite() || amount < 0.0 {
            return Err(KeystoneError::invalid("hit amount must be finite and non-negative"));
        }
        let multiplier = match kind {
            HitKind::Normal => 1.0,
            HitKind::Critical => self.settings.crit_multiplier,
            HitKind::Blocked => self.settings.block_multiplier,
            HitKind::Miss => 0.0,
        };
        let applied = amount * multiplier;
        if self.events.len() >= self.settings.max_events {
            self.events.remove(0);
        }
        self.events.push(HitEvent { tick: self.tick, target, amount, kind });
        *self.totals.entry(target).or_insert(0.0) += applied;
        Ok(applied)
    }

    /// Advance one tick and return the summary report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("feedback step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "events": self.events.len(),
            "targets": self.totals.len(),
            "total": self.totals.values().sum::<f64>(),
        })
    }

    pub fn to_json(&self) -> Value {
        let totals: BTreeMap<String, f64> = self.totals.iter()
            .map(|(target, amount)| (target.to_string(), *amount))
            .collect();
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "events": self.events.iter().map(HitEvent::to_json).collect::<Vec<_>>(),
            "totals": totals,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("feedback state needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid(format!("unsupported feedback schema: {schema}")));
        }
        let settings = FeedbackSettings::from_json(value.get("settings")
            .ok_or_else(|| KeystoneError::invalid("feedback state needs settings"))?)?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("events").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_events {
                return Err(KeystoneError::invalid("feedback event history exceeds capacity"));
            }
            for entry in entries {
                runtime.events.push(HitEvent::from_json(entry)?);
            }
        }
        if let Some(totals) = value.get("totals").and_then(Value::as_object) {
            for (target, amount) in totals {
                let target = target.parse::<u64>().map_err(|_|
                    KeystoneError::invalid("feedback totals target must be numeric"))?;
                let amount = amount.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("feedback total must be numeric"))?;
                if !amount.is_finite() || amount < 0.0 {
                    return Err(KeystoneError::invalid("feedback total must be finite and non-negative"));
                }
                runtime.totals.insert(target, amount);
            }
        }
        runtime.tick = read_u64(value, "tick")?;
        Ok(runtime)
    }
}

fn read_u64(value: &Value, key: &str) -> Result<u64> {
    value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("feedback needs a numeric {key}")))
}

fn read_usize(value: &Value, key: &str) -> Result<usize> {
    let raw = read_u64(value, key)?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("feedback {key} is too large")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_multiplier() {
        assert!(FeedbackSettings::new(8, 2.0, 0.0).is_err());
        assert!(FeedbackSettings::new(8, 0.0, 0.25).is_err());
        assert!(FeedbackSettings::new(8, -1.0, 0.25).is_err());
        assert!(FeedbackSettings::new(8, 2.0, f64::NAN).is_err());
        assert!(FeedbackSettings::new(8, f64::INFINITY, 0.25).is_err());
        assert!(FeedbackSettings::new(0, 2.0, 0.25).is_err());
        let settings = FeedbackSettings::new(8, 2.0, 0.25).unwrap();
        assert_eq!(FeedbackSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_events"], 8);
        assert_eq!(settings.report()["crit_multiplier"], 2.0);
    }

    #[test]
    fn miss_applies_zero() {
        let mut runtime = FeedbackRuntime::new(FeedbackSettings::new(4, 2.0, 0.25).unwrap());
        assert_eq!(runtime.record(7, 10.0, HitKind::Miss).unwrap(), 0.0);
        assert_eq!(runtime.totals()[&7], 0.0);
        assert_eq!(runtime.events().len(), 1);
        assert_eq!(runtime.events()[0].kind, HitKind::Miss);
        assert_eq!(runtime.record(7, 10.0, HitKind::Critical).unwrap(), 20.0);
        assert_eq!(runtime.totals()[&7], 20.0);
        assert!(runtime.record(7, -1.0, HitKind::Normal).is_err());
        assert!(runtime.record(7, f64::NAN, HitKind::Normal).is_err());
        assert!(runtime.step(0.0).is_err());
    }
}
