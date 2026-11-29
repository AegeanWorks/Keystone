//! Deterministic loot tables with pity (CPU-only).
//!
//! Settings, tables and runtime state are plain JSON values, so the same seed
//! replays the same grant stream across runs. Rolls and counts are drawn from
//! a u64 LCG with integer modulo only: no floats participate in a roll.
//! Every mutation validates before it touches state. The module is pure
//! in-memory state and has no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;
const LCG_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const LCG_INCREMENT: u64 = 1_442_695_040_888_963_407;

/// Item rarity, ordered from least to most valuable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

impl Rarity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Common => "common",
            Self::Uncommon => "uncommon",
            Self::Rare => "rare",
            Self::Epic => "epic",
        }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "common" => Ok(Self::Common),
            "uncommon" => Ok(Self::Uncommon),
            "rare" => Ok(Self::Rare),
            "epic" => Ok(Self::Epic),
            other => Err(KeystoneError::invalid(format!("unknown rarity: {other}"))),
        }
    }

    /// Ascending value rank: common 0, uncommon 1, rare 2, epic 3.
    pub fn rank(&self) -> u8 {
        match self {
            Self::Common => 0,
            Self::Uncommon => 1,
            Self::Rare => 2,
            Self::Epic => 3,
        }
    }

    pub fn to_json(self) -> Value {
        json!(self.as_str())
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let text = value.as_str()
            .ok_or_else(|| KeystoneError::invalid("rarity must be a string"))?;
        Self::from_str(text)
    }
}

/// One weighted loot possibility with an inclusive item-count range.
#[derive(Debug, Clone, PartialEq)]
pub struct LootEntry {
    pub item: String,
    pub weight: u32,
    pub rarity: Rarity,
    pub min_count: u32,
    pub max_count: u32,
}

impl LootEntry {
    pub fn to_json(&self) -> Value {
        json!({
            "item": self.item,
            "weight": self.weight,
            "rarity": self.rarity.as_str(),
            "min_count": self.min_count,
            "max_count": self.max_count,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let item = value.get("item").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("loot entry needs an item"))?;
        let rarity = value.get("rarity")
            .ok_or_else(|| KeystoneError::invalid("loot entry needs a rarity"))?;
        Ok(Self {
            item: item.to_string(),
            weight: read_u32(value, "weight")?,
            rarity: Rarity::from_json(rarity)?,
            min_count: read_u32(value, "min_count")?,
            max_count: read_u32(value, "max_count")?,
        })
    }
}

/// A named loot table. Entries are kept sorted by item for stable draws.
#[derive(Debug, Clone, PartialEq)]
pub struct LootTable {
    pub id: u32,
    pub entries: Vec<LootEntry>,
}

impl LootTable {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "entries": self.entries.iter().map(LootEntry::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let entries = value.get("entries").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("loot table needs entries"))?
            .iter().map(LootEntry::from_json).collect::<Result<Vec<_>>>()?;
        validate_entries(&entries)?;
        let mut table = Self { id: read_u32(value, "id")?, entries };
        table.entries.sort_by(|left, right| left.item.cmp(&right.item));
        Ok(table)
    }
}

/// Validated limits used to construct a runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct LootSettings {
    pub seed: u64,
    pub max_tables: usize,
    pub max_entries: usize,
    pub grant_capacity: usize,
    pub pity_rolls: u32,
}

impl LootSettings {
    pub fn new(
        seed: u64,
        max_tables: usize,
        max_entries: usize,
        grant_capacity: usize,
        pity_rolls: u32,
    ) -> Result<Self> {
        if max_tables == 0 || max_entries == 0 || grant_capacity == 0 || pity_rolls == 0 {
            return Err(KeystoneError::invalid(
                "loot settings need positive capacities and pity_rolls"));
        }
        Ok(Self { seed, max_tables, max_entries, grant_capacity, pity_rolls })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "seed": self.seed,
            "max_tables": self.max_tables,
            "max_entries": self.max_entries,
            "grant_capacity": self.grant_capacity,
            "pity_rolls": self.pity_rolls,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            read_u64(value, "seed")?,
            read_usize(value, "max_tables")?,
            read_usize(value, "max_entries")?,
            read_usize(value, "grant_capacity")?,
            read_u32(value, "pity_rolls")?,
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "max_tables": self.max_tables,
            "max_entries": self.max_entries,
            "grant_capacity": self.grant_capacity,
            "pity_rolls": self.pity_rolls,
            "seed": self.seed,
        })
    }
}

