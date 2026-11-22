//! Deterministic action logs and stable state hashes (port of `keystone.replay`).

use crate::error::{KeystoneError, Result};
use crate::hash::blake2b_128_hex;
use crate::input::ActionState;
use crate::persistence::{read_json, write_json_atomic};
use serde_json::{json, Value};

pub const FIXED_STEP: f64 = 1.0 / 60.0;

/// Normalise `-0.0` to `0.0` so identical states hash identically everywhere.
fn canonical(value: &Value) -> Value {
    match value {
        Value::Number(n) if n.as_f64() == Some(0.0) && n.is_f64() && n.as_f64().unwrap().is_sign_negative() => {
            json!(0.0)
        }
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), canonical(v))).collect()),
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

/// Hash a JSON-safe payload deterministically (compact, sorted keys, BLAKE2b-128).
pub fn stable_hash(payload: &Value) -> Result<String> {
    let canonical = canonical(payload);
    let text = serde_json::to_string(&canonical)?;
    Ok(blake2b_128_hex(text.as_bytes()))
}

/// A deterministic log of sampled actions.
#[derive(Debug, Clone)]
pub struct CommandLog {
    pub seed: u64,
    pub step: f64,
    pub frames: Vec<Value>,
}

impl CommandLog {
    pub fn new(seed: u64, step: f64) -> Result<Self> {
        if !step.is_finite() || step <= 0.0 {
            return Err(KeystoneError::invalid("command-log step must be a positive finite number"));
        }
        Ok(Self { seed, step, frames: Vec::new() })
    }

    pub fn with_defaults(seed: u64) -> Self {
        Self::new(seed, FIXED_STEP).expect("default step is valid")
    }

    pub fn record(&mut self, actions: &ActionState) {
        self.frames.push(actions.to_json());
    }

    pub fn to_json(&self) -> Value {
        json!({ "seed": self.seed, "step": self.step, "frames": self.frames })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| {
            KeystoneError::invalid("command log must be a mapping")
        })?;
        let seed = match obj.get("seed") {
            Some(Value::Number(n)) => n.as_u64().ok_or_else(|| {
                KeystoneError::invalid("command-log seed must be a non-negative integer")
            })?,
            _ => return Err(KeystoneError::invalid("command-log seed must be an integer")),
        };
        let step = match obj.get("step") {
            None => FIXED_STEP,
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            _ => return Err(KeystoneError::invalid("command-log step must be a real number")),
        };
        let frames = match obj.get("frames") {
            None => Vec::new(),
            Some(Value::Array(items)) => items.clone(),
            _ => return Err(KeystoneError::invalid("command-log frames must be a list")),
        };
        Self::new(seed, step).map(|mut log| { log.frames = frames; log })
    }

    pub fn save(&self, path: impl AsRef<std::path::Path>) -> Result<()> {
        write_json_atomic(path, &self.to_json(), true)
    }

    pub fn load(path: impl AsRef<std::path::Path>) -> Result<Self> {
        Self::from_json(&read_json(path)?)
    }

    pub fn replay_actions(&self) -> Result<Vec<ActionState>> {
        self.frames.iter().map(ActionState::from_json).collect()
    }

    /// Replay a log against a deterministic update function and return a report.
    pub fn run<F, S>(&self, seed: u64, mut factory: F, mut snapshot: S) -> Result<Value>
    where
        F: FnMut() -> Value,
        S: FnMut(&mut Value, f64, &ActionState),
    {
        let mut stream = crate::rng::RandomStream::new(seed);
        let mut state = factory();
        for action in self.replay_actions()? {
            snapshot(&mut state, self.step, &action);
            let _ = stream.next_u64();
        }
        let hash = stable_hash(&state)?;
        Ok(json!({
            "ok": true,
            "frames": self.frames.len(),
            "step": self.step,
            "seed": seed,
            "final": state,
            "hash": hash,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_hash_matches_python_canonical_form() {
        let hash = stable_hash(&json!({"b": 2.0, "a": 1.0})).unwrap();
        assert_eq!(hash.len(), 32);
        assert_eq!(hash, stable_hash(&json!({"a": 1.0, "b": 2.0})).unwrap());
        assert_eq!(stable_hash(&json!({"z": -0.0})).unwrap(), stable_hash(&json!({"z": 0.0})).unwrap());
    }

    #[test]
    fn command_log_record_round_trip_and_run() {
        let mut log = CommandLog::with_defaults(11);
        let state = ActionState::default();
        log.record(&state);
        let doc = log.to_json();
        let restored = CommandLog::from_json(&doc).unwrap();
        assert_eq!(restored.seed, 11);
        assert_eq!(restored.replay_actions().unwrap().len(), 1);
        assert!(CommandLog::new(1, 0.0).is_err());
        let report = restored.run(11, || json!({"time": 0.0}), |state, dt, _| {
            state["time"] = json!(state["time"].as_f64().unwrap() + dt);
        }).unwrap();
        assert_eq!(report["ok"], true);
        assert_eq!(report["final"]["time"], FIXED_STEP);
    }
}
