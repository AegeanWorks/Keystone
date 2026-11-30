//! Deterministic loadout presets that complement equipment and inventory.
//!
//! Settings, presets and runtime state are plain JSON values, so the same
//! event stream replays identically across runs. Every mutation validates
//! before it touches state: a rejected add or apply leaves the runtime byte
//! for byte unchanged. The module is pure in-memory state and has no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// One authored slot in a loadout preset.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadoutSlot {
    pub slot: String,
    pub item: String,
    pub count: u32,
}

impl LoadoutSlot {
    pub fn to_json(&self) -> Value {
        json!({
            "slot": self.slot, "item": self.item, "count": self.count,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let slot = value.get("slot").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("loadout slot needs a slot name"))?;
        let item = value.get("item").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("loadout slot needs an item"))?;
        let count = value.get("count").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("loadout slot needs a count"))?;
        if count == 0 || count > u32::MAX as u64 {
            return Err(KeystoneError::invalid("loadout count must fit a non-zero u32"));
        }
        if slot.trim().is_empty() || item.trim().is_empty() {
            return Err(KeystoneError::invalid("loadout slot and item must be non-blank"));
        }
        Ok(Self { slot: slot.to_string(), item: item.to_string(), count: count as u32 })
    }
}

/// A named, reusable set of item slots keyed by a stable numeric id.
#[derive(Debug, Clone, PartialEq)]
pub struct Loadout {
    pub id: u32,
    pub name: String,
    pub slots: Vec<LoadoutSlot>,
}

impl Loadout {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "name": self.name,
            "slots": self.slots.iter().map(LoadoutSlot::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("loadout needs an id"))?;
        if id > u32::MAX as u64 {
            return Err(KeystoneError::invalid("loadout id is out of range"));
        }
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("loadout needs a name"))?;
        let slots = value.get("slots").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("loadout slots must be an array"))?
            .iter().map(LoadoutSlot::from_json).collect::<Result<Vec<_>>>()?;
        if name.trim().is_empty() {
            return Err(KeystoneError::invalid("loadout name must be non-blank"));
        }
        Ok(Self { id: id as u32, name: name.to_string(), slots })
    }
}

/// Validated capacities used at construction time.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadoutSettings {
    pub max_loadouts: usize,
    pub max_slots: usize,
}

impl LoadoutSettings {
    pub fn new(max_loadouts: usize, max_slots: usize) -> Result<Self> {
        if max_loadouts == 0 || max_slots == 0 {
            return Err(KeystoneError::invalid(
                "loadout needs a positive max_loadouts and max_slots"));
        }
        Ok(Self { max_loadouts, max_slots })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_loadouts": self.max_loadouts, "max_slots": self.max_slots,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_loadouts = value.get("max_loadouts").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("loadout settings need max_loadouts"))?;
        let max_slots = value.get("max_slots").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("loadout settings need max_slots"))?;
        if max_loadouts > usize::MAX as u64 || max_slots > usize::MAX as u64 {
            return Err(KeystoneError::invalid("loadout capacity is too large"));
        }
        Self::new(max_loadouts as usize, max_slots as usize)
    }

    pub fn report(&self) -> Value {
        json!({
            "max_loadouts": self.max_loadouts, "max_slots": self.max_slots,
        })
    }
}

/// Fixed-capacity preset store with deterministic add, apply and clear.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadoutRuntime {
    settings: LoadoutSettings,
    loadouts: BTreeMap<u32, Loadout>,
    active: Option<u32>,
    tick: u64,
}

impl LoadoutRuntime {
    pub fn new(settings: LoadoutSettings) -> Self {
        Self { settings, loadouts: BTreeMap::new(), active: None, tick: 0 }
    }

    pub fn settings(&self) -> &LoadoutSettings { &self.settings }
    pub fn loadouts(&self) -> &BTreeMap<u32, Loadout> { &self.loadouts }
    pub fn active(&self) -> Option<u32> { self.active }

    fn slot_count(&self) -> usize {
        self.loadouts.values().map(|loadout| loadout.slots.len()).sum()
    }

