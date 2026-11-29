//! Versioned save-game slots with checksum verification and migration.

use crate::error::{KeystoneError, Result};
use crate::hash::blake2b_128_hex;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const SAVE_SCHEMA_VERSION: u32 = 2;

/// One checksummed save slot with a versioned payload.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveSlot {
    pub index: u32,
    pub label: String,
    pub schema: u32,
    pub payload: Value,
    pub checksum: String,
}

impl SaveSlot {
    pub fn new(index: u32, label: &str, schema: u32, payload: Value) -> Result<Self> {
        if label.trim().is_empty() || schema == 0 {
            return Err(KeystoneError::invalid("save slot needs a label and schema"));
        }
        let checksum = Self::digest(index, label, schema, &payload);
        Ok(Self { index, label: label.to_string(), schema, payload, checksum })
    }

    fn digest(index: u32, label: &str, schema: u32, payload: &Value) -> String {
        let canonical = json!({"index": index, "label": label, "schema": schema, "payload": payload});
        blake2b_128_hex(&serde_json::to_vec(&canonical).unwrap_or_default())
    }

    pub fn verify(&self) -> Result<()> {
        let expected = Self::digest(self.index, &self.label, self.schema, &self.payload);
        if expected != self.checksum {
            return Err(KeystoneError::invalid("save slot checksum mismatch"));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({"index": self.index, "label": self.label, "schema": self.schema,
            "payload": self.payload, "checksum": self.checksum})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Ok(Self {
            index: value.get("index").and_then(Value::as_u64).unwrap_or(0) as u32,
            label: value.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
            schema: value.get("schema").and_then(Value::as_u64).unwrap_or(0) as u32,
            payload: value.get("payload").cloned()
                .ok_or_else(|| KeystoneError::invalid("save slot needs a payload"))?,
            checksum: value.get("checksum").and_then(Value::as_str).unwrap_or("").to_string(),
        })
    }
}

/// Deterministic, in-memory save slot store; export via atomic JSON IO.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveStore {
    slots: BTreeMap<u32, SaveSlot>,
    revision: u64,
}

impl Default for SaveStore {
    fn default() -> Self { Self { slots: BTreeMap::new(), revision: 0 } }
}

impl SaveStore {
    pub fn new() -> Self { Self::default() }

    pub fn write(&mut self, index: u32, label: &str, payload: Value) -> Result<SaveSlot> {
        let slot = SaveSlot::new(index, label, SAVE_SCHEMA_VERSION, payload)?;
        self.slots.insert(index, slot.clone());
        self.revision += 1;
        Ok(slot)
    }

    pub fn insert(&mut self, slot: SaveSlot) -> Result<()> {
        slot.verify()?;
        self.slots.insert(slot.index, slot);
        self.revision += 1;
        Ok(())
    }

    /// Read a verified slot, migrating older schemas in place.
    pub fn read(&mut self, index: u32) -> Result<SaveSlot> {
        let mut slot = self.slots.get(&index)
            .ok_or_else(|| KeystoneError::invalid("save slot does not exist"))?
            .clone();
        slot.verify()?;
        if slot.schema < SAVE_SCHEMA_VERSION {
            slot.payload["version"] = json!(1);
            slot.schema = SAVE_SCHEMA_VERSION;
            slot.checksum = SaveSlot::digest(slot.index, &slot.label, slot.schema, &slot.payload);
            self.slots.insert(index, slot.clone());
            self.revision += 1;
        }
        Ok(slot)
    }

    pub fn delete(&mut self, index: u32) -> Result<()> {
        if self.slots.remove(&index).is_none() {
            return Err(KeystoneError::invalid("save slot does not exist"));
        }
        self.revision += 1;
        Ok(())
    }

    pub fn list(&self) -> Vec<u32> { self.slots.keys().copied().collect() }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SAVE_SCHEMA_VERSION, "revision": self.revision,
            "slots": self.slots.values().map(|slot| slot.to_json()).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let mut store = Self::new();
        if let Some(slots) = value.get("slots").and_then(Value::as_array) {
            for entry in slots {
                let slot = SaveSlot::from_json(entry)?;
                slot.verify()?;
                store.slots.insert(slot.index, slot);
            }
        }
        store.revision = value.get("revision").and_then(Value::as_u64).unwrap_or(0);
        Ok(store)
    }

    pub fn report(&self) -> Value {
        json!({"schema": SAVE_SCHEMA_VERSION, "revision": self.revision,
            "slots": self.slots.len(), "indices": self.list()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_rejects_blank_label() {
        assert!(SaveSlot::new(1, "", 1, json!({})).is_err());
    }

    #[test]
    fn store_rejects_corrupt_slot_on_load() {
        let mut store = SaveStore::new();
        store.write(1, "A", json!({"tick": 1})).unwrap();
        let encoded = store.to_json();
        let mut tampered = encoded.clone();
        tampered["slots"][0]["payload"]["tick"] = json!(99);
        assert!(SaveStore::from_json(&tampered).is_err());
    }
}
