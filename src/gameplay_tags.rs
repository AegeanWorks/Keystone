//! Deterministic hierarchical gameplay tags and serialized queries.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Registry of hierarchical gameplay tag names.
#[derive(Debug, Clone, PartialEq)]
pub struct GameplayTagRegistry {
    tags: BTreeSet<String>,
}

impl Default for GameplayTagRegistry {
    fn default() -> Self { Self { tags: BTreeSet::new() } }
}

impl GameplayTagRegistry {
    pub fn new() -> Self { Self::default() }

    fn validate(tag: &str) -> Result<()> {
        if tag.trim().is_empty() || tag.starts_with('.') || tag.ends_with('.')
            || tag.contains("..") {
            return Err(KeystoneError::invalid("gameplay tag must be a non-empty dotted path"));
        }
        Ok(())
    }

    pub fn register(&mut self, tag: &str) -> Result<()> {
        Self::validate(tag)?;
        if self.tags.contains(tag) {
            return Err(KeystoneError::invalid("gameplay tag already exists"));
        }
        let mut parts = tag.split('.');
        let mut prefix = String::new();
        while let Some(part) = parts.next() {
            if !prefix.is_empty() { prefix.push('.'); }
            prefix.push_str(part);
            if parts.clone().next().is_some() && !self.tags.contains(&prefix) {
                return Err(KeystoneError::invalid("gameplay tag parent is not registered"));
            }
        }
        self.tags.insert(tag.to_string());
        Ok(())
    }

    pub fn has(&self, tag: &str) -> bool { self.tags.contains(tag) }

    pub fn has_parent(&self, tag: &str, parent: &str) -> bool {
        self.has(tag) && (tag == parent || tag.starts_with(&format!("{parent}.")))
    }

    pub fn children(&self, parent: &str) -> Vec<String> {
        let prefix = format!("{parent}.");
        self.tags.iter()
            .filter(|tag| tag.starts_with(&prefix)
                && !tag[prefix.len()..].contains('.'))
            .cloned().collect()
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "tags": self.tags.iter().cloned().collect::<Vec<_>>()})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let mut registry = Self::new();
        if let Some(tags) = value.get("tags").and_then(Value::as_array) {
            for entry in tags {
                registry.register(entry.as_str()
                    .ok_or_else(|| KeystoneError::invalid("gameplay tag must be text"))?)?;
            }
        }
        Ok(registry)
    }

    pub fn report(&self) -> Value {
        json!({"tags": self.tags.len(), "names": self.tags.iter().cloned().collect::<Vec<_>>()})
    }
}

/// Serialized tag requirement with parent-aware matching and exclusions.
#[derive(Debug, Clone, PartialEq)]
pub struct GameplayTagQuery {
    required: Vec<String>,
    excluded: Vec<String>,
}

impl GameplayTagQuery {
    pub fn new(required: Vec<String>, excluded: Vec<String>) -> Result<Self> {
        if required.is_empty() {
            return Err(KeystoneError::invalid("tag query needs a requirement"));
        }
        if required.iter().chain(excluded.iter()).any(|tag| tag.trim().is_empty()) {
            return Err(KeystoneError::invalid("tag query has a blank tag"));
        }
        Ok(Self { required, excluded })
    }

    pub fn matches(&self, registry: &GameplayTagRegistry, tags: &BTreeSet<String>) -> bool {
        self.required.iter().all(|needed| {
            tags.iter().any(|tag| registry.has_parent(tag, needed))
        }) && self.excluded.iter().all(|forbidden| {
            !tags.iter().any(|tag| registry.has_parent(tag, forbidden))
        })
    }

    pub fn to_json(&self) -> Value {
        json!({"required": self.required, "excluded": self.excluded})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let read = |key: &str| -> Result<Vec<String>> {
            value.get(key).and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("tag query needs arrays"))?
                .iter().map(|entry| entry.as_str().map(str::to_string)
                    .ok_or_else(|| KeystoneError::invalid("tag query entries must be text")))
                .collect()
        };
        Self::new(read("required")?, read("excluded")?)
    }

    pub fn report(&self) -> Value {
        json!({"required": self.required, "excluded": self.excluded})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_rejects_orphan_parent() {
        let mut registry = GameplayTagRegistry::new();
        assert!(registry.register("a.b").is_err());
        registry.register("a").unwrap();
        assert!(registry.register("a.b").is_ok());
    }

    #[test]
    fn query_rejects_empty_requirement() {
        assert!(GameplayTagQuery::new(vec![], vec![]).is_err());
    }
}
