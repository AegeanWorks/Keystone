//! Deterministic localization with replayable queued lookups.
//!
//! Translations are stored per entry in a BTreeMap keyed by locale. Plural
//! variants use the `locale#category` form (for example `en#one`), with the
//! plain locale acting as the generic form. All resolution is pure and ordered
//! so a saved runtime replays identically.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Simplified plural categories used when localizing counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluralRules {
    English,
    Simple,
    CountOnly,
}

impl PluralRules {
    pub fn as_str(&self) -> &'static str {
        match self {
            PluralRules::English => "english",
            PluralRules::Simple => "simple",
            PluralRules::CountOnly => "count_only",
        }
    }

    /// Unknown or empty locales use English rules; the explicit simple and
    /// count-only tokens select their reduced rule sets.
    pub fn from_str(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "simple" | "simple-plural" => PluralRules::Simple,
            "count_only" | "count-only" | "countonly" => PluralRules::CountOnly,
            _ => PluralRules::English,
        }
    }
}

/// Validated locale configuration for a localization runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct LocaleSettings {
    pub default_locale: String,
    pub locales: Vec<String>,
    pub fallback_chain: Vec<String>,
    pub pseudo: bool,
    pub batch: usize,
}

fn string_array(value: Option<&Value>, name: &str) -> Result<Vec<String>> {
    let array = value
        .and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid(format!("{} must be an array", name)))?;
    array
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| KeystoneError::invalid(format!("{} entries must be text", name)))
        })
        .collect()
}

impl LocaleSettings {
    pub fn new(
        default_locale: impl Into<String>,
        locales: Vec<String>,
        fallback_chain: Vec<String>,
        pseudo: bool,
        batch: usize,
    ) -> Result<Self> {
        let default_locale = default_locale.into();
        if default_locale.trim().is_empty() {
            return Err(KeystoneError::invalid("default locale must be non-blank"));
        }
        if locales.iter().any(|locale| locale.trim().is_empty()) {
            return Err(KeystoneError::invalid("locales must be non-blank"));
        }
        if fallback_chain.iter().any(|locale| locale.trim().is_empty()) {
            return Err(KeystoneError::invalid("fallback locales must be non-blank"));
        }
        if !(1..=64).contains(&batch) {
            return Err(KeystoneError::invalid("batch must be between 1 and 64"));
        }
        let mut seen = BTreeSet::new();
        for locale in &fallback_chain {
            if locale == &default_locale {
                return Err(KeystoneError::invalid("fallback chain cannot contain the default locale"));
            }
            if !seen.insert(locale.clone()) {
                return Err(KeystoneError::invalid("fallback chain cannot contain duplicates"));
            }
        }
        Ok(Self { default_locale, locales, fallback_chain, pseudo, batch })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "default_locale": self.default_locale,
            "locales": self.locales,
            "fallback_chain": self.fallback_chain,
            "pseudo": self.pseudo,
            "batch": self.batch,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let default_locale = value
            .get("default_locale")
            .and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("default_locale is required"))?
            .to_string();
        let locales = string_array(value.get("locales"), "locales")?;
        let fallback_chain = string_array(value.get("fallback_chain"), "fallback_chain")?;
        let pseudo = value.get("pseudo").and_then(Value::as_bool).unwrap_or(false);
        let batch = value
            .get("batch")
            .and_then(Value::as_u64)
            .and_then(|batch| usize::try_from(batch).ok())
            .unwrap_or(0);
        Self::new(default_locale, locales, fallback_chain, pseudo, batch)
    }

    pub fn report(&self) -> Value {
        json!({"default_locale": self.default_locale, "locales": self.locales, "batch": self.batch})
    }
}

/// One localized key with its source text and locale-keyed translations.
#[derive(Debug, Clone, PartialEq)]
pub struct StringEntry {
    pub key: String,
    pub source: String,
    pub translations: BTreeMap<String, String>,
}

impl StringEntry {
    pub fn new(key: impl Into<String>, source: impl Into<String>) -> Self {
        Self { key: key.into(), source: source.into(), translations: BTreeMap::new() }
    }

    pub fn with_translation(mut self, locale: impl Into<String>, text: impl Into<String>) -> Self {
        self.translations.insert(locale.into(), text.into());
        self
    }

