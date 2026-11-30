//! Deterministic inventory weight and capacity accounting (CPU-only).
//!
//! Complements `inventory.rs`: while that module owns slots and stacks, this
//! module owns per-item weights, counts and a total weight budget. Settings,
//! items and runtime state are plain JSON values, so the same event stream
//! replays identically across runs. Every mutation validates before it touches
//! state: a rejected add or remove leaves the runtime byte for byte unchanged.
//! The module is pure in-memory state and has no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// One weighed item entry, keyed by a stable numeric id in the runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct WeightedItem {
    pub id: u32,
    pub name: String,
    pub weight: f64,
    pub count: u32,
}

impl WeightedItem {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "name": self.name,
            "weight": self.weight, "count": self.count,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("weighted item needs an id"))?;
        if id > u32::MAX as u64 {
            return Err(KeystoneError::invalid("weighted item id is out of range"));
        }
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("weighted item needs a name"))?;
        let weight = value.get("weight").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("weighted item needs a weight"))?;
        let count = value.get("count").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("weighted item needs a count"))?;
        if count == 0 || count > u32::MAX as u64 {
            return Err(KeystoneError::invalid("weighted item count must fit a non-zero u32"));
        }
        if name.trim().is_empty() || !weight.is_finite() || weight < 0.0 {
            return Err(KeystoneError::invalid(
                "weighted item needs a non-blank name and finite non-negative weight"));
        }
        Ok(Self { id: id as u32, name: name.to_string(), weight, count: count as u32 })
    }
}

/// Validated item limit and total weight budget used at construction time.
#[derive(Debug, Clone, PartialEq)]
pub struct WeightSettings {
    pub max_items: usize,
    pub capacity: f64,
}

impl WeightSettings {
    pub fn new(max_items: usize, capacity: f64) -> Result<Self> {
        if max_items == 0 || !capacity.is_finite() || capacity <= 0.0 {
            return Err(KeystoneError::invalid(
                "weight accounting needs a positive max_items and finite positive capacity"));
        }
        Ok(Self { max_items, capacity })
    }

    pub fn to_json(&self) -> Value {
        json!({ "max_items": self.max_items, "capacity": self.capacity })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_items = value.get("max_items").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("weight settings need max_items"))?;
        if max_items > usize::MAX as u64 {
            return Err(KeystoneError::invalid("weight max_items is too large"));
        }
        let capacity = value.get("capacity").and_then(Value::as_f64).unwrap_or(f64::NAN);
        Self::new(max_items as usize, capacity)
    }

    pub fn report(&self) -> Value {
        json!({ "max_items": self.max_items, "capacity": self.capacity })
    }
}

/// Fixed-capacity, deterministic weight ledger with validated mutations.
#[derive(Debug, Clone, PartialEq)]
pub struct WeightRuntime {
    settings: WeightSettings,
    items: BTreeMap<u32, WeightedItem>,
    tick: u64,
}

impl WeightRuntime {
    pub fn new(settings: WeightSettings) -> Self {
        Self { settings, items: BTreeMap::new(), tick: 0 }
    }

    pub fn settings(&self) -> &WeightSettings { &self.settings }
    pub fn items(&self) -> &BTreeMap<u32, WeightedItem> { &self.items }

    /// Total carried weight, summed in ascending id order for stable floating point.
    pub fn total_weight(&self) -> f64 {
        self.items.values().fold(0.0, |total, item| total + item.weight * item.count as f64)
    }

    /// weight * count with an explicit non-finite guard against f64 overflow.
    fn item_weight(weight: f64, count: u32) -> Result<f64> {
        let product = weight * count as f64;
        if !product.is_finite() {
            return Err(KeystoneError::invalid("weighted item weight overflowed"));
        }
        Ok(product)
    }

    /// Add a new, uniquely identified item. All validation, including the
    /// total weight budget, completes before the map is touched.
    pub fn add(&mut self, id: u32, name: String, weight: f64, count: u32) -> Result<()> {
        if self.items.contains_key(&id) {
            return Err(KeystoneError::invalid(format!("weighted item {id} already exists")));
        }
        if name.trim().is_empty() {
            return Err(KeystoneError::invalid("weighted item name must be non-blank"));
        }
        if !weight.is_finite() || weight < 0.0 {
            return Err(KeystoneError::invalid(
                "weighted item weight must be finite and non-negative"));
        }
        if count == 0 {
            return Err(KeystoneError::invalid("weighted item count must be positive"));
        }
        if self.items.len() >= self.settings.max_items {
            return Err(KeystoneError::state("weight item capacity exceeded"));
        }
        let current = self.total_weight();
        if !current.is_finite() {
            return Err(KeystoneError::state("current inventory weight is not finite"));
        }
        let added = Self::item_weight(weight, count)?;
        let total = current + added;
        if !total.is_finite() {
            return Err(KeystoneError::invalid("inventory weight overflowed"));
        }
        if total > self.settings.capacity {
            return Err(KeystoneError::state("inventory weight capacity exceeded"));
        }
        self.items.insert(id, WeightedItem { id, name, weight, count });
        Ok(())
    }