/// One emitted loot grant, tagged with its tick and pity flag.
#[derive(Debug, Clone, PartialEq)]
pub struct LootGrant {
    pub tick: u64,
    pub table_id: u32,
    pub item: String,
    pub count: u32,
    pub rarity: Rarity,
    pub pity: bool,
}

impl LootGrant {
    pub fn to_json(&self) -> Value {
        json!({
            "tick": self.tick,
            "table_id": self.table_id,
            "item": self.item,
            "count": self.count,
            "rarity": self.rarity.as_str(),
            "pity": self.pity,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let item = value.get("item").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("loot grant needs an item"))?;
        let rarity = value.get("rarity")
            .ok_or_else(|| KeystoneError::invalid("loot grant needs a rarity"))?;
        let pity = value.get("pity").and_then(Value::as_bool)
            .ok_or_else(|| KeystoneError::invalid("loot grant needs a pity flag"))?;
        Ok(Self {
            tick: read_u64(value, "tick")?,
            table_id: read_u32(value, "table_id")?,
            item: item.to_string(),
            count: read_u32(value, "count")?,
            rarity: Rarity::from_json(rarity)?,
            pity,
        })
    }
}

/// Deterministic loot runtime with bounded history and per-table pity counters.
#[derive(Debug, Clone, PartialEq)]
pub struct LootRuntime {
    settings: LootSettings,
    tables: BTreeMap<u32, LootTable>,
    grants: Vec<LootGrant>,
    dry: BTreeMap<u32, u32>,
    state: u64,
    tick: u64,
}

impl LootRuntime {
    pub fn new(settings: LootSettings) -> Self {
        let state = settings.seed;
        Self {
            settings,
            tables: BTreeMap::new(),
            grants: Vec::new(),
            dry: BTreeMap::new(),
            state,
            tick: 0,
        }
    }

    pub fn settings(&self) -> &LootSettings { &self.settings }
    pub fn tables(&self) -> &BTreeMap<u32, LootTable> { &self.tables }
    pub fn grants(&self) -> &[LootGrant] { &self.grants }
    pub fn dry(&self) -> &BTreeMap<u32, u32> { &self.dry }
    pub fn tick(&self) -> u64 { self.tick }

    /// Advance the LCG one step and return the new state word.
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        self.state
    }

    /// Register a validated table, keeping entries in ascending item order.
    pub fn add_table(&mut self, table: LootTable) -> Result<()> {
        validate_entries(&table.entries)?;
        if table.entries.len() > self.settings.max_entries {
            return Err(KeystoneError::state("loot entry capacity reached"));
        }
        if self.tables.contains_key(&table.id) {
            return Err(KeystoneError::invalid(format!("duplicate loot table id {}", table.id)));
        }
        if self.tables.len() >= self.settings.max_tables {
            return Err(KeystoneError::state("loot table capacity reached"));
        }
        let mut table = table;
        table.entries.sort_by(|left, right| left.item.cmp(&right.item));
        self.tables.insert(table.id, table);
        Ok(())
    }

    /// Draw one grant. The two LCG draws are consumed in draw/count order on
    /// every roll, including pity rolls, so replay never depends on outcomes.
    pub fn roll(&mut self, table_id: u32) -> Result<LootGrant> {
        let table = self.tables.get(&table_id)
            .ok_or_else(|| KeystoneError::invalid(format!("unknown loot table {table_id}")))?
            .clone();
        let total: u64 = table.entries.iter().map(|entry| entry.weight as u64).sum();
        let draw = self.next() % total;
        let count_draw = self.next();

        let mut cumulative = 0u64;
        let mut picked = &table.entries[0];
        for entry in &table.entries {
            cumulative += entry.weight as u64;
            if draw < cumulative {
                picked = entry;
                break;
            }
        }

        let dry = self.dry.get(&table_id).copied().unwrap_or(0);
        let has_high = table.entries.iter().any(|entry| is_high(entry.rarity));
        let pity = dry >= self.settings.pity_rolls && has_high;
        let chosen = if pity {
            table.entries.iter()
                .max_by(|left, right| {
                    left.rarity.rank().cmp(&right.rarity.rank())
                        .then_with(|| left.item.cmp(&right.item))
                })
                .expect("validated loot table has an entry")
        } else {
            picked
        };

        let span = (chosen.max_count - chosen.min_count) as u64 + 1;
        let count = chosen.min_count as u64 + count_draw % span;
        let grant = LootGrant {
            tick: self.tick,
            table_id,
            item: chosen.item.clone(),
            count: count as u32,
            rarity: chosen.rarity,
            pity,
        };

        let next_dry = if pity || is_high(chosen.rarity) { 0 } else { dry + 1 };
        self.dry.insert(table_id, next_dry);

        self.grants.push(grant.clone());
        while self.grants.len() > self.settings.grant_capacity {
            self.grants.remove(0);
        }
        Ok(grant)
    }