    /// Store a preset. Validation completes before any state is touched, and
    /// slots are stored in ascending slot-name order for stable replay.
    pub fn add(&mut self, mut loadout: Loadout) -> Result<()> {
        if loadout.name.trim().is_empty() {
            return Err(KeystoneError::invalid("loadout name must be non-blank"));
        }
        if self.loadouts.contains_key(&loadout.id) {
            return Err(KeystoneError::invalid(format!("loadout {} already exists", loadout.id)));
        }
        if self.loadouts.len() >= self.settings.max_loadouts {
            return Err(KeystoneError::state("loadout capacity exceeded"));
        }
        if loadout.slots.len() > self.settings.max_slots {
            return Err(KeystoneError::invalid("loadout has too many slots"));
        }
        for (index, slot) in loadout.slots.iter().enumerate() {
            if slot.slot.trim().is_empty() || slot.item.trim().is_empty() {
                return Err(KeystoneError::invalid("loadout slot and item must be non-blank"));
            }
            if slot.count == 0 {
                return Err(KeystoneError::invalid("loadout slot count must be positive"));
            }
            if loadout.slots[..index].iter().any(|prior| prior.slot == slot.slot) {
                return Err(KeystoneError::invalid(format!("duplicate loadout slot: {}", slot.slot)));
            }
        }
        loadout.slots.sort_by(|a, b| a.slot.cmp(&b.slot));
        self.loadouts.insert(loadout.id, loadout);
        Ok(())
    }

    /// Activate a known preset and return a clone of it. A failed apply keeps
    /// the previously active preset.
    pub fn apply(&mut self, id: u32) -> Result<Loadout> {
        let loadout = self.loadouts.get(&id)
            .ok_or_else(|| KeystoneError::invalid(format!("unknown loadout: {id}")))?
            .clone();
        self.active = Some(id);
        Ok(loadout)
    }

    /// Deactivate the current preset.
    pub fn clear(&mut self) -> Result<()> {
        self.active = None;
        Ok(())
    }

    /// Advance one deterministic fixed step and return the current report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("loadout step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION, "tick": self.tick,
            "loadouts": self.loadouts.len(), "active": self.active,
            "slots": self.slot_count(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "loadouts": self.loadouts.values().map(Loadout::to_json).collect::<Vec<_>>(),
            "active": self.active,
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim (preset order, slot order, active id and
    /// tick intact) after validating its schema, settings and presets.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("loadout snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported loadout schema"));
        }
        let settings = LoadoutSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("loadout snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);

        let loadouts = value.get("loadouts").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("loadout presets must be an array"))?;
        for entry in loadouts {
            let loadout = Loadout::from_json(entry)?;
            runtime.add(loadout)?;
        }

        let active = value.get("active").cloned().unwrap_or(Value::Null);
        match &active {
            Value::Null => {}
            Value::Number(number) => {
                let id = number.as_u64()
                    .ok_or_else(|| KeystoneError::invalid("active loadout id must be an integer"))?;
                if id > u32::MAX as u64 {
                    return Err(KeystoneError::invalid("active loadout id is out of range"));
                }
                if !runtime.loadouts.contains_key(&(id as u32)) {
                    return Err(KeystoneError::invalid("active loadout does not exist"));
                }
                runtime.active = Some(id as u32);
            }
            _ => return Err(KeystoneError::invalid("active loadout must be an id or null")),
        }

        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("loadout snapshot needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(LoadoutSettings::new(0, 16).is_err());
        assert!(LoadoutSettings::new(32, 0).is_err());
        let settings = LoadoutSettings::new(32, 16).unwrap();
        assert_eq!(LoadoutSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_loadouts"], 32);
        assert_eq!(settings.report()["max_slots"], 16);
    }

    #[test]
    fn apply_requires_known_loadout() {
        let mut runtime = LoadoutRuntime::new(LoadoutSettings::new(8, 16).unwrap());
        assert!(runtime.apply(7).is_err());
        assert_eq!(runtime.active(), None);
        runtime.add(Loadout {
            id: 7,
            name: "soldier".to_string(),
            slots: vec![LoadoutSlot {
                slot: "main_hand".to_string(), item: "sword".to_string(), count: 1,
            }],
        }).unwrap();
        assert_eq!(runtime.apply(7).unwrap().id, 7);
        assert_eq!(runtime.active(), Some(7));
        assert!(runtime.apply(8).is_err());
        assert_eq!(runtime.active(), Some(7));
        runtime.clear().unwrap();
        assert_eq!(runtime.active(), None);
    }
}
