//! Deterministic CPU-only animation montage composite with sections and notifies.
//!
//! Sections and notifies are stored in a stable sorted order so that two
//! runtimes fed the same data produce byte-identical reports and JSON state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Map, Value};

const SCHEMA_VERSION: i64 = 1;

fn finite(label: &str, value: f64) -> Result<f64> {
    if !value.is_finite() {
        return Err(KeystoneError::invalid(format!("{label} must be a finite number")));
    }
    Ok(value)
}

fn check_schema(value: &Value, label: &str) -> Result<()> {
    let schema = value.get("schema").and_then(Value::as_i64).unwrap_or(1);
    if schema != SCHEMA_VERSION {
        return Err(KeystoneError::invalid(format!("{label} has unsupported schema {schema}")));
    }
    Ok(())
}

fn check_keys(obj: &Map<String, Value>, allowed: &[&str], label: &str) -> Result<()> {
    if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(KeystoneError::invalid(format!("{label} has unknown fields: {key}")));
    }
    Ok(())
}

fn non_blank(label: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(KeystoneError::invalid(format!("{label} must be non-blank")));
    }
    Ok(())
}

/// One named clip segment placed on a montage slot and time range.
#[derive(Debug, Clone, PartialEq)]
pub struct MontageSection {
    pub name: String,
    pub clip: String,
    pub start_s: f64,
    pub end_s: f64,
    pub slot: u8,
}

impl MontageSection {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name, "clip": self.clip, "start_s": self.start_s,
            "end_s": self.end_s, "slot": self.slot,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object()
            .ok_or_else(|| KeystoneError::invalid("montage section must be a JSON object"))?;
        check_keys(obj, &["name", "clip", "start_s", "end_s", "slot"], "montage section")?;
        let read_str = |key: &str| -> Result<String> {
            let text = obj.get(key).and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid(format!("montage section {key} must be a string")))?;
            Ok(text.to_string())
        };
        let read_time = |key: &str| -> Result<f64> {
            let raw = obj.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid(format!("montage section {key} must be a number")))?;
            finite(&format!("montage section {key}"), raw)
        };
        let slot = obj.get("slot").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("montage section slot must be an integer"))?;
        Ok(Self {
            name: read_str("name")?,
            clip: read_str("clip")?,
            start_s: read_time("start_s")?,
            end_s: read_time("end_s")?,
            slot: u8::try_from(slot)
                .map_err(|_| KeystoneError::invalid("montage section slot must fit in u8"))?,
        })
    }
}

/// A named event scheduled at a montage time.
#[derive(Debug, Clone, PartialEq)]
pub struct MontageNotify {
    pub name: String,
    pub time_s: f64,
}

impl MontageNotify {
    pub fn to_json(&self) -> Value {
        json!({ "name": self.name, "time_s": self.time_s })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object()
            .ok_or_else(|| KeystoneError::invalid("montage notify must be a JSON object"))?;
        check_keys(obj, &["name", "time_s"], "montage notify")?;
        let name = obj.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("montage notify name must be a string"))?;
        let time_s = obj.get("time_s").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("montage notify time_s must be a number"))?;
        Ok(Self { name: name.to_string(), time_s: finite("montage notify time_s", time_s)? })
    }
}

/// Validated capacities and blend duration for a montage runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct MontageSettings {
    pub max_sections: usize,
    pub max_notifies: usize,
    pub blend_seconds: f64,
}

