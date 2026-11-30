//! Deterministic, CPU-only scheduled event clock with capped replayable history.
//!
//! Events are scheduled at absolute ticks (now + delay_ticks), released when
//! the clock reaches that tick, and retained in a FIFO fired log. All ordering
//! is by (tick, id) so two runtimes fed the same operations produce identical
//! reports and JSON snapshots.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Fixed capacities for pending and retained scheduled events.
#[derive(Debug, Clone, PartialEq)]
pub struct SchedulerSettings {
    pub max_pending: usize,
    pub max_fired: usize,
}

fn usize_field(value: &Value, key: &str) -> Result<usize> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("scheduler settings need {key}")))?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("scheduler {key} is too large")))
}

impl SchedulerSettings {
    pub fn new(max_pending: usize, max_fired: usize) -> Result<Self> {
        if max_pending == 0 || max_fired == 0 {
            return Err(KeystoneError::invalid("scheduler capacities must be positive"));
        }
        Ok(Self { max_pending, max_fired })
    }

    pub fn to_json(&self) -> Value {
        json!({"max_pending": self.max_pending, "max_fired": self.max_fired})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(usize_field(value, "max_pending")?, usize_field(value, "max_fired")?)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// One immutable scheduled event record.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledEvent {
    pub id: u64,
    pub tick: u64,
    pub kind: String,
    pub payload: String,
}

impl ScheduledEvent {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "tick": self.tick,
            "kind": self.kind,
            "payload": self.payload,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("scheduled event needs an id"))?;
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("scheduled event needs a tick"))?;
        let kind = value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("scheduled event needs a kind"))?;
        let payload = value.get("payload").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("scheduled event needs a payload"))?;
        Ok(Self { id, tick, kind: kind.to_string(), payload: payload.to_string() })
    }
}

/// Fixed-step scheduled event clock with replayable state.
pub struct SchedulerRuntime {
    settings: SchedulerSettings,
    pending: Vec<ScheduledEvent>,
    fired: Vec<ScheduledEvent>,
    now: u64,
    seq: u64,
}

impl SchedulerRuntime {
    pub fn new(settings: SchedulerSettings) -> Self {
        Self { settings, pending: Vec::new(), fired: Vec::new(), now: 0, seq: 0 }
    }

    pub fn settings(&self) -> &SchedulerSettings { &self.settings }

    pub fn pending(&self) -> &[ScheduledEvent] { &self.pending }

    pub fn fired(&self) -> &[ScheduledEvent] { &self.fired }

    pub fn now(&self) -> u64 { self.now }

    /// Queue an event for delay_ticks from now. A zero delay is due on the
    /// next step. Returns the monotonically increasing event id.
    pub fn schedule(&mut self, delay_ticks: u64, kind: String, payload: String) -> Result<u64> {
        if kind.trim().is_empty() {
            return Err(KeystoneError::invalid("scheduled event needs a non-blank kind"));
        }
        if self.pending.len() >= self.settings.max_pending {
            return Err(KeystoneError::invalid("scheduler pending capacity reached"));
        }
        let tick = self.now.checked_add(delay_ticks)
            .ok_or_else(|| KeystoneError::invalid("scheduled tick overflow"))?;
        let id = self.seq;
        self.pending.push(ScheduledEvent { id, tick, kind, payload });
        self.seq += 1;
        Ok(id)
    }

    /// Remove a still-pending event by id. Returns whether one was removed.
    pub fn cancel(&mut self, id: u64) -> Result<bool> {
        if let Some(pos) = self.pending.iter().position(|event| event.id == id) {
            self.pending.remove(pos);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn push_fired(&mut self, event: ScheduledEvent) {
        if self.fired.len() >= self.settings.max_fired {
            self.fired.remove(0);
        }
        self.fired.push(event);
    }

    /// Release every event due at or before the current tick, in (tick, id)
    /// order, then advance the clock by one tick.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("scheduler step must be positive and finite"));
        }
        let now = self.now;
        let mut due = Vec::new();
        let mut index = 0;
        while index < self.pending.len() {
            if self.pending[index].tick <= now {
                due.push(self.pending.remove(index));
            } else {
                index += 1;
            }
        }
        due.sort_by_key(|event| (event.tick, event.id));
        for event in due {
            self.push_fired(event);
        }
        self.now += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "now": self.now,
            "pending": self.pending.len(),
            "fired": self.fired.len(),
            "seq": self.seq,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "pending": self.pending.iter().map(ScheduledEvent::to_json).collect::<Vec<_>>(),
            "fired": self.fired.iter().map(ScheduledEvent::to_json).collect::<Vec<_>>(),
            "now": self.now,
            "seq": self.seq,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("scheduler state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported scheduler schema: {schema}")));
        }
        let settings = SchedulerSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("scheduler state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("pending").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_pending {
                return Err(KeystoneError::invalid("scheduler pending history exceeds capacity"));
            }
            for entry in entries { runtime.pending.push(ScheduledEvent::from_json(entry)?); }
        }
        if let Some(entries) = value.get("fired").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_fired {
                return Err(KeystoneError::invalid("scheduler fired history exceeds capacity"));
            }
            for entry in entries { runtime.fired.push(ScheduledEvent::from_json(entry)?); }
        }
        runtime.now = value.get("now").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("scheduler state needs now"))?;
        runtime.seq = value.get("seq").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("scheduler state needs seq"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(SchedulerSettings::new(0, 4).is_err());
        assert!(SchedulerSettings::new(4, 0).is_err());
        assert!(SchedulerSettings::new(1, 1).is_ok());
    }

    #[test]
    fn schedule_fires_in_tick_order() {
        let mut runtime = SchedulerRuntime::new(SchedulerSettings::new(8, 8).unwrap());
        let a = runtime.schedule(2, "a".to_string(), "A".to_string()).unwrap();
        let b = runtime.schedule(1, "b".to_string(), "B".to_string()).unwrap();
        let c = runtime.schedule(0, "c".to_string(), "C".to_string()).unwrap();
        assert_eq!(runtime.pending().len(), 3);
        runtime.step(1.0).unwrap();
        assert_eq!(runtime.fired().len(), 1);
        assert_eq!(runtime.fired()[0].id, c);
        runtime.step(1.0).unwrap();
        assert_eq!(runtime.fired().len(), 2);
        assert_eq!(runtime.fired()[1].id, b);
        runtime.step(1.0).unwrap();
        assert_eq!(runtime.fired().len(), 3);
        assert_eq!(runtime.fired()[2].id, a);
        assert_eq!(runtime.now(), 3);
        assert!(runtime.pending().is_empty());
    }
}
