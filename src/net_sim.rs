//! Deterministic network link impairment simulator.
//!
//! Models latency, jitter, loss and reordering for a sequence of packets. A
//! private u64 LCG keeps replay independent of the engine RNG: the same
//! settings, seed and call order always produce the same delivery behaviour.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Immutable link impairment settings; build through `new` to validate them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkSettings {
    pub base_latency_ticks: u32,
    pub jitter_ticks: u32,
    pub loss_permille: u32,
    pub reorder_window: u32,
    pub max_in_flight: usize,
    pub seed: u64,
}

impl LinkSettings {
    pub fn new(
        base_latency_ticks: u32,
        jitter_ticks: u32,
        loss_permille: u32,
        reorder_window: u32,
        max_in_flight: usize,
        seed: u64,
    ) -> Result<Self> {
        if loss_permille > 1000 {
            return Err(KeystoneError::invalid("loss_permille must be <= 1000"));
        }
        if max_in_flight == 0 {
            return Err(KeystoneError::invalid("max_in_flight must be > 0"));
        }
        if u64::from(reorder_window) > max_in_flight as u64 {
            return Err(KeystoneError::invalid("reorder_window must be <= max_in_flight"));
        }
        Ok(Self {
            base_latency_ticks, jitter_ticks, loss_permille,
            reorder_window, max_in_flight, seed,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "base_latency_ticks": self.base_latency_ticks,
            "jitter_ticks": self.jitter_ticks,
            "loss_permille": self.loss_permille,
            "reorder_window": self.reorder_window,
            "max_in_flight": self.max_in_flight,
            "seed": self.seed,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let base_latency_ticks = Self::u32_field(value, "base_latency_ticks")?;
        let jitter_ticks = Self::u32_field(value, "jitter_ticks")?;
        let loss_permille = Self::u32_field(value, "loss_permille")?;
        let reorder_window = Self::u32_field(value, "reorder_window")?;
        let max_in_flight = value.get("max_in_flight").and_then(Value::as_u64)
            .and_then(|number| usize::try_from(number).ok())
            .ok_or_else(|| KeystoneError::invalid("max_in_flight must be a positive integer"))?;
        let seed = value.get("seed").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("seed must be an integer"))?;
        Self::new(
            base_latency_ticks, jitter_ticks, loss_permille,
            reorder_window, max_in_flight, seed,
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "loss_permille": self.loss_permille,
            "max_in_flight": self.max_in_flight,
        })
    }

    fn u32_field(value: &Value, key: &str) -> Result<u32> {
        value.get(key).and_then(Value::as_u64)
            .and_then(|number| u32::try_from(number).ok())
            .ok_or_else(|| KeystoneError::invalid(format!("{key} must be a u32")))
    }
}

/// One packet travelling through the impaired link.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkPacket {
    pub sequence: u64,
    pub due_tick: u64,
    pub payload: Vec<u8>,
}

impl LinkPacket {
    fn to_json(&self) -> Value {
        json!({
            "sequence": self.sequence,
            "due_tick": self.due_tick,
            "payload": self.payload,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let sequence = value.get("sequence").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("packet sequence is required"))?;
        let due_tick = value.get("due_tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("packet due_tick is required"))?;
        let payload = value.get("payload").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("packet payload must be bytes"))?
            .iter().map(|byte| byte.as_u64()
                .and_then(|number| u8::try_from(number).ok())
                .ok_or_else(|| KeystoneError::invalid("packet payload byte is invalid")))
            .collect::<Result<Vec<u8>>>()?;
        Ok(Self { sequence, due_tick, payload })
    }
}

/// Fixed-step link simulator: advance with `step`, collect with `drain`.
pub struct LinkSimulator {
    settings: LinkSettings,
    state: u64,
    inflight: Vec<LinkPacket>,
    delivered: Vec<LinkPacket>,
    tick: u64,
    dropped: u64,
    reordered: u64,
}

impl LinkSimulator {
    /// Fresh simulator at tick 0; no implicit step is performed.
    pub fn new(settings: LinkSettings) -> Self {
        let state = settings.seed;
        Self {
            settings, state,
            inflight: Vec::new(), delivered: Vec::new(),
            tick: 0, dropped: 0, reordered: 0,
        }
    }

    pub fn settings(&self) -> &LinkSettings { &self.settings }
    pub fn delivered(&self) -> &[LinkPacket] { &self.delivered }
    pub fn tick(&self) -> u64 { self.tick }
    pub fn dropped(&self) -> u64 { self.dropped }
    pub fn reordered(&self) -> u64 { self.reordered }

    /// Advance the private LCG and return the new state.
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.state
    }