impl MontageSettings {
    pub fn new(max_sections: usize, max_notifies: usize, blend_seconds: f64) -> Result<Self> {
        if max_sections == 0 || max_notifies == 0 {
            return Err(KeystoneError::invalid(
                "montage settings need a positive max_sections and max_notifies",
            ));
        }
        finite("montage blend_seconds", blend_seconds)?;
        if blend_seconds < 0.0 {
            return Err(KeystoneError::invalid("montage blend_seconds must be non-negative"));
        }
        Ok(Self { max_sections, max_notifies, blend_seconds })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "max_sections": self.max_sections,
            "max_notifies": self.max_notifies,
            "blend_seconds": self.blend_seconds,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object()
            .ok_or_else(|| KeystoneError::invalid("montage settings must be a JSON object"))?;
        check_keys(
            obj,
            &["schema", "max_sections", "max_notifies", "blend_seconds"],
            "montage settings",
        )?;
        check_schema(value, "montage settings")?;
        let count = |key: &str| -> Result<usize> {
            let number = obj.get(key).and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid(format!("montage {key} must be an integer")))?;
            usize::try_from(number)
                .map_err(|_| KeystoneError::invalid(format!("montage {key} is too large")))
        };
        let blend = obj.get("blend_seconds").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("montage blend_seconds must be a number"))?;
        Self::new(count("max_sections")?, count("max_notifies")?, blend)
    }

    pub fn report(&self) -> Value {
        json!({
            "max_sections": self.max_sections,
            "max_notifies": self.max_notifies,
            "blend_seconds": self.blend_seconds,
        })
    }
}

/// Fixed-step CPU-only montage composite with fully replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct MontageRuntime {
    settings: MontageSettings,
    sections: Vec<MontageSection>,
    notifies: Vec<MontageNotify>,
    time_s: f64,
    playing: bool,
    fired: Vec<String>,
    tick: u64,
}

impl MontageRuntime {
    pub fn new(settings: MontageSettings) -> Self {
        Self {
            settings,
            sections: Vec::new(),
            notifies: Vec::new(),
            time_s: 0.0,
            playing: false,
            fired: Vec::new(),
            tick: 0,
        }
    }

    pub fn settings(&self) -> &MontageSettings { &self.settings }
    pub fn sections(&self) -> &[MontageSection] { &self.sections }
    pub fn notifies(&self) -> &[MontageNotify] { &self.notifies }
    pub fn fired(&self) -> &[String] { &self.fired }
    pub fn time_s(&self) -> f64 { self.time_s }
    pub fn playing(&self) -> bool { self.playing }

    pub fn add_section(&mut self, section: MontageSection) -> Result<()> {
        non_blank("montage section name", &section.name)?;
        non_blank("montage section clip", &section.clip)?;
        finite("montage section start_s", section.start_s)?;
        finite("montage section end_s", section.end_s)?;
        if section.start_s < 0.0 {
            return Err(KeystoneError::invalid("montage section start_s must be non-negative"));
        }
        if section.end_s <= section.start_s {
            return Err(KeystoneError::invalid("montage section end_s must exceed start_s"));
        }
        if self.sections.iter().any(|existing| existing.name == section.name) {
            return Err(KeystoneError::invalid(format!(
                "duplicate montage section name {}", section.name
            )));
        }
        if self.sections.len() >= self.settings.max_sections {
            return Err(KeystoneError::state("montage section capacity exceeded"));
        }
        self.sections.push(section);
        self.sections.sort_by(|a, b| {
            a.start_s.total_cmp(&b.start_s).then_with(|| a.name.cmp(&b.name))
        });
        Ok(())
    }

    pub fn add_notify(&mut self, notify: MontageNotify) -> Result<()> {
        non_blank("montage notify name", &notify.name)?;
        finite("montage notify time_s", notify.time_s)?;
        if notify.time_s < 0.0 {
            return Err(KeystoneError::invalid("montage notify time_s must be non-negative"));
        }
        if self.notifies.len() >= self.settings.max_notifies {
            return Err(KeystoneError::state("montage notify capacity exceeded"));
        }
        self.notifies.push(notify);
        self.notifies.sort_by(|a, b| {
            a.time_s.total_cmp(&b.time_s).then_with(|| a.name.cmp(&b.name))
        });
        Ok(())
    }

    pub fn play(&mut self) -> Result<()> {
        self.playing = true;
        self.time_s = 0.0;
        self.fired.clear();
        Ok(())
    }

