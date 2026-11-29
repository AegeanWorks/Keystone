//! Deterministic procedural name generator (CPU-only).
//!
//! Settings, records and runtime state are plain JSON values, so the same seed
//! replays the same name stream across runs. Syllable counts and picks are
//! drawn from a u64 LCG with integer modulo only: no floats participate in a
//! name. Every mutation validates before it touches state. The module is pure
//! in-memory state and has no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

const SCHEMA_VERSION: u32 = 1;
const LCG_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const LCG_INCREMENT: u64 = 1_442_695_040_888_963_407;
const NAME_CACHE_CAPACITY: usize = 1024;
const MAX_SYLLABLES: usize = 8;

/// Syllable family used to assemble a generated name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameStyle {
    Fantasy,
    SciFi,
    Rural,
}

impl NameStyle {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fantasy => "fantasy",
            Self::SciFi => "scifi",
            Self::Rural => "rural",
        }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "fantasy" => Ok(Self::Fantasy),
            "scifi" => Ok(Self::SciFi),
            "rural" => Ok(Self::Rural),
            other => Err(KeystoneError::invalid(format!("unknown name style: {other}"))),
        }
    }

    pub fn to_json(self) -> Value {
        json!(self.as_str())
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let text = value.as_str()
            .ok_or_else(|| KeystoneError::invalid("name style must be a string"))?;
        Self::from_str(text)
    }
}

/// Validated limits used to construct a runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameSettings {
    pub seed: u64,
    pub min_syllables: usize,
    pub max_syllables: usize,
    pub style: NameStyle,
}

impl NameSettings {
    pub fn new(
        seed: u64,
        min_syllables: usize,
        max_syllables: usize,
        style: NameStyle,
    ) -> Result<Self> {
        if min_syllables == 0 {
            return Err(KeystoneError::invalid("name min_syllables must be positive"));
        }
        if max_syllables < min_syllables {
            return Err(KeystoneError::invalid(
                "name max_syllables must not be below min_syllables"));
        }
        if max_syllables > MAX_SYLLABLES {
            return Err(KeystoneError::invalid(format!(
                "name max_syllables must not exceed {MAX_SYLLABLES}")));
        }
        Ok(Self { seed, min_syllables, max_syllables, style })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "seed": self.seed,
            "min_syllables": self.min_syllables,
            "max_syllables": self.max_syllables,
            "style": self.style.as_str(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let style = value.get("style")
            .ok_or_else(|| KeystoneError::invalid("name settings need a style"))?;
        Self::new(
            read_u64(value, "seed")?,
            read_usize(value, "min_syllables")?,
            read_usize(value, "max_syllables")?,
            NameStyle::from_json(style)?,
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "seed": self.seed,
            "min_syllables": self.min_syllables,
            "max_syllables": self.max_syllables,
            "style": self.style.as_str(),
        })
    }
}

/// One emitted name, tagged with its issue id and style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameRecord {
    pub id: u64,
    pub name: String,
    pub style: NameStyle,
}

impl NameRecord {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "style": self.style.as_str(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("name record needs a name"))?;
        let style = value.get("style")
            .ok_or_else(|| KeystoneError::invalid("name record needs a style"))?;
        Ok(Self {
            id: read_u64(value, "id")?,
            name: name.to_string(),
            style: NameStyle::from_json(style)?,
        })
    }
}

/// Deterministic name runtime with a bounded FIFO cache of issued names.
#[derive(Debug, Clone, PartialEq)]
pub struct NameRuntime {
    settings: NameSettings,
    state: u64,
    issued: u64,
    names: Vec<NameRecord>,
}

impl NameRuntime {
    pub fn new(settings: NameSettings) -> Self {
        let state = settings.seed;
        Self { settings, state, issued: 0, names: Vec::new() }
    }

    pub fn settings(&self) -> &NameSettings { &self.settings }
    pub fn state(&self) -> u64 { self.state }
    pub fn issued(&self) -> u64 { self.issued }
    pub fn names(&self) -> &[NameRecord] { &self.names }

