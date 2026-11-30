//! Deterministic, CPU-only replay bookmarks with capped, replayable state.
//!
//! A bookmark captures a stable label and an opaque state digest at the tick
//! it was marked. Ordering is always by (tick, id) so two runtimes fed the
//! same operations produce identical reports and JSON snapshots.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Fixed capacities for retained bookmarks and label text.
#[derive(Debug, Clone, PartialEq)]
pub struct BookmarkSettings {
    pub max_bookmarks: usize,
    pub max_label_len: usize,
}

fn usize_field(value: &Value, key: &str) -> Result<usize> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("bookmark settings need {key}")))?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("bookmark {key} is too large")))
}

impl BookmarkSettings {
    pub fn new(max_bookmarks: usize, max_label_len: usize) -> Result<Self> {
        if max_bookmarks == 0 || max_label_len == 0 {
            return Err(KeystoneError::invalid("bookmark capacities must be positive"));
        }
        Ok(Self { max_bookmarks, max_label_len })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_bookmarks": self.max_bookmarks,
            "max_label_len": self.max_label_len,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            usize_field(value, "max_bookmarks")?,
            usize_field(value, "max_label_len")?,
        )
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// One immutable replay bookmark.
#[derive(Debug, Clone, PartialEq)]
pub struct Bookmark {
    pub id: u32,
    pub tick: u64,
    pub label: String,
    pub digest: String,
}

impl Bookmark {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "tick": self.tick,
            "label": self.label,
            "digest": self.digest,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("bookmark needs an id"))?;
        let id = u32::try_from(id)
            .map_err(|_| KeystoneError::invalid("bookmark id is too large"))?;
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("bookmark needs a tick"))?;
        let label = value.get("label").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("bookmark needs a label"))?;
        let digest = value.get("digest").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("bookmark needs a digest"))?;
        Ok(Self { id, tick, label: label.to_string(), digest: digest.to_string() })
    }
}

/// Fixed-step replay bookmark tracker with replayable state.
pub struct BookmarkRuntime {
    settings: BookmarkSettings,
    bookmarks: Vec<Bookmark>,
    tick: u64,
    next_id: u32,
}

impl BookmarkRuntime {
    pub fn new(settings: BookmarkSettings) -> Self {
        Self { settings, bookmarks: Vec::new(), tick: 0, next_id: 0 }
    }

    pub fn settings(&self) -> &BookmarkSettings { &self.settings }

    pub fn bookmarks(&self) -> &[Bookmark] { &self.bookmarks }

    pub fn tick(&self) -> u64 { self.tick }

    /// Capture a bookmark at the current tick. Labels must be non-blank and
    /// within the configured length; digests must be non-blank.
    pub fn mark(&mut self, label: String, digest: String) -> Result<Bookmark> {
        if label.trim().is_empty() {
            return Err(KeystoneError::invalid("bookmark needs a non-blank label"));
        }
        if label.chars().count() > self.settings.max_label_len {
            return Err(KeystoneError::invalid("bookmark label exceeds capacity"));
        }
        if digest.trim().is_empty() {
            return Err(KeystoneError::invalid("bookmark needs a non-blank digest"));
        }
        if self.bookmarks.len() >= self.settings.max_bookmarks {
            return Err(KeystoneError::invalid("bookmark capacity reached"));
        }
        let bookmark = Bookmark {
            id: self.next_id,
            tick: self.tick,
            label,
            digest,
        };
        self.next_id = self.next_id.checked_add(1)
            .ok_or_else(|| KeystoneError::invalid("bookmark id overflow"))?;
        let position = self.bookmarks
            .binary_search_by_key(&(bookmark.tick, bookmark.id), |item| (item.tick, item.id))
            .unwrap_or_else(|position| position);
        self.bookmarks.insert(position, bookmark.clone());
        Ok(bookmark)
    }

    /// Remove a bookmark by id. Returns whether one was removed.
    pub fn remove(&mut self, id: u32) -> Result<bool> {
        if let Some(position) = self.bookmarks.iter().position(|bookmark| bookmark.id == id) {
            self.bookmarks.remove(position);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Return the tick a bookmark was captured at, or None if unknown.
    pub fn jump(&self, id: u32) -> Result<Option<u64>> {
        Ok(self.bookmarks.iter()
            .find(|bookmark| bookmark.id == id)
            .map(|bookmark| bookmark.tick))
    }

    /// Advance the replay clock by one tick.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("bookmark step must be positive and finite"));
        }
        self.tick = self.tick.checked_add(1)
            .ok_or_else(|| KeystoneError::invalid("bookmark tick overflow"))?;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "bookmarks": self.bookmarks.len(),
            "next_id": self.next_id,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "bookmarks": self.bookmarks.iter().map(Bookmark::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
            "next_id": self.next_id,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("bookmark state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported bookmark schema: {schema}")));
        }
        let settings = BookmarkSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("bookmark state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("bookmarks").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_bookmarks {
                return Err(KeystoneError::invalid("bookmark history exceeds capacity"));
            }
            let mut seen = std::collections::BTreeSet::new();
            let mut previous: Option<(u64, u32)> = None;
            for entry in entries {
                let bookmark = Bookmark::from_json(entry)?;
                if bookmark.label.trim().is_empty()
                    || bookmark.label.chars().count() > runtime.settings.max_label_len
                    || bookmark.digest.trim().is_empty() {
                    return Err(KeystoneError::invalid("bookmark has an invalid label or digest"));
                }
                if !seen.insert(bookmark.id) {
                    return Err(KeystoneError::invalid("bookmark ids must be unique"));
                }
                let key = (bookmark.tick, bookmark.id);
                if previous.is_some_and(|prior| key < prior) {
                    return Err(KeystoneError::invalid("bookmarks must be ordered by (tick, id)"));
                }
                previous = Some(key);
                runtime.bookmarks.push(bookmark);
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("bookmark state needs a tick"))?;
        runtime.next_id = value.get("next_id").and_then(Value::as_u64)
            .and_then(|raw| u32::try_from(raw).ok())
            .ok_or_else(|| KeystoneError::invalid("bookmark state needs a valid next_id"))?;
        if runtime.bookmarks.iter().any(|mark| mark.tick > runtime.tick || mark.id >= runtime.next_id) {
            return Err(KeystoneError::invalid("bookmark snapshot has inconsistent ids or ticks"));
        }
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(BookmarkSettings::new(0, 4).is_err());
        assert!(BookmarkSettings::new(4, 0).is_err());
        assert!(BookmarkSettings::new(1, 1).is_ok());
    }

    #[test]
    fn mark_is_ordered() {
        let mut runtime = BookmarkRuntime::new(BookmarkSettings::new(8, 16).unwrap());
        let first = runtime.mark("first".to_string(), "d1".to_string()).unwrap();
        let second = runtime.mark("second".to_string(), "d2".to_string()).unwrap();
        assert_eq!((first.id, second.id), (0, 1));
        runtime.step(1.0).unwrap();
        let third = runtime.mark("third".to_string(), "d3".to_string()).unwrap();
        assert_eq!(third.tick, 1);
        let ticks: Vec<u64> = runtime.bookmarks().iter().map(|item| item.tick).collect();
        assert_eq!(ticks, vec![0, 0, 1]);
        let ids: Vec<u32> = runtime.bookmarks().iter().map(|item| item.id).collect();
        assert_eq!(ids, vec![0, 1, 2]);
    }
}
