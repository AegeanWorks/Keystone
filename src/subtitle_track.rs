//! Deterministic subtitle scheduling with replayable caption timing.
//!
//! Captions store their text directly (no localization lookup), so a runtime
//! restored from JSON replays the exact same active set. Ordering is total:
//! insertion sorts by start/end/id, while the active set sorts by descending
//! priority and ascending start/id before truncation.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// A single timed subtitle line.
#[derive(Debug, Clone, PartialEq)]
pub struct Caption {
    pub id: String,
    pub text: String,
    pub start_s: f64,
    pub end_s: f64,
    pub priority: u8,
}

impl Caption {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "text": self.text,
            "start_s": self.start_s,
            "end_s": self.end_s,
            "priority": self.priority,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("caption id is required"))?;
        let start_s = value
            .get("start_s")
            .and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("caption start_s must be a number"))?;
        let end_s = value
            .get("end_s")
            .and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("caption end_s must be a number"))?;
        let priority = value
            .get("priority")
            .and_then(Value::as_u64)
            .and_then(|priority| u8::try_from(priority).ok())
            .ok_or_else(|| KeystoneError::invalid("caption priority must be a byte"))?;
        Ok(Self {
            id: id.to_string(),
            text: value.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            start_s,
            end_s,
            priority,
        })
    }
}

/// Validated subtitle configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleSettings {
    pub locale: String,
    pub max_lines: usize,
    pub safe_margin_s: f64,
}

impl SubtitleSettings {
    pub fn new(locale: impl Into<String>, max_lines: usize, safe_margin_s: f64) -> Result<Self> {
        let locale = locale.into();
        if locale.trim().is_empty() {
            return Err(KeystoneError::invalid("locale must be non-blank"));
        }
        if !(1..=8).contains(&max_lines) {
            return Err(KeystoneError::invalid("max_lines must be between 1 and 8"));
        }
        if !safe_margin_s.is_finite() || safe_margin_s < 0.0 {
            return Err(KeystoneError::invalid("safe_margin_s must be finite and non-negative"));
        }
        Ok(Self { locale, max_lines, safe_margin_s })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "locale": self.locale,
            "max_lines": self.max_lines,
            "safe_margin_s": self.safe_margin_s,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let locale = value
            .get("locale")
            .and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("locale is required"))?;
        let max_lines = value
            .get("max_lines")
            .and_then(Value::as_u64)
            .and_then(|lines| usize::try_from(lines).ok())
            .unwrap_or(0);
        let safe_margin_s = value
            .get("safe_margin_s")
            .and_then(Value::as_f64)
            .unwrap_or(f64::NAN);
        Self::new(locale, max_lines, safe_margin_s)
    }

    pub fn report(&self) -> Value {
        json!({
            "locale": self.locale,
            "max_lines": self.max_lines,
            "safe_margin_s": self.safe_margin_s,
        })
    }
}

/// Fixed-step runtime that selects the active subtitle lines deterministically.
#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleRuntime {
    settings: SubtitleSettings,
    captions: Vec<Caption>,
    time_s: f64,
    tick: u64,
}

impl SubtitleRuntime {
    pub fn new(settings: SubtitleSettings) -> Self {
        Self { settings, captions: Vec::new(), time_s: 0.0, tick: 0 }
    }

    pub fn settings(&self) -> &SubtitleSettings { &self.settings }

    pub fn captions(&self) -> &[Caption] { &self.captions }

    pub fn time_s(&self) -> f64 { self.time_s }

    pub fn add_caption(&mut self, caption: Caption) -> Result<()> {
        if caption.id.trim().is_empty() {
            return Err(KeystoneError::invalid("caption id must be non-blank"));
        }
        if caption.text.trim().is_empty() {
            return Err(KeystoneError::invalid("caption text must be non-blank"));
        }
        if !caption.start_s.is_finite()
            || !caption.end_s.is_finite()
            || caption.start_s < 0.0
            || caption.end_s < 0.0
        {
            return Err(KeystoneError::invalid(
                "caption start_s and end_s must be finite and non-negative",
            ));
        }
        if caption.end_s <= caption.start_s {
            return Err(KeystoneError::invalid("caption end_s must be greater than start_s"));
        }
        if self.captions.iter().any(|existing| existing.id == caption.id) {
            return Err(KeystoneError::invalid(format!("duplicate caption id: {}", caption.id)));
        }
        self.captions.push(caption);
        self.captions.sort_by(|a, b| {
            a.start_s
                .partial_cmp(&b.start_s)
                .unwrap()
                .then_with(|| a.end_s.partial_cmp(&b.end_s).unwrap())
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(())
    }

    /// Active captions at the current time, highest priority first, capped at
    /// max_lines. A caption is active on [start_s, end_s + safe_margin_s).
    pub fn active(&self) -> Vec<Caption> {
        let mut active: Vec<Caption> = self
            .captions
            .iter()
            .filter(|caption| {
                self.time_s >= caption.start_s
                    && self.time_s < caption.end_s + self.settings.safe_margin_s
            })
            .cloned()
            .collect();
        active.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| a.start_s.partial_cmp(&b.start_s).unwrap())
                .then_with(|| a.id.cmp(&b.id))
        });
        active.truncate(self.settings.max_lines);
        active
    }

    pub fn seek(&mut self, time_s: f64) -> Result<Value> {
        if !time_s.is_finite() || time_s < 0.0 {
            return Err(KeystoneError::invalid("seek time must be finite and non-negative"));
        }
        self.time_s = time_s;
        Ok(self.report())
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("subtitle step must be positive and finite"));
        }
        self.time_s += dt;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "time_s": self.time_s,
            "captions": self.captions.len(),
            "active": self.active().len(),
            "locale": self.settings.locale,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "captions": self.captions.iter().map(Caption::to_json).collect::<Vec<_>>(),
            "time_s": self.time_s,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = SubtitleSettings::from_json(
            value
                .get("settings")
                .ok_or_else(|| KeystoneError::invalid("settings are required"))?,
        )?;
        let mut runtime = Self::new(settings);
        if let Some(captions) = value.get("captions").and_then(Value::as_array) {
            for caption in captions {
                runtime.add_caption(Caption::from_json(caption)?)?;
            }
        }
        runtime.time_s = value.get("time_s").and_then(Value::as_f64).unwrap_or(0.0);
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_lines() {
        assert!(SubtitleSettings::new("en", 0, 0.25).is_err());
        assert!(SubtitleSettings::new("en", 9, 0.25).is_err());
        assert!(SubtitleSettings::new("  ", 2, 0.25).is_err());
        assert!(SubtitleSettings::new("en", 2, -0.1).is_err());
        assert!(SubtitleSettings::new("en", 2, f64::NAN).is_err());
        let settings = SubtitleSettings::new("en", 2, 0.25).unwrap();
        assert_eq!(SubtitleSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn active_boundaries() {
        let mut runtime = SubtitleRuntime::new(
            SubtitleSettings::new("en", 2, 0.25).unwrap(),
        );
        runtime
            .add_caption(Caption {
                id: "only".to_string(),
                text: "hello".to_string(),
                start_s: 1.0,
                end_s: 2.0,
                priority: 1,
            })
            .unwrap();
        runtime.seek(0.99).unwrap();
        assert!(runtime.active().is_empty());
        runtime.seek(1.0).unwrap();
        assert_eq!(runtime.active().len(), 1);
        runtime.seek(2.24).unwrap();
        assert_eq!(runtime.active().len(), 1);
        runtime.seek(2.25).unwrap();
        assert!(runtime.active().is_empty());
    }
}
