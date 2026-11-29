//! Deterministic equipment slots that complement the item inventory.
//!
//! Settings, items and runtime state are plain JSON values, so the same event
//! stream replays identically across runs. Every mutation validates before it
//! touches state: a rejected equip leaves the equipment byte for byte unchanged.
//! The module is pure in-memory state and has no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// Configurable equipment slots, in stable code order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquipSlot {
    Head,
    Chest,
    Hands,
    Feet,
    MainHand,
    OffHand,
}

impl EquipSlot {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Chest => "chest",
            Self::Hands => "hands",
            Self::Feet => "feet",
            Self::MainHand => "main_hand",
            Self::OffHand => "off_hand",
        }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "head" => Ok(Self::Head),
            "chest" => Ok(Self::Chest),
            "hands" => Ok(Self::Hands),
            "feet" => Ok(Self::Feet),
            "main_hand" => Ok(Self::MainHand),
            "off_hand" => Ok(Self::OffHand),
            other => Err(KeystoneError::invalid(format!("unknown equipment slot: {other}"))),
        }
    }

    pub fn code(&self) -> u32 {
        match self {
            Self::Head => 0,
            Self::Chest => 1,
            Self::Hands => 2,
            Self::Feet => 3,
            Self::MainHand => 4,
            Self::OffHand => 5,
        }
    }

    fn from_code(code: u32) -> Result<Self> {
        match code {
            0 => Ok(Self::Head),
            1 => Ok(Self::Chest),
            2 => Ok(Self::Hands),
            3 => Ok(Self::Feet),
            4 => Ok(Self::MainHand),
            5 => Ok(Self::OffHand),
            other => Err(KeystoneError::invalid(format!("unknown equipment slot code: {other}"))),
        }
    }
}

/// One equipped item. Power is bounded by the runtime's configured maximum.
#[derive(Debug, Clone, PartialEq)]
pub struct EquipItem {
    pub id: String,
    pub slot: EquipSlot,
    pub power: f64,
}

impl EquipItem {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "slot": self.slot.as_str(), "power": self.power,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("equipment item needs an id"))?;
        let slot_text = value.get("slot").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("equipment item needs a slot"))?;
        let slot = EquipSlot::from_str(slot_text)?;
        let power = value.get("power").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("equipment item needs a power"))?;
        if id.trim().is_empty() || !power.is_finite() || power < 0.0 {
            return Err(KeystoneError::invalid(
                "equipment item needs a non-blank id and finite non-negative power"));
        }
        Ok(Self { id: id.to_string(), slot, power })
    }
}

/// Validated slot layout used at construction time.
#[derive(Debug, Clone, PartialEq)]
pub struct EquipmentSettings {
    pub slots: Vec<EquipSlot>,
    pub max_power: f64,
}

impl EquipmentSettings {
    pub fn new(slots: Vec<EquipSlot>, max_power: f64) -> Result<Self> {
        if slots.is_empty() || !max_power.is_finite() || max_power <= 0.0 {
            return Err(KeystoneError::invalid(
                "equipment needs slots and a finite positive max_power"));
        }
        for (index, slot) in slots.iter().enumerate() {
            if slots[..index].contains(slot) {
                return Err(KeystoneError::invalid("equipment slots must be unique"));
            }
        }
        Ok(Self { slots, max_power })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "slots": self.slots.iter().map(EquipSlot::as_str).collect::<Vec<_>>(),
            "max_power": self.max_power,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let slots = value.get("slots").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("equipment settings need slots"))?
            .iter().map(|entry| {
                let text = entry.as_str()
                    .ok_or_else(|| KeystoneError::invalid("equipment slot must be a string"))?;
                EquipSlot::from_str(text)
            })
            .collect::<Result<Vec<_>>>()?;
        let max_power = value.get("max_power").and_then(Value::as_f64).unwrap_or(f64::NAN);
        Self::new(slots, max_power)
    }

    pub fn report(&self) -> Value {
        json!({
            "slots": self.slots.len(), "max_power": self.max_power,
        })
    }
}

/// Fixed set of equipment slots with deterministic, validated replacements.
#[derive(Debug, Clone, PartialEq)]
pub struct EquipmentRuntime {
    settings: EquipmentSettings,
    equipped: BTreeMap<u32, EquipItem>,
    tick: u64,
}

impl EquipmentRuntime {
    pub fn new(settings: EquipmentSettings) -> Self {
        Self { settings, equipped: BTreeMap::new(), tick: 0 }
    }

    pub fn settings(&self) -> &EquipmentSettings { &self.settings }
    pub fn equipped(&self) -> &BTreeMap<u32, EquipItem> { &self.equipped }

