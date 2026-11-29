//! Deterministic inventory with transactional stack operations.
//!
//! Definitions, settings and runtime state are plain JSON values, so the same
//! event stream replays identically across runs. All operations validate
//! before mutating: a rejected add, remove or move leaves the inventory byte
//! for byte unchanged. The module is pure in-memory state and has no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// Authored item metadata. Effective stack capacity is the smaller of
/// max_stack and the runtime's stack_limit.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemDefinition {
    pub id: String,
    pub weight: f64,
    pub max_stack: u32,
    pub tags: Vec<String>,
}

impl ItemDefinition {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "weight": self.weight, "max_stack": self.max_stack,
            "tags": self.tags,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("item definition needs an id"))?;
        let weight = value.get("weight").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("item definition needs a weight"))?;
        let max_stack = value.get("max_stack").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("item definition needs a max_stack"))?;
        if max_stack == 0 || max_stack > u32::MAX as u64 {
            return Err(KeystoneError::invalid("item max_stack must fit a non-zero u32"));
        }
        let tags = value.get("tags").and_then(Value::as_array)
            .map(|entries| entries.iter()
                .map(|entry| entry.as_str().map(str::to_string)
                    .ok_or_else(|| KeystoneError::invalid("item tag must be a string")))
                .collect::<Result<Vec<_>>>())
            .transpose()?
            .unwrap_or_default();
        if id.trim().is_empty() || !weight.is_finite() || weight < 0.0 {
            return Err(KeystoneError::invalid(
                "item definition needs a non-blank id and finite non-negative weight"));
        }
        Ok(Self { id: id.to_string(), weight, max_stack: max_stack as u32, tags })
    }
}

/// Validated inventory limits used at construction time.
#[derive(Debug, Clone, PartialEq)]
pub struct InventorySettings {
    pub slots: usize,
    pub stack_limit: u32,
    pub weight_limit: f64,
}

impl InventorySettings {
    pub fn new(slots: usize, stack_limit: u32, weight_limit: f64) -> Result<Self> {
        if slots == 0 || stack_limit == 0 || !weight_limit.is_finite() || weight_limit < 0.0 {
            return Err(KeystoneError::invalid(
                "inventory needs slots, a stack limit and a finite non-negative weight limit"));
        }
        Ok(Self { slots, stack_limit, weight_limit })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "slots": self.slots, "stack_limit": self.stack_limit,
            "weight_limit": self.weight_limit,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let slots = value.get("slots").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("inventory settings need slots"))?;
        if slots > usize::MAX as u64 {
            return Err(KeystoneError::invalid("inventory slot count is too large"));
        }
        let stack_limit = value.get("stack_limit").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("inventory settings need a stack_limit"))?;
        if stack_limit == 0 || stack_limit > u32::MAX as u64 {
            return Err(KeystoneError::invalid("inventory stack_limit must fit a non-zero u32"));
        }
        let weight_limit = value.get("weight_limit").and_then(Value::as_f64).unwrap_or(f64::NAN);
        Self::new(slots as usize, stack_limit as u32, weight_limit)
    }

    pub fn report(&self) -> Value {
        json!({
            "slots": self.slots, "stack_limit": self.stack_limit,
            "weight_limit": self.weight_limit,
        })
    }
}

/// One occupied slot. Counts are always positive; empty slots are None.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemStack {
    pub id: String,
    pub count: u32,
}

impl ItemStack {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "count": self.count})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("item stack needs an id"))?;
        let count = value.get("count").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("item stack needs a count"))?;
        if id.trim().is_empty() || count == 0 || count > u32::MAX as u64 {
            return Err(KeystoneError::invalid("item stack needs an id and a non-zero u32 count"));
        }
        Ok(Self { id: id.to_string(), count: count as u32 })
    }
}

/// Fixed-capacity inventory with deterministic, all-or-nothing stacking.
#[derive(Debug, Clone, PartialEq)]
pub struct InventoryRuntime {
    settings: InventorySettings,
    definitions: BTreeMap<String, ItemDefinition>,
    stacks: Vec<Option<ItemStack>>,
    tick: u64,
}

impl InventoryRuntime {
    pub fn new(settings: InventorySettings) -> Self {
        let stacks = vec![None; settings.slots];
        Self { settings, definitions: BTreeMap::new(), stacks, tick: 0 }
    }

    pub fn settings(&self) -> &InventorySettings { &self.settings }
    pub fn stacks(&self) -> &[Option<ItemStack>] { &self.stacks }
    pub fn definitions(&self) -> &BTreeMap<String, ItemDefinition> { &self.definitions }

