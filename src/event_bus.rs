//! Deterministic gameplay event bus with serialized subscriptions.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// One delivered gameplay event with its ordered subscriber list.
#[derive(Debug, Clone, PartialEq)]
pub struct GameEvent {
    pub tick: u64,
    pub kind: String,
    pub payload: Value,
    pub subscribers: Vec<String>,
}

impl GameEvent {
    pub fn to_json(&self) -> Value {
        json!({"tick": self.tick, "kind": self.kind, "payload": self.payload,
            "subscribers": self.subscribers})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Ok(Self {
            tick: value.get("tick").and_then(Value::as_u64).unwrap_or(0),
            kind: value.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
            payload: value.get("payload").cloned()
                .ok_or_else(|| KeystoneError::invalid("event payload is required"))?,
            subscribers: value.get("subscribers").and_then(Value::as_array)
                .map(|entries| entries.iter().filter_map(|entry| entry.as_str().map(str::to_string))
                    .collect()).unwrap_or_default(),
        })
    }

    pub fn report(&self) -> Value {
        json!({"tick": self.tick, "kind": self.kind, "subscribers": self.subscribers.len()})
    }
}

/// Fixed-step event bus with deterministic delivery and replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct EventBus {
    subscriptions: BTreeMap<String, Vec<String>>,
    log: Vec<GameEvent>,
    tick: u64,
}

impl Default for EventBus {
    fn default() -> Self { Self { subscriptions: BTreeMap::new(), log: Vec::new(), tick: 0 } }
}

impl EventBus {
    pub fn new() -> Self { Self::default() }

    pub fn subscribe(&mut self, subscriber: &str, kind: &str) -> Result<()> {
        if subscriber.trim().is_empty() || kind.trim().is_empty() {
            return Err(KeystoneError::invalid("subscription needs a subscriber and event kind"));
        }
        let list = self.subscriptions.entry(kind.to_string()).or_default();
        if !list.contains(&subscriber.to_string()) {
            list.push(subscriber.to_string());
            list.sort();
        }
        Ok(())
    }

    pub fn emit(&mut self, kind: &str, payload: Value) -> Result<()> {
        let subscribers = self.subscriptions.get(kind)
            .ok_or_else(|| KeystoneError::invalid("no subscribers for event kind"))?
            .clone();
        self.log.push(GameEvent { tick: self.tick, kind: kind.to_string(), payload, subscribers });
        Ok(())
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("event step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn log(&self) -> &[GameEvent] { &self.log }

    pub fn drain(&self, since_tick: u64) -> Vec<GameEvent> {
        self.log.iter().filter(|event| event.tick >= since_tick).cloned().collect()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1, "tick": self.tick,
            "subscriptions": self.subscriptions,
            "log": self.log.iter().map(|event| event.to_json()).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let mut bus = Self::new();
        if let Some(subscriptions) = value.get("subscriptions").and_then(Value::as_object) {
            for (kind, subscribers) in subscriptions {
                for subscriber in subscribers.as_array()
                    .ok_or_else(|| KeystoneError::invalid("subscription list must be an array"))? {
                    bus.subscribe(subscriber.as_str()
                        .ok_or_else(|| KeystoneError::invalid("subscriber must be text"))?,
                        kind)?;
                }
            }
        }
        if let Some(log) = value.get("log").and_then(Value::as_array) {
            for entry in log { bus.log.push(GameEvent::from_json(entry)?); }
        }
        bus.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(bus)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "events": self.log.len(),
            "kinds": self.subscriptions.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bus_rejects_unsubscribed_event() {
        let mut bus = EventBus::new();
        assert!(bus.emit("missing", json!({})).is_err());
    }

    #[test]
    fn duplicate_subscriptions_are_ignored() {
        let mut bus = EventBus::new();
        bus.subscribe("a", "x").unwrap();
        bus.subscribe("a", "x").unwrap();
        bus.emit("x", json!({})).unwrap();
        assert_eq!(bus.log()[0].subscribers, vec!["a"]);
    }
}