    /// Total equipped power, summed in ascending slot-code order for stable floating point.
    pub fn total_power(&self) -> f64 {
        self.equipped.values().fold(0.0, |total, item| total + item.power)
    }

    fn configured(&self, slot: EquipSlot) -> bool {
        self.settings.slots.contains(&slot)
    }

    /// Equip an item, replacing any item already in its slot. Validation
    /// happens before the map is touched; the displaced item is returned.
    pub fn equip(&mut self, item: EquipItem) -> Result<Option<EquipItem>> {
        if !self.configured(item.slot) {
            return Err(KeystoneError::invalid(
                format!("equipment slot {} is not configured", item.slot.as_str())));
        }
        if item.id.trim().is_empty() {
            return Err(KeystoneError::invalid("equipment id must be non-blank"));
        }
        if !item.power.is_finite() || item.power < 0.0 || item.power > self.settings.max_power {
            return Err(KeystoneError::invalid(
                "equipment power must be finite, non-negative and within max_power"));
        }
        Ok(self.equipped.insert(item.slot.code(), item))
    }

    /// Remove the item in a configured slot and return it, if any.
    pub fn unequip(&mut self, slot: EquipSlot) -> Result<Option<EquipItem>> {
        if !self.configured(slot) {
            return Err(KeystoneError::invalid(
                format!("equipment slot {} is not configured", slot.as_str())));
        }
        Ok(self.equipped.remove(&slot.code()))
    }

    /// Advance one deterministic fixed step and return the current report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("equipment step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION, "tick": self.tick,
            "slots": self.settings.slots.len(),
            "equipped": self.equipped.len(),
            "power": self.total_power(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "equipped": self.equipped.iter()
                .map(|(code, item)| json!([code, item.to_json()])).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim (slot order, items and tick intact) after
    /// validating its schema, settings and equipped entries.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("equipment snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported equipment schema"));
        }
        let settings = EquipmentSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("equipment snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);

        let equipped = value.get("equipped").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("equipped items must be an array"))?;
        for entry in equipped {
            let pair = entry.as_array()
                .ok_or_else(|| KeystoneError::invalid("equipped entry must be a pair"))?;
            if pair.len() != 2 {
                return Err(KeystoneError::invalid("equipped entry must be [slot_code, item]"));
            }
            let code = pair[0].as_u64()
                .ok_or_else(|| KeystoneError::invalid("equipped slot code must be an integer"))?;
            if code > u32::MAX as u64 {
                return Err(KeystoneError::invalid("equipped slot code is out of range"));
            }
            let slot = EquipSlot::from_code(code as u32)?;
            let item = EquipItem::from_json(&pair[1])?;
            if item.slot != slot {
                return Err(KeystoneError::invalid("equipped slot code disagrees with the item"));
            }
            if !runtime.configured(slot) {
                return Err(KeystoneError::invalid("equipped item uses an unconfigured slot"));
            }
            if item.power > runtime.settings.max_power {
                return Err(KeystoneError::invalid("equipped item exceeds max_power"));
            }
            if runtime.equipped.insert(code as u32, item).is_some() {
                return Err(KeystoneError::invalid("equipped slot appears more than once"));
            }
        }

        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("equipment snapshot needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_empty_slots() {
        assert!(EquipmentSettings::new(Vec::new(), 10.0).is_err());
        assert!(EquipmentSettings::new(vec![EquipSlot::Head, EquipSlot::Head], 10.0).is_err());
        assert!(EquipmentSettings::new(vec![EquipSlot::Head], 0.0).is_err());
        assert!(EquipmentSettings::new(vec![EquipSlot::Head], f64::NAN).is_err());
        let settings = EquipmentSettings::new(vec![EquipSlot::Head], 10.0).unwrap();
        assert_eq!(settings.report()["slots"], 1);
        assert_eq!(EquipmentSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn equip_rejects_unknown_slot() {
        let mut runtime = EquipmentRuntime::new(
            EquipmentSettings::new(vec![EquipSlot::Head], 10.0).unwrap());
        let unknown = EquipItem { id: "armor".into(), slot: EquipSlot::Chest, power: 1.0 };
        assert!(runtime.equip(unknown).is_err());
        let blank = EquipItem { id: "  ".into(), slot: EquipSlot::Head, power: 1.0 };
        assert!(runtime.equip(blank).is_err());
        let too_strong = EquipItem { id: "helm".into(), slot: EquipSlot::Head, power: 11.0 };
        assert!(runtime.equip(too_strong).is_err());
        assert!(runtime.equipped().is_empty());
    }
}