    pub fn to_json(&self) -> Value {
        json!({"key": self.key, "source": self.source, "translations": self.translations})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let key = value
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("entry key is required"))?
            .to_string();
        let source = value.get("source").and_then(Value::as_str).unwrap_or("").to_string();
        let mut translations = BTreeMap::new();
        if let Some(entries) = value.get("translations").and_then(Value::as_object) {
            for (locale, text) in entries {
                let text = text
                    .as_str()
                    .ok_or_else(|| KeystoneError::invalid("translation must be text"))?;
                translations.insert(locale.clone(), text.to_string());
            }
        }
        Ok(Self { key, source, translations })
    }
}

/// A queued localization lookup.
#[derive(Debug, Clone, PartialEq)]
pub struct LookupRequest {
    pub key: String,
    pub locale: String,
    pub count: i64,
}

impl LookupRequest {
    pub fn to_json(&self) -> Value {
        json!({"key": self.key, "locale": self.locale, "count": self.count})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Ok(Self {
            key: value
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("request key is required"))?
                .to_string(),
            locale: value.get("locale").and_then(Value::as_str).unwrap_or("").to_string(),
            count: value.get("count").and_then(Value::as_i64).unwrap_or(0),
        })
    }
}

/// The deterministic outcome of a single lookup.
#[derive(Debug, Clone, PartialEq)]
pub struct LookupResult {
    pub key: String,
    pub locale: String,
    pub text: String,
    pub resolved_locale: String,
    pub plural_category: String,
    pub missing: bool,
}