    /// Remove units of a known item, deleting the entry when it empties.
    /// Removing can only lower the total, so capacity stays satisfied.
    pub fn remove(&mut self, id: u32, count: u32) -> Result<()> {
        let item = self.items.get_mut(&id)
            .ok_or_else(|| KeystoneError::invalid(format!("unknown weighted item: {id}")))?;
        if count == 0 {
            return Err(KeystoneError::invalid("remove count must be positive"));
        }
        if count > item.count {
            return Err(KeystoneError::state(format!("not enough weighted item {id} to remove")));
        }
        let remaining = item.count - count;
        if remaining == 0 {
            self.items.remove(&id);
        } else {
            item.count = remaining;
        }
        Ok(())
    }

    /// Advance one deterministic fixed step and return the current report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("weight step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION, "tick": self.tick, "items": self.items.len(),
            "weight": self.total_weight(), "capacity": self.settings.capacity,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "items": self.items.values().map(WeightedItem::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim (id order, counts and tick intact) after
    /// validating its schema, settings and every item. Replay uses the same
    /// validated add path, so duplicate ids and capacity violations are rejected.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("weight snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported weight schema"));
        }
        let settings = WeightSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("weight snapshot needs settings"))?)?;
        let entries = value.get("items").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("weight snapshot items must be an array"))?;
        let mut runtime = Self::new(settings);
        for entry in entries {
            let item = WeightedItem::from_json(entry)?;
            runtime.add(item.id, item.name, item.weight, item.count)?;
        }

        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("weight snapshot needs a tick"))?;
        if runtime.total_weight() > runtime.settings.capacity {
            return Err(KeystoneError::invalid("weight snapshot exceeds the capacity"));
        }
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_capacity() {
        assert!(WeightSettings::new(0, 100.0).is_err());
        assert!(WeightSettings::new(16, 0.0).is_err());
        assert!(WeightSettings::new(16, -1.0).is_err());
        assert!(WeightSettings::new(16, f64::NAN).is_err());
        assert!(WeightSettings::new(16, f64::INFINITY).is_err());
        let settings = WeightSettings::new(16, 100.0).unwrap();
        assert_eq!(settings.report()["max_items"], 16);
        assert_eq!(settings.report()["capacity"].as_f64(), Some(100.0));
        assert_eq!(WeightSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn weight_capacity_enforced() {
        let mut runtime = WeightRuntime::new(WeightSettings::new(2, 10.0).unwrap());
        runtime.add(1, "anvil".to_string(), 6.0, 1).unwrap();
        let before = runtime.to_json();
        assert!(runtime.add(1, "duplicate".to_string(), 1.0, 1).is_err());
        assert!(runtime.add(2, "  ".to_string(), 1.0, 1).is_err());
        assert!(runtime.add(2, "bad".to_string(), f64::NAN, 1).is_err());
        assert!(runtime.add(2, "bad".to_string(), -1.0, 1).is_err());
        assert!(runtime.add(2, "bad".to_string(), 1.0, 0).is_err());
        assert!(runtime.add(2, "huge".to_string(), f64::MAX, 2).is_err());
        assert!(runtime.add(2, "too_heavy".to_string(), 5.0, 1).is_err());
        assert_eq!(runtime.to_json(), before);
        assert_eq!(runtime.total_weight(), 6.0);

        runtime.add(2, "small".to_string(), 2.0, 1).unwrap();
        assert_eq!(runtime.total_weight(), 8.0);
        assert!(runtime.add(3, "third".to_string(), 0.5, 1).is_err());
        assert!(runtime.remove(2, 2).is_err());
        assert!(runtime.remove(9, 1).is_err());
        assert!(runtime.remove(2, 0).is_err());
        runtime.remove(2, 1).unwrap();
        assert_eq!(runtime.items().len(), 1);
        assert_eq!(runtime.total_weight(), 6.0);

        let replay = WeightRuntime::from_json(&runtime.to_json()).unwrap();
        assert_eq!(replay.to_json(), runtime.to_json());
        assert_eq!(replay.report(), runtime.report());
        assert_eq!(replay.total_weight(), runtime.total_weight());
    }
}
