//! Deterministic, CPU-only save migration planner with replayable step rules.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// One directed version upgrade rule: `from` must be strictly less than `to`.
#[derive(Debug, Clone, PartialEq)]
pub struct MigrationStep {
    pub from: u32,
    pub to: u32,
    pub rule: String,
}

fn u32_field(value: &Value, key: &str) -> Result<u32> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("migration needs {key}")))?;
    u32::try_from(raw).map_err(|_| KeystoneError::invalid(format!("migration {key} is too large")))
}

fn usize_field(value: &Value, key: &str) -> Result<usize> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("migration settings need {key}")))?;
    usize::try_from(raw).map_err(|_| KeystoneError::invalid(format!("migration {key} is too large")))
}

impl MigrationStep {
    pub fn to_json(&self) -> Value {
        json!({"from": self.from, "to": self.to, "rule": self.rule})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let from = u32_field(value, "from")?;
        let to = u32_field(value, "to")?;
        let rule = value.get("rule").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("migration step needs a rule"))?;
        if rule.trim().is_empty() {
            return Err(KeystoneError::invalid("migration step rule must be non-blank"));
        }
        if from >= to {
            return Err(KeystoneError::invalid("migration step must move forward"));
        }
        Ok(Self { from, to, rule: rule.to_string() })
    }
}

/// Version bounds and the registered-step capacity of a migration runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct MigrationSettings {
    pub current_version: u32,
    pub min_version: u32,
    pub max_steps: usize,
}

impl MigrationSettings {
    pub fn new(current_version: u32, min_version: u32, max_steps: usize) -> Result<Self> {
        if current_version < min_version {
            return Err(KeystoneError::invalid("current version must be at least the minimum version"));
        }
        if max_steps == 0 {
            return Err(KeystoneError::invalid("migration step capacity must be positive"));
        }
        Ok(Self { current_version, min_version, max_steps })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "current_version": self.current_version,
            "min_version": self.min_version,
            "max_steps": self.max_steps,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            u32_field(value, "current_version")?,
            u32_field(value, "min_version")?,
            usize_field(value, "max_steps")?,
        )
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// Deterministic outcome of planning a migration between two versions.
#[derive(Debug, Clone, PartialEq)]
pub struct MigrationResult {
    pub from: u32,
    pub to: u32,
    pub steps: Vec<String>,
    pub migrated: bool,
}

/// Fixed-step runtime that owns the registered migration rules.
pub struct MigrationRuntime {
    settings: MigrationSettings,
    steps: Vec<MigrationStep>,
    tick: u64,
}

impl MigrationRuntime {
    pub fn new(settings: MigrationSettings) -> Self {
        Self { settings, steps: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &MigrationSettings { &self.settings }

    pub fn steps(&self) -> &[MigrationStep] { &self.steps }

    /// Register a forward step and keep the table sorted by `(from, to)`.
    pub fn add_step(&mut self, step: MigrationStep) -> Result<()> {
        if step.from >= step.to || step.to > self.settings.current_version {
            return Err(KeystoneError::invalid("migration step must move forward"));
        }
        if step.rule.trim().is_empty() {
            return Err(KeystoneError::invalid("migration step rule must be non-blank"));
        }
        if self.steps.iter().any(|entry| entry.from == step.from && entry.to == step.to) {
            return Err(KeystoneError::invalid(format!(
                "duplicate migration step {} -> {}", step.from, step.to)));
        }
        if self.steps.len() >= self.settings.max_steps {
            return Err(KeystoneError::invalid("migration step capacity reached"));
        }
        self.steps.push(step);
        self.steps.sort_by_key(|entry| (entry.from, entry.to));
        Ok(())
    }

    /// Plan the ordered rule sequence from `from` up to the current version.
    pub fn plan(&self, from: u32) -> Result<MigrationResult> {
        if from < self.settings.min_version || from > self.settings.current_version {
            return Err(KeystoneError::invalid(format!("migration version out of range: {from}")));
        }
        let mut version = from;
        let mut rules = Vec::new();
        while version < self.settings.current_version {
            let step = self.steps.iter().find(|entry| entry.from == version)
                .ok_or_else(|| KeystoneError::invalid(format!(
                    "no migration step from version {version}")))?;
            rules.push(step.rule.clone());
            version = step.to;
        }
        Ok(MigrationResult {
            from,
            to: self.settings.current_version,
            steps: rules,
            migrated: from != self.settings.current_version,
        })
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("migration step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "steps": self.steps.len(),
            "current_version": self.settings.current_version,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "steps": self.steps.iter().map(MigrationStep::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("migration state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported migration schema: {schema}")));
        }
        let settings = MigrationSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("migration state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("steps").and_then(Value::as_array) {
            for entry in entries {
                runtime.add_step(MigrationStep::from_json(entry)?)?;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("migration state needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_version() {
        assert!(MigrationSettings::new(1, 2, 4).is_err());
        assert!(MigrationSettings::new(1, 1, 0).is_err());
        assert!(MigrationSettings::new(5, 1, 16).is_ok());
        let settings = MigrationSettings::new(5, 1, 16).unwrap();
        assert_eq!(MigrationSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert!(MigrationSettings::from_json(
            &json!({"current_version": 2, "min_version": 3, "max_steps": 4})).is_err());
    }

    #[test]
    fn plan_is_deterministic() {
        let mut runtime = MigrationRuntime::new(MigrationSettings::new(5, 1, 16).unwrap());
        runtime.add_step(MigrationStep { from: 1, to: 2, rule: "one-to-two".into() }).unwrap();
        runtime.add_step(MigrationStep { from: 2, to: 3, rule: "two-to-three".into() }).unwrap();
        runtime.add_step(MigrationStep { from: 3, to: 5, rule: "three-to-five".into() }).unwrap();
        let plan = runtime.plan(1).unwrap();
        assert_eq!(plan, runtime.plan(1).unwrap());
        assert_eq!(plan.from, 1);
        assert_eq!(plan.to, 5);
        assert_eq!(plan.steps, vec!["one-to-two", "two-to-three", "three-to-five"]);
        assert!(plan.migrated);
        let current = runtime.plan(5).unwrap();
        assert!(!current.migrated);
        assert!(current.steps.is_empty());
        assert!(runtime.plan(0).is_err());
        assert!(runtime.plan(6).is_err());
        assert!(runtime.add_step(MigrationStep { from: 1, to: 2, rule: "dup".into() }).is_err());
        assert!(runtime.add_step(MigrationStep { from: 4, to: 4, rule: "flat".into() }).is_err());
        assert!(runtime.add_step(MigrationStep { from: 4, to: 5, rule: "  ".into() }).is_err());
    }
}