impl LookupResult {
    pub fn to_json(&self) -> Value {
        json!({
            "key": self.key, "locale": self.locale, "text": self.text,
            "resolved_locale": self.resolved_locale,
            "plural_category": self.plural_category, "missing": self.missing,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Ok(Self {
            key: value
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("result key is required"))?
                .to_string(),
            locale: value.get("locale").and_then(Value::as_str).unwrap_or("").to_string(),
            text: value.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            resolved_locale: value
                .get("resolved_locale")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            plural_category: value
                .get("plural_category")
                .and_then(Value::as_str)
                .unwrap_or("other")
                .to_string(),
            missing: value.get("missing").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// Fixed-step runtime that drains queued lookups in deterministic order.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalizationRuntime {
    settings: LocaleSettings,
    entries: BTreeMap<String, StringEntry>,
    queue: VecDeque<LookupRequest>,
    resolved: Vec<LookupResult>,
    revision: u64,
    tick: u64,
}

impl Default for LocalizationRuntime {
    fn default() -> Self {
        Self::new(
            LocaleSettings::new("en", vec!["en".to_string()], vec![], false, 8)
                .expect("default locale settings must be valid"),
        )
    }
}

impl LocalizationRuntime {
    pub fn new(settings: LocaleSettings) -> Self {
        Self {
            settings,
            entries: BTreeMap::new(),
            queue: VecDeque::new(),
            resolved: Vec::new(),
            revision: 0,
            tick: 0,
        }
    }

    pub fn settings(&self) -> &LocaleSettings { &self.settings }

    pub fn resolved(&self) -> &[LookupResult] { &self.resolved }

    pub fn queue_len(&self) -> usize { self.queue.len() }

    pub fn add_entry(&mut self, entry: StringEntry) -> Result<()> {
        if entry.key.trim().is_empty() {
            return Err(KeystoneError::invalid("entry key must be non-blank"));
        }
        if self.entries.contains_key(&entry.key) {
            return Err(KeystoneError::invalid(format!("duplicate entry key: {}", entry.key)));
        }
        self.entries.insert(entry.key.clone(), entry);
        Ok(())
    }

    pub fn request(&mut self, key: String, locale: String, count: i64) {
        self.queue.push_back(LookupRequest { key, locale, count });
    }

    fn pseudo(text: &str) -> String { format!("⟦{}⟧[pseudo]", text) }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("localization step must be positive and finite"));
        }
        let mut processed = 0usize;
        for _ in 0..self.settings.batch {
            let Some(request) = self.queue.pop_front() else { break; };
            processed += 1;
            let rules = PluralRules::from_str(&request.locale);
            let suffix = match rules {
                PluralRules::English => {
                    if request.count == 1 { "one" } else { "other" }
                },
                PluralRules::Simple => {
                    if request.count == 1 { "one" }
                    else if request.count == 0 { "zero" }
                    else { "other" }
                },
                PluralRules::CountOnly => "other",
            };

            let mut locales = Vec::new();
            let candidates = std::iter::once(&request.locale)
                .chain(self.settings.fallback_chain.iter())
                .chain(std::iter::once(&self.settings.default_locale));
            for locale in candidates {
                if !locales.contains(locale) {
                    locales.push(locale.clone());
                }
            }

            let mut found: Option<(String, String)> = None;
            if let Some(entry) = self.entries.get(&request.key) {
                for locale in &locales {
                    let plural_key = format!("{}#{}", locale, suffix);
                    if let Some(text) = entry.translations.get(&plural_key) {
                        found = Some((text.clone(), locale.clone()));
                        break;
                    }
                    if let Some(text) = entry.translations.get(locale) {
                        found = Some((text.clone(), locale.clone()));
                        break;
                    }
                }
                if found.is_none() {
                    let plural_key = format!("{}#{}", request.key, suffix);
                    if let Some(text) = entry.translations.get(&plural_key) {
                        found = Some((text.clone(), String::new()));
                    }
                    if found.is_none() {
                        if let Some(text) = entry.translations.get(&request.key) {
                            found = Some((text.clone(), String::new()));
                        }
                    }
                }
            }

            let (mut text, resolved_locale, missing) = match found {
                Some((text, locale)) => (text, locale, false),
                None => match self.entries.get(&request.key) {
                    Some(entry) => (entry.source.clone(), String::new(), false),
                    None => (request.key.clone(), String::new(), true),
                },
            };
            if self.settings.pseudo {
                text = Self::pseudo(&text);
            }
            self.resolved.push(LookupResult {
                key: request.key,
                locale: request.locale,
                text,
                resolved_locale,
                plural_category: suffix.to_string(),
                missing,
            });
        }
        if processed > 0 && self.queue.is_empty() {
            self.revision += 1;
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "entries": self.entries.values().map(StringEntry::to_json).collect::<Vec<_>>(),
            "queue": self.queue.iter().map(LookupRequest::to_json).collect::<Vec<_>>(),
            "resolved": self.resolved.iter().map(LookupResult::to_json).collect::<Vec<_>>(),
            "revision": self.revision,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = LocaleSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("settings are required"))?,
        )?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("entries").and_then(Value::as_array) {
            for entry in entries {
                runtime.add_entry(StringEntry::from_json(entry)?)?;
            }
        }
        if let Some(queue) = value.get("queue").and_then(Value::as_array) {
            for request in queue {
                runtime.queue.push_back(LookupRequest::from_json(request)?);
            }
        }
        if let Some(resolved) = value.get("resolved").and_then(Value::as_array) {
            for result in resolved {
                runtime.resolved.push(LookupResult::from_json(result)?);
            }
        }
        runtime.revision = value.get("revision").and_then(Value::as_u64).unwrap_or(0);
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "revision": self.revision,
            "queued": self.queue.len(),
            "resolved": self.resolved.len(),
            "missing": self.resolved.iter().filter(|result| result.missing).count(),
            "locales": self.settings.locales.len(),
            "entries": self.entries.len(),
            "pseudo": self.settings.pseudo,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_empty_locale() {
        assert!(LocaleSettings::new("", vec!["en".to_string()], vec![], false, 8).is_err());
        assert!(LocaleSettings::new("en", vec![" ".to_string()], vec![], false, 8).is_err());
        assert!(LocaleSettings::new(
            "en", vec!["en".to_string()], vec!["en".to_string()], false, 8,
        ).is_err());
        assert!(LocaleSettings::new(
            "en", vec!["en".to_string()], vec!["fr".to_string(), "fr".to_string()], false, 8,
        ).is_err());
        assert!(LocaleSettings::new("en", vec!["en".to_string()], vec![], false, 0).is_err());
        assert!(LocaleSettings::new("en", vec!["en".to_string()], vec![], false, 65).is_err());
    }

    #[test]
    fn pseudo_is_pure() {
        let text = "hello";
        assert_eq!(LocalizationRuntime::pseudo(text), "⟦hello⟧[pseudo]");
        assert_eq!(LocalizationRuntime::pseudo(text), LocalizationRuntime::pseudo(text));
        assert_eq!(text, "hello");
    }
}