    /// Advance the LCG one step and return the new state word.
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        self.state
    }

    /// Draw one name. Both LCG draws are consumed in count/pick order on every
    /// call, so replay never depends on the resulting name.
    pub fn generate(&mut self) -> Result<NameRecord> {
        let min = self.settings.min_syllables;
        let max = self.settings.max_syllables;
        let span = (max - min + 1) as u64;
        let count = min + (self.next() % span) as usize;

        let table = syllables(self.settings.style);
        let mut name = String::new();
        for _ in 0..count {
            let index = (self.next() % table.len() as u64) as usize;
            name.push_str(table[index]);
        }
        if let Some(first) = name.get_mut(0..1) {
            first.make_ascii_uppercase();
        }

        let record = NameRecord {
            id: self.issued,
            name,
            style: self.settings.style,
        };
        self.issued = self.issued.wrapping_add(1);
        self.names.push(record.clone());
        while self.names.len() > NAME_CACHE_CAPACITY {
            self.names.remove(0);
        }
        Ok(record)
    }

    /// Advance one step; the caller supplies dt but the LCG never sees it.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("name generator dt must be positive and finite"));
        }
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "issued": self.issued,
            "cached": self.names.len(),
            "style": self.settings.style.as_str(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "state": self.state,
            "issued": self.issued,
            "names": self.names.iter().map(NameRecord::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("name snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported name snapshot schema"));
        }
        let settings_value = value.get("settings")
            .ok_or_else(|| KeystoneError::invalid("name snapshot needs settings"))?;
        let settings = NameSettings::from_json(settings_value)?;
        let names = match value.get("names").and_then(Value::as_array) {
            Some(entries) => entries.iter().map(NameRecord::from_json).collect::<Result<Vec<_>>>()?,
            None => Vec::new(),
        };
        Ok(Self {
            settings,
            state: read_u64(value, "state")?,
            issued: read_u64(value, "issued")?,
            names,
        })
    }
}

fn syllables(style: NameStyle) -> &'static [&'static str] {
    const FANTASY: [&str; 5] = ["ar", "bor", "el", "mir", "th"];
    const SCIFI: [&str; 5] = ["vek", "xon", "ny", "ra", "tor"];
    const RURAL: [&str; 5] = ["ash", "brook", "field", "mere", "wick"];
    match style {
        NameStyle::Fantasy => &FANTASY,
        NameStyle::SciFi => &SCIFI,
        NameStyle::Rural => &RURAL,
    }
}

fn read_u64(value: &Value, key: &str) -> Result<u64> {
    value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("name {key} must be an unsigned integer")))
}

fn read_usize(value: &Value, key: &str) -> Result<usize> {
    let number = read_u64(value, key)?;
    if number > usize::MAX as u64 {
        Err(KeystoneError::invalid(format!("name {key} exceeds usize range")))
    } else {
        Ok(number as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_range() {
        assert!(NameSettings::new(7, 0, 4, NameStyle::Fantasy).is_err());
        assert!(NameSettings::new(7, 5, 4, NameStyle::Fantasy).is_err());
        assert!(NameSettings::new(7, 2, 9, NameStyle::Fantasy).is_err());
        assert!(NameSettings::new(7, 2, 8, NameStyle::Fantasy).is_ok());
        assert!(NameSettings::new(7, 2, 2, NameStyle::Rural).is_ok());
    }

    #[test]
    fn generate_is_deterministic() {
        let first = NameSettings::new(7, 2, 4, NameStyle::Fantasy).unwrap();
        let mut a = NameRuntime::new(first.clone());
        let mut b = NameRuntime::new(first);
        for _ in 0..12 {
            assert_eq!(a.generate().unwrap(), b.generate().unwrap());
        }
        assert_eq!(a.names(), b.names());
        assert_eq!(a.report(), b.report());
        assert_eq!(a.to_json(), b.to_json());
        assert!(a.step(f64::NAN).is_err());
        assert!(a.step(0.0).is_err());
        assert_eq!(a.step(1.0 / 60.0).unwrap(), a.report());
    }
}
