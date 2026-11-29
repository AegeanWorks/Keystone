//! Deterministic content-hash asset hot reload with dependency invalidation.

use crate::editor_widgets::{asset_cards, AssetCard, WidgetFrame};
use crate::error::{KeystoneError, Result};
use crate::hash::blake2b_128_hex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// One registered asset and its declared dependencies.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetRecord {
    pub path: String,
    pub kind: String,
    pub dependencies: Vec<String>,
    pub hash: String,
}

impl AssetRecord {
    pub fn report(&self) -> Value {
        json!({
            "path": self.path, "kind": self.kind, "dependencies": self.dependencies,
            "hash": self.hash,
        })
    }
}

/// One deterministic reload decision for an asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReloadEvent {
    pub path: String,
    pub reason: String,
    pub hash: String,
}

impl ReloadEvent {
    pub fn report(&self) -> Value {
        json!({"path": self.path, "reason": self.reason, "hash": self.hash})
    }
}

/// Result of one content-hash scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReloadTick {
    pub revision: u64,
    pub events: Vec<ReloadEvent>,
    pub refreshed: Vec<String>,
}

impl ReloadTick {
    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "revision": self.revision,
            "events": self.events.iter().map(|event| event.report()).collect::<Vec<_>>(),
            "refreshed": self.refreshed,
        })
    }
}

/// Content-hash watcher and asset-browser refresh source.
#[derive(Debug, Clone, PartialEq)]
pub struct HotReloadPipeline {
    assets: BTreeMap<String, AssetRecord>,
    observed: BTreeMap<String, String>,
    revision: u64,
    last: ReloadTick,
}

impl Default for HotReloadPipeline {
    fn default() -> Self {
        Self {
            assets: BTreeMap::new(), observed: BTreeMap::new(), revision: 0,
            last: ReloadTick { revision: 0, events: Vec::new(), refreshed: Vec::new() },
        }
    }
}

impl HotReloadPipeline {
    pub fn new() -> Self { Self::default() }

    /// Register an asset path with a kind and its declared dependencies.
    pub fn register(&mut self, path: &str, kind: &str, dependencies: &[&str]) -> Result<()> {
        if path.trim().is_empty() || kind.trim().is_empty() {
            return Err(KeystoneError::invalid("asset needs a path and kind"));
        }
        if self.assets.contains_key(path) {
            return Err(KeystoneError::invalid("asset path is already registered"));
        }
        let dependencies: Vec<String> = dependencies.iter()
            .map(|dependency| dependency.to_string()).collect();
        if dependencies.iter().any(|dependency| dependency.trim().is_empty()) {
            return Err(KeystoneError::invalid("asset dependency paths must be non-blank"));
        }
        self.assets.insert(path.to_string(), AssetRecord {
            path: path.to_string(), kind: kind.to_string(), dependencies, hash: String::new(),
        });
        Ok(())
    }

    pub fn asset(&self, path: &str) -> Option<&AssetRecord> { self.assets.get(path) }

    /// Compare supplied content bytes against observed hashes and invalidate dependents.
    pub fn scan(&mut self, contents: &BTreeMap<String, Vec<u8>>) -> Result<ReloadTick> {
        let mut current = BTreeMap::new();
        for (path, asset) in &self.assets {
            let hash = contents.get(path)
                .map(|bytes| blake2b_128_hex(bytes)).unwrap_or_default();
            current.insert(path.clone(), hash.clone());
            // Hash updates are derived from the supplied content, never from disk.
            let _ = asset;
        }
        let mut events = Vec::new();
        for (path, hash) in &current {
            let previous = self.observed.get(path).cloned().unwrap_or_default();
            if previous == *hash { continue; }
            let reason = if previous.is_empty() {
                "added"
            } else if hash.is_empty() {
                "removed"
            } else {
                "modified"
            };
            events.push(ReloadEvent {
                path: path.clone(), reason: reason.to_string(), hash: hash.clone(),
            });
        }

        let mut invalidated: BTreeSet<String> = BTreeSet::new();
        for event in &events {
            let mut queue = vec![event.path.clone()];
            while let Some(source) = queue.pop() {
                for (path, asset) in &self.assets {
                    if asset.dependencies.contains(&source)
                        && path != &event.path
                        && !invalidated.contains(path)
                    {
                        invalidated.insert(path.clone());
                        queue.push(path.clone());
                    }
                }
            }
        }
        for path in invalidated {
            if events.iter().any(|event| event.path == path) { continue; }
            events.push(ReloadEvent {
                hash: current.get(&path).cloned().unwrap_or_default(),
                path, reason: "invalidated".to_string(),
            });
        }
        events.sort_by(|left, right| left.path.cmp(&right.path));
        let refreshed = events.iter().map(|event| event.path.clone()).collect();
        self.revision += 1;
        self.observed = current;
        for event in &events {
            if let Some(asset) = self.assets.get_mut(&event.path) { asset.hash = event.hash.clone(); }
        }
        self.last = ReloadTick { revision: self.revision, events, refreshed };
        Ok(self.last.clone())
    }

    pub fn last_tick(&self) -> &ReloadTick { &self.last }

    /// Rebuild asset-browser cards from the registered assets.
    pub fn refresh_browser(&self, width: usize, height: usize) -> Result<Vec<AssetCard>> {
        let entries = self.assets.values()
            .map(|asset| (asset.path.clone(), asset.kind.clone()))
            .collect::<Vec<_>>();
        asset_cards(&entries, width, height)
    }

    /// Push refreshed cards into an editor widget frame.
    pub fn apply_to_browser(
        &self, frame: &mut WidgetFrame, width: usize, height: usize,
    ) -> Result<()> {
        frame.cards = self.refresh_browser(width, height)?;
        Ok(())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "revision": self.revision, "assets": self.assets.len(),
            "events": self.last.events.len(), "refreshed": self.last.refreshed,
            "assets_by_path": self.assets.values().map(|asset| asset.report()).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_pipeline_has_no_events() {
        let pipeline = HotReloadPipeline::new();
        assert_eq!(pipeline.report()["revision"], 0);
        assert!(pipeline.report()["assets_by_path"].as_array().unwrap().is_empty());
    }

    #[test]
    fn registering_blank_dependency_is_rejected() {
        let mut pipeline = HotReloadPipeline::new();
        assert!(pipeline.register("a", "texture", &[""]).is_err());
    }
}