    pub fn used_slots(&self) -> usize {
        self.stacks.iter().filter(|stack| stack.is_some()).count()
    }

    /// Total carried weight, summed in slot-index order for stable floating point.
    pub fn weight(&self) -> f64 {
        self.stacks.iter().filter_map(Option::as_ref).fold(0.0, |total, stack| {
            total + self.definitions.get(&stack.id)
                .map_or(0.0, |definition| definition.weight * stack.count as f64)
        })
    }

    fn capacity(&self, definition: &ItemDefinition) -> u32 {
        definition.max_stack.min(self.settings.stack_limit)
    }

    /// Register an item definition; duplicate or malformed ids are rejected.
    pub fn define(&mut self, definition: ItemDefinition) -> Result<()> {
        if definition.id.trim().is_empty() {
            return Err(KeystoneError::invalid("item id must be non-blank"));
        }
        if self.definitions.contains_key(&definition.id) {
            return Err(KeystoneError::invalid(format!("item {} is already defined", definition.id)));
        }
        if !definition.weight.is_finite() || definition.weight < 0.0 || definition.max_stack == 0 {
            return Err(KeystoneError::invalid(
                "item weight must be finite and non-negative with a non-zero max_stack"));
        }
        self.definitions.insert(definition.id.clone(), definition);
        Ok(())
    }

    /// Add count items, filling matching stacks by ascending index then empty
    /// slots. Capacity and weight are checked before any slot is touched.
    pub fn add(&mut self, id: &str, count: u32) -> Result<()> {
        let definition = self.definitions.get(id)
            .ok_or_else(|| KeystoneError::invalid(format!("item {id} is not defined")))?
            .clone();
        if count == 0 {
            return Err(KeystoneError::invalid("add count must be positive"));
        }
        let capacity = self.capacity(&definition) as u64;
        let free = self.stacks.iter().fold(0u64, |total, stack| match stack {
            Some(existing) if existing.id == id => {
                total + capacity.saturating_sub(existing.count as u64)
            }
            None => total + capacity,
            _ => total,
        });
        if free < count as u64 {
            return Err(KeystoneError::state(format!("not enough inventory capacity for {id}")));
        }
        if self.settings.weight_limit > 0.0
            && self.weight() + count as f64 * definition.weight > self.settings.weight_limit
        {
            return Err(KeystoneError::state("inventory weight limit exceeded"));
        }

        let mut remaining = count;
        for stack in &mut self.stacks {
            if remaining == 0 {
                break;
            }
            match stack {
                Some(existing) if existing.id == id => {
                    let taken = remaining.min(capacity as u32 - existing.count);
                    existing.count += taken;
                    remaining -= taken;
                }
                None => {
                    let taken = remaining.min(capacity as u32);
                    *stack = Some(ItemStack { id: id.to_string(), count: taken });
                    remaining -= taken;
                }
                _ => {}
            }
        }
        debug_assert_eq!(remaining, 0, "capacity check must precede mutation");
        Ok(())
    }

    /// Remove count items from the lowest-index matching stacks. Availability
    /// is checked before any slot is touched.
    pub fn remove(&mut self, id: &str, count: u32) -> Result<()> {
        if !self.definitions.contains_key(id) {
            return Err(KeystoneError::invalid(format!("item {id} is not defined")));
        }
        if count == 0 {
            return Err(KeystoneError::invalid("remove count must be positive"));
        }
        let available = self.stacks.iter().filter_map(Option::as_ref)
            .filter(|stack| stack.id == id)
            .fold(0u64, |total, stack| total + stack.count as u64);
        if available < count as u64 {
            return Err(KeystoneError::state(format!("not enough {id} in inventory")));
        }

        let mut remaining = count;
        for stack in &mut self.stacks {
            if remaining == 0 {
                break;
            }
            let mut emptied = false;
            if let Some(existing) = stack.as_mut() {
                if existing.id == id {
                    let taken = remaining.min(existing.count);
                    existing.count -= taken;
                    remaining -= taken;
                    emptied = existing.count == 0;
                }
            }
            if emptied {
                *stack = None;
            }
        }
        debug_assert_eq!(remaining, 0, "availability check must precede mutation");
        Ok(())
    }