    /// Enqueue one packet. `false` means it was lost to the link; overflow
    /// still returns `true` (the packet was sent, then dropped by the queue).
    pub fn send(&mut self, sequence: u64, payload: Vec<u8>) -> Result<bool> {
        if self.next() % 1000 < u64::from(self.settings.loss_permille) {
            self.dropped += 1;
            return Ok(false);
        }
        let jitter = self.next() % (u64::from(self.settings.jitter_ticks) + 1);
        let reorder = self.next() % (u64::from(self.settings.reorder_window) + 1);
        let due_tick = self.tick + u64::from(self.settings.base_latency_ticks) + jitter + reorder;
        if self.settings.reorder_window > 0 && (self.next() & 1) == 1 {
            self.reordered += 1;
        }
        self.inflight.push(LinkPacket { sequence, due_tick, payload });
        if self.inflight.len() > self.settings.max_in_flight {
            let victim = self.inflight.iter().enumerate()
                .min_by_key(|(_, packet)| (packet.due_tick, packet.sequence))
                .map(|(index, _)| index);
            if let Some(index) = victim {
                self.inflight.remove(index);
                self.dropped += 1;
            }
        }
        Ok(true)
    }

    /// Advance one fixed tick and deliver every packet whose due tick passed.
    pub fn step(&mut self) -> Result<Value> {
        self.tick += 1;
        let mut ready = Vec::new();
        let mut pending = Vec::with_capacity(self.inflight.len());
        for packet in std::mem::take(&mut self.inflight) {
            if packet.due_tick <= self.tick { ready.push(packet); } else { pending.push(packet); }
        }
        self.inflight = pending;
        ready.sort_by(|left, right| {
            (left.due_tick, left.sequence).cmp(&(right.due_tick, right.sequence))
        });
        self.delivered.extend(ready);
        Ok(self.report())
    }

    /// Take the delivered packets, leaving the simulator's buffer empty.
    pub fn drain(&mut self) -> Vec<LinkPacket> {
        std::mem::take(&mut self.delivered)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "inflight": self.inflight.len(),
            "delivered": self.delivered.len(),
            "dropped": self.dropped,
            "reordered": self.reordered,
            "seed": self.settings.seed,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "state": self.state,
            "inflight": self.inflight.iter().map(LinkPacket::to_json).collect::<Vec<_>>(),
            "delivered": self.delivered.iter().map(LinkPacket::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
            "dropped": self.dropped,
            "reordered": self.reordered,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = LinkSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("settings are required"))?,
        )?;
        let state = value.get("state").and_then(Value::as_u64).unwrap_or(settings.seed);
        let tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        let dropped = value.get("dropped").and_then(Value::as_u64).unwrap_or(0);
        let reordered = value.get("reordered").and_then(Value::as_u64).unwrap_or(0);
        // Be permissive: allow generous slack so partially-stepped snapshots
        // still restore verbatim, while rejecting corrupt oversized arrays.
        let cap = settings.max_in_flight.saturating_mul(64).saturating_add(256);
        let inflight = Self::packets(value.get("inflight"), "inflight", cap)?;
        let delivered = Self::packets(value.get("delivered"), "delivered", cap)?;
        Ok(Self { settings, state, inflight, delivered, tick, dropped, reordered })
    }

    fn packets(value: Option<&Value>, key: &str, cap: usize) -> Result<Vec<LinkPacket>> {
        let entries = match value {
            None | Some(Value::Null) => return Ok(Vec::new()),
            Some(entry) => entry.as_array()
                .ok_or_else(|| KeystoneError::invalid(format!("{key} must be an array")))?,
        };
        if entries.len() > cap {
            return Err(KeystoneError::invalid(format!("{key} exceeds the packet limit")));
        }
        entries.iter().map(LinkPacket::from_json).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_loss() {
        assert!(LinkSettings::new(1, 0, 1001, 0, 8, 1).is_err());
        assert!(LinkSettings::new(1, 0, 1000, 0, 8, 1).is_ok());
        assert!(LinkSettings::new(1, 0, 10, 0, 0, 1).is_err());
        assert!(LinkSettings::new(1, 0, 10, 9, 8, 1).is_err());
    }

    #[test]
    fn deterministic_lcg() {
        let first = LinkSettings::new(1, 1, 0, 1, 8, 42).unwrap();
        let mut left = LinkSimulator::new(first);
        let mut right = LinkSimulator::new(first);
        let mut other = LinkSimulator::new(LinkSettings::new(1, 1, 0, 1, 8, 43).unwrap());
        let sequence = (0..16).map(|_| left.next()).collect::<Vec<_>>();
        assert_eq!(sequence, (0..16).map(|_| right.next()).collect::<Vec<_>>());
        assert_ne!(sequence[0], other.next());
    }
}