    /// Advance one step, fire every due notify in sorted order, and report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        finite("montage step", dt)?;
        if dt <= 0.0 {
            return Err(KeystoneError::invalid("montage step must be positive"));
        }
        if self.playing {
            self.time_s += dt;
            for notify in &self.notifies {
                if notify.time_s <= self.time_s && !self.fired.iter().any(|name| name == &notify.name) {
                    self.fired.push(notify.name.clone());
                }
            }
            if let Some(end_s) = self.sections.iter().map(|section| section.end_s)
                .max_by(|a, b| a.total_cmp(b))
            {
                if self.time_s > end_s {
                    self.playing = false;
                }
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "time_s": self.time_s,
            "sections": self.sections.len(),
            "notifies": self.notifies.len(),
            "fired": self.fired,
            "playing": self.playing,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "sections": self.sections.iter().map(MontageSection::to_json).collect::<Vec<_>>(),
            "notifies": self.notifies.iter().map(MontageNotify::to_json).collect::<Vec<_>>(),
            "time_s": self.time_s,
            "playing": self.playing,
            "fired": self.fired,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object()
            .ok_or_else(|| KeystoneError::invalid("montage runtime must be a JSON object"))?;
        check_keys(
            obj,
            &["schema", "settings", "sections", "notifies", "time_s", "playing", "fired", "tick"],
            "montage runtime",
        )?;
        check_schema(value, "montage runtime")?;
        let settings = MontageSettings::from_json(
            obj.get("settings").ok_or_else(|| KeystoneError::invalid("montage runtime needs settings"))?,
        )?;
        let raw_sections = obj.get("sections").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("montage runtime needs a sections array"))?;
        let raw_notifies = obj.get("notifies").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("montage runtime needs a notifies array"))?;
        let mut runtime = Self::new(settings);
        for raw in raw_sections {
            runtime.add_section(MontageSection::from_json(raw)?)?;
        }
        for raw in raw_notifies {
            runtime.add_notify(MontageNotify::from_json(raw)?)?;
        }
        let time_s = obj.get("time_s").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("montage runtime time_s must be a number"))?;
        runtime.time_s = finite("montage runtime time_s", time_s)?;
        runtime.playing = obj.get("playing").and_then(Value::as_bool)
            .ok_or_else(|| KeystoneError::invalid("montage runtime playing must be a boolean"))?;
        let raw_fired = obj.get("fired").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("montage runtime needs a fired array"))?;
        runtime.fired = raw_fired.iter().map(|name| {
            name.as_str()
                .map(str::to_string)
                .ok_or_else(|| KeystoneError::invalid("montage runtime fired names must be strings"))
        }).collect::<Result<Vec<_>>>()?;
        runtime.tick = match obj.get("tick") {
            None => 0,
            Some(Value::Number(number)) => number.as_u64()
                .ok_or_else(|| KeystoneError::invalid("montage runtime tick must be a non-negative integer"))?,
            Some(_) => return Err(KeystoneError::invalid("montage runtime tick must be an integer")),
        };
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        let settings = MontageSettings::new(8, 16, 0.1).unwrap();
        assert_eq!(MontageSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_sections"], 8);
        assert_eq!(settings.report()["blend_seconds"], 0.1);
        assert!(MontageSettings::new(0, 16, 0.1).is_err());
        assert!(MontageSettings::new(8, 0, 0.1).is_err());
        assert!(MontageSettings::new(8, 16, -0.1).is_err());
        assert!(MontageSettings::new(8, 16, f64::NAN).is_err());
    }

    #[test]
    fn notify_fires_once() {
        let mut runtime = MontageRuntime::new(MontageSettings::new(8, 16, 0.1).unwrap());
        runtime.add_section(MontageSection {
            name: "idle".to_string(), clip: "idle_clip".to_string(),
            start_s: 0.0, end_s: 1.0, slot: 0,
        }).unwrap();
        runtime.add_notify(MontageNotify { name: "hit".to_string(), time_s: 0.5 }).unwrap();
        runtime.play().unwrap();
        assert!(runtime.fired().is_empty());
        for _ in 0..40 {
            runtime.step(1.0 / 60.0).unwrap();
        }
        assert_eq!(runtime.fired(), &["hit".to_string()]);
        assert_eq!(runtime.report()["fired"], json!(["hit"]));
    }
}
