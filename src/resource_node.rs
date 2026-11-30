//! Deterministic, CPU-only harvestable resource nodes with capped replayable events.
//!
//! Nodes are stored in a BTreeMap keyed by id, so both regeneration and JSON
//! snapshots follow ascending id order. Every harvest records one bounded
//! event, making a sequence of ticks replayable byte for byte.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// One harvestable node. amount is the currently available units.
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceNode {
    pub id: u32,
    pub kind: String,
    pub amount: u32,
    pub capacity: u32,
    pub regen: f64,
}

impl ResourceNode {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "kind": self.kind,
            "amount": self.amount,
            "capacity": self.capacity,
            "regen": self.regen,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let kind = value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("resource node needs a kind"))?;
        let node = Self {
            id: read_u32(value, "id")?,
            kind: kind.to_string(),
            amount: read_u32(value, "amount")?,
            capacity: read_u32(value, "capacity")?,
            regen: value.get("regen").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("resource node needs a regen rate"))?,
        };
        if node.kind.trim().is_empty() || node.capacity == 0 || node.amount > node.capacity
            || !node.regen.is_finite() || node.regen < 0.0
        {
            return Err(KeystoneError::invalid("invalid resource node"));
        }
        Ok(node)
    }
}

/// Validated capacities for a node runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeSettings {
    pub max_nodes: usize,
    pub max_events: usize,
}

impl NodeSettings {
    pub fn new(max_nodes: usize, max_events: usize) -> Result<Self> {
        if max_nodes == 0 || max_events == 0 {
            return Err(KeystoneError::invalid(
                "resource node capacities must be positive"));
        }
        Ok(Self { max_nodes, max_events })
    }

    pub fn to_json(&self) -> Value {
        json!({"max_nodes": self.max_nodes, "max_events": self.max_events})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(read_usize(value, "max_nodes")?, read_usize(value, "max_events")?)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// One immutable record in the retained harvest event stream.
#[derive(Debug, Clone, PartialEq)]
pub struct HarvestEvent {
    pub tick: u64,
    pub id: u32,
    pub amount: u32,
}

impl HarvestEvent {
    fn to_json(&self) -> Value {
        json!({"tick": self.tick, "id": self.id, "amount": self.amount})
    }

    fn from_json(value: &Value) -> Result<Self> {
        Ok(Self {
            tick: read_u64(value, "tick")?,
            id: read_u32(value, "id")?,
            amount: read_u32(value, "amount")?,
        })
    }
}

/// Fixed-capacity node store with a FIFO harvest event history.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeRuntime {
    settings: NodeSettings,
    nodes: BTreeMap<u32, ResourceNode>,
    events: Vec<HarvestEvent>,
    tick: u64,
}

impl NodeRuntime {
    pub fn new(settings: NodeSettings) -> Self {
        Self { settings, nodes: BTreeMap::new(), events: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &NodeSettings { &self.settings }
    pub fn nodes(&self) -> &BTreeMap<u32, ResourceNode> { &self.nodes }
    pub fn events(&self) -> &[HarvestEvent] { &self.events }

    /// Register a node. Validation happens before insertion.
    pub fn add(&mut self, node: ResourceNode) -> Result<()> {
        if node.kind.trim().is_empty() {
            return Err(KeystoneError::invalid("resource node kind must be non-blank"));
        }
        if node.capacity == 0 {
            return Err(KeystoneError::invalid("resource node capacity must be positive"));
        }
        if node.amount > node.capacity {
            return Err(KeystoneError::invalid("resource node amount exceeds capacity"));
        }
        if !node.regen.is_finite() || node.regen < 0.0 {
            return Err(KeystoneError::invalid("resource node regen must be finite and non-negative"));
        }
        if self.nodes.contains_key(&node.id) {
            return Err(KeystoneError::invalid(format!("resource node already exists: {}", node.id)));
        }
        if self.nodes.len() >= self.settings.max_nodes {
            return Err(KeystoneError::state("resource node capacity reached"));
        }
        self.nodes.insert(node.id, node);
        Ok(())
    }

    fn push_event(&mut self, id: u32, amount: u32) {
        if self.events.len() >= self.settings.max_events {
            self.events.remove(0);
        }
        self.events.push(HarvestEvent { tick: self.tick, id, amount });
    }

    /// Take up to amount units from a node. The actual amount taken is
    /// bounded by what the node holds and is recorded as one event.
    pub fn harvest(&mut self, id: u32, amount: u32) -> Result<u32> {
        if amount == 0 {
            return Err(KeystoneError::invalid("harvest amount must be positive"));
        }
        let taken = {
            let node = self.nodes.get_mut(&id)
                .ok_or_else(|| KeystoneError::invalid(format!("unknown resource node: {id}")))?;
            let taken = amount.min(node.amount);
            node.amount -= taken;
            taken
        };
        self.push_event(id, taken);
        Ok(taken)
    }

    /// Regenerate every node by regen * dt (floored to whole units), capped
    /// at capacity, then advance one deterministic tick.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("resource node step must be positive and finite"));
        }
        for node in self.nodes.values_mut() {
            let gain = (node.regen * dt).floor() as u32;
            node.amount = node.amount.saturating_add(gain).min(node.capacity);
        }
        self.tick = self.tick.checked_add(1)
            .ok_or_else(|| KeystoneError::state("resource node tick overflowed"))?;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        let total_available: u64 = self.nodes.values().map(|node| node.amount as u64).sum();
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "nodes": self.nodes.len(),
            "events": self.events.len(),
            "total_available": total_available,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "nodes": self.nodes.values().map(ResourceNode::to_json).collect::<Vec<_>>(),
            "events": self.events.iter().map(HarvestEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim after validating its schema and contents.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = read_u64(value, "schema")?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported resource node schema"));
        }
        let settings = NodeSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("resource node state needs settings"))?)?;
        let mut runtime = Self::new(settings);