    /// Move one slot onto another: into an empty slot, merge same-id stacks up
    /// to capacity (remainder stays at from), or swap different ids. A full
    /// same-id target is rejected without mutation.
    pub fn move_slot(&mut self, from: usize, to: usize) -> Result<()> {
        if from >= self.stacks.len() || to >= self.stacks.len() {
            return Err(KeystoneError::invalid("inventory slot index is out of range"));
        }
        if from == to || self.stacks[from].is_none() {
            return Ok(());
        }
        if self.stacks[to].is_none() {
            self.stacks[to] = self.stacks[from].take();
            return Ok(());
        }
        let same_id = self.stacks[from].as_ref().unwrap().id == self.stacks[to].as_ref().unwrap().id;
        if !same_id {
            self.stacks.swap(from, to);
            return Ok(());
        }

        let id = self.stacks[to].as_ref().unwrap().id.clone();
        let capacity = self.definitions.get(&id)
            .ok_or_else(|| KeystoneError::state("inventory stack refers to an unknown item"))?
            .max_stack.min(self.settings.stack_limit);
        let space = capacity.saturating_sub(self.stacks[to].as_ref().unwrap().count);
        if space == 0 {
            return Err(KeystoneError::state("target inventory stack is at capacity"));
        }
        let moved = space.min(self.stacks[from].as_ref().unwrap().count);
        self.stacks[from].as_mut().unwrap().count -= moved;
        self.stacks[to].as_mut().unwrap().count += moved;
        if self.stacks[from].as_ref().unwrap().count == 0 {
            self.stacks[from] = None;
        }
        Ok(())
    }

    /// Advance one deterministic fixed step and return the current report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("inventory step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION, "tick": self.tick, "slots": self.settings.slots,
            "used": self.used_slots(), "weight": self.weight(),
            "definitions": self.definitions.len(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "definitions": self.definitions.values().map(ItemDefinition::to_json)
                .collect::<Vec<_>>(),
            "stacks": self.stacks.iter()
                .map(|stack| stack.as_ref().map(ItemStack::to_json)).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim (slot order, counts and tick intact) after
    /// validating its schema, settings, definitions and stacks.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("inventory snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported inventory schema"));
        }
        let settings = InventorySettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("inventory snapshot needs settings"))?)?;
        let definitions = value.get("definitions").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("inventory definitions must be an array"))?
            .iter().map(ItemDefinition::from_json).collect::<Result<Vec<_>>>()?;
        let mut runtime = Self::new(settings);
        for definition in definitions {
            runtime.define(definition)?;
        }

        let stacks = value.get("stacks").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("inventory stacks must be an array"))?;
        if stacks.len() > runtime.settings.slots {
            return Err(KeystoneError::invalid("inventory snapshot has too many slots"));
        }
        runtime.stacks.clear();
        for entry in stacks {
            if entry.is_null() {
                runtime.stacks.push(None);
                continue;
            }
            let stack = ItemStack::from_json(entry)?;
            let capacity = runtime.definitions.get(&stack.id)
                .ok_or_else(|| KeystoneError::invalid("inventory stack uses an unknown item"))?
                .max_stack.min(runtime.settings.stack_limit);
            if stack.count > capacity {
                return Err(KeystoneError::invalid("inventory stack exceeds capacity"));
            }
            runtime.stacks.push(Some(stack));
        }
        while runtime.stacks.len() < runtime.settings.slots {
            runtime.stacks.push(None);
        }

        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("inventory snapshot needs a tick"))?;
        if runtime.settings.weight_limit > 0.0 && runtime.weight() > runtime.settings.weight_limit {
            return Err(KeystoneError::invalid("inventory snapshot exceeds the weight limit"));
        }
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_slots() {
        assert!(InventorySettings::new(0, 4, 1.0).is_err());
        assert!(InventorySettings::new(2, 0, 1.0).is_err());
        assert!(InventorySettings::new(2, 4, f64::NAN).is_err());
        assert_eq!(InventorySettings::new(2, 4, 0.0).unwrap().report()["slots"], 2);
    }

    #[test]
    fn add_all_or_nothing() {
        let mut runtime = InventoryRuntime::new(InventorySettings::new(1, 2, 10.0).unwrap());
        runtime.define(ItemDefinition {
            id: "potion".to_string(), weight: 1.0, max_stack: 5, tags: Vec::new(),
        }).unwrap();
        runtime.add("potion", 2).unwrap();
        let before = runtime.to_json();
        assert!(runtime.add("potion", 1).is_err());
        assert!(runtime.add("unknown", 1).is_err());
        assert!(runtime.remove("potion", 3).is_err());
        assert_eq!(runtime.to_json(), before);
    }
}