    /// Advance one tick; the caller supplies dt but the RNG never sees it.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("loot dt must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "tables": self.tables.len(),
            "grants": self.grants.len(),
            "pity_rolls": self.settings.pity_rolls,
            "max_tables": self.settings.max_tables,
            "grant_capacity": self.settings.grant_capacity,
        })
    }

    pub fn to_json(&self) -> Value {
        let mut dry = Map::new();
        for (table_id, rolls) in &self.dry {
            dry.insert(table_id.to_string(), json!(rolls));
        }
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "tables": self.tables.values().map(LootTable::to_json).collect::<Vec<_>>(),
            "grants": self.grants.iter().map(LootGrant::to_json).collect::<Vec<_>>(),
            "dry": dry,
            "state": self.state,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("loot snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported loot snapshot schema"));
        }
        let settings_value = value.get("settings")
            .ok_or_else(|| KeystoneError::invalid("loot snapshot needs settings"))?;
        let settings = LootSettings::from_json(settings_value)?;

        let mut tables = BTreeMap::new();
        if let Some(entries) = value.get("tables").and_then(Value::as_array) {
            for entry in entries {
                let table = LootTable::from_json(entry)?;
                if tables.contains_key(&table.id) {
                    return Err(KeystoneError::invalid(format!("duplicate loot table id {}", table.id)));
                }
                tables.insert(table.id, table);
            }
        }

        let grants = match value.get("grants").and_then(Value::as_array) {
            Some(entries) => entries.iter().map(LootGrant::from_json).collect::<Result<Vec<_>>>()?,
            None => Vec::new(),
        };

        let mut dry = BTreeMap::new();
        if let Some(entries) = value.get("dry").and_then(Value::as_object) {
            for (key, rolls) in entries {
                let table_id = key.parse::<u32>()
                    .map_err(|_| KeystoneError::invalid("loot dry key must be a u32"))?;
                let rolls = rolls.as_u64()
                    .filter(|n| *n <= u32::MAX as u64)
                    .ok_or_else(|| KeystoneError::invalid("loot dry count must fit a u32"))?;
                dry.insert(table_id, rolls as u32);
            }
        }

        Ok(Self {
            settings,
            tables,
            grants,
            dry,
            state: read_u64(value, "state")?,
            tick: read_u64(value, "tick")?,
        })
    }
}

fn is_high(rarity: Rarity) -> bool {
    rarity.rank() >= Rarity::Rare.rank()
}

fn validate_entries(entries: &[LootEntry]) -> Result<()> {
    if entries.is_empty() {
        return Err(KeystoneError::invalid("loot table needs at least one entry"));
    }
    for entry in entries {
        if entry.item.trim().is_empty() {
            return Err(KeystoneError::invalid("loot entry item must be non-blank"));
        }
        if entry.weight == 0 {
            return Err(KeystoneError::invalid("loot entry weight must be positive"));
        }
        if entry.min_count > entry.max_count {
            return Err(KeystoneError::invalid("loot entry min_count exceeds max_count"));
        }
    }
    Ok(())
}

fn read_u64(value: &Value, key: &str) -> Result<u64> {
    value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("loot {key} must be an unsigned integer")))
}

fn read_u32(value: &Value, key: &str) -> Result<u32> {
    let number = read_u64(value, key)?;
    if number > u32::MAX as u64 {
        Err(KeystoneError::invalid(format!("loot {key} must fit a u32")))
    } else {
        Ok(number as u32)
    }
}

fn read_usize(value: &Value, key: &str) -> Result<usize> {
    let number = read_u64(value, key)?;
    if number > usize::MAX as u64 {
        Err(KeystoneError::invalid(format!("loot {key} exceeds usize range")))
    } else {
        Ok(number as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(LootSettings::new(1, 0, 64, 64, 8).is_err());
        assert!(LootSettings::new(1, 32, 0, 64, 8).is_err());
        assert!(LootSettings::new(1, 32, 64, 0, 8).is_err());
        assert!(LootSettings::new(1, 32, 64, 64, 0).is_err());
        assert!(LootSettings::new(1, 32, 64, 64, 8).is_ok());
    }

    #[test]
    fn roll_rejects_unknown_table() {
        let settings = LootSettings::new(7, 4, 8, 8, 3).unwrap();
        let mut runtime = LootRuntime::new(settings);
        assert!(runtime.roll(99).is_err());
        assert_eq!(runtime.report()["grants"], 0);
    }
}