        let nodes = value.get("nodes").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("resource nodes must be an array"))?;
        if nodes.len() > runtime.settings.max_nodes {
            return Err(KeystoneError::invalid("resource node snapshot has too many nodes"));
        }
        for entry in nodes {
            runtime.add(ResourceNode::from_json(entry)?)?;
        }

        let events = value.get("events").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("resource node events must be an array"))?;
        if events.len() > runtime.settings.max_events {
            return Err(KeystoneError::invalid("resource node snapshot has too many events"));
        }
        runtime.events = events.iter().map(HarvestEvent::from_json)
            .collect::<Result<Vec<_>>>()?;
        runtime.tick = read_u64(value, "tick")?;
        Ok(runtime)
    }
}

fn read_u64(value: &Value, key: &str) -> Result<u64> {
    value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("resource node {key} must be an unsigned integer")))
}

fn read_u32(value: &Value, key: &str) -> Result<u32> {
    let number = read_u64(value, key)?;
    if number > u32::MAX as u64 {
        Err(KeystoneError::invalid(format!("resource node {key} must fit a u32")))
    } else {
        Ok(number as u32)
    }
}

fn read_usize(value: &Value, key: &str) -> Result<usize> {
    let number = read_u64(value, key)?;
    if number > usize::MAX as u64 {
        Err(KeystoneError::invalid(format!("resource node {key} exceeds usize range")))
    } else {
        Ok(number as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(NodeSettings::new(0, 4).is_err());
        assert!(NodeSettings::new(4, 0).is_err());
        let settings = NodeSettings::new(4, 8).unwrap();
        assert_eq!(settings.report()["max_nodes"], 4);
        assert_eq!(settings.report()["max_events"], 8);
    }

    #[test]
    fn harvest_is_bounded() {
        let mut runtime = NodeRuntime::new(NodeSettings::new(4, 8).unwrap());
        runtime.add(ResourceNode {
            id: 1, kind: "ore".to_string(), amount: 3, capacity: 10, regen: 1.0,
        }).unwrap();
        assert_eq!(runtime.harvest(1, 100).unwrap(), 3);
        assert_eq!(runtime.harvest(1, 5).unwrap(), 0);
        assert_eq!(runtime.nodes()[&1].amount, 0);
        assert!(runtime.harvest(2, 1).is_err());
        assert!(runtime.harvest(1, 0).is_err());
        assert_eq!(runtime.events().len(), 2);
    }
}
