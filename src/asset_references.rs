//! Deterministic reverse-asset-reference graph.
//!
//! A forward dependency map, its reverse (referrer) index, and a bounded dirty
//! queue. Reachability, orphan analysis and delete plans are pure queries
//! computed on demand, so two runtimes fed the same events always agree.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

fn non_blank(value: &str, label: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(KeystoneError::invalid(format!("{} must not be blank", label)));
    }
    Ok(())
}

/// Configuration for a reference runtime. Roots are the live entry points
/// used by orphan and delete-plan analysis; max_depth bounds the BFS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceSettings {
    pub max_depth: usize,
    pub roots: Vec<String>,
    pub include_scene_refs: bool,
}

impl ReferenceSettings {
    pub fn new(max_depth: usize, roots: Vec<String>, include_scene_refs: bool) -> Result<Self> {
        if !(1..=64).contains(&max_depth) {
            return Err(KeystoneError::invalid("max_depth must be in 1..=64"));
        }
        if roots.is_empty() {
            return Err(KeystoneError::invalid("at least one root asset is required"));
        }
        for root in &roots {
            non_blank(root, "root asset id")?;
        }
        Ok(Self { max_depth, roots, include_scene_refs })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "max_depth": self.max_depth,
            "roots": self.roots,
            "include_scene_refs": self.include_scene_refs,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let raw_depth = value.get("max_depth").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("max_depth must be an integer"))?;
        let max_depth = usize::try_from(raw_depth)
            .map_err(|_| KeystoneError::invalid("max_depth is out of range"))?;
        let roots = value.get("roots").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("roots must be an array"))?
            .iter()
            .map(|entry| entry.as_str()
                .map(str::to_string)
                .ok_or_else(|| KeystoneError::invalid("root ids must be strings")))
            .collect::<Result<Vec<_>>>()?;
        let include_scene_refs = value.get("include_scene_refs")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Self::new(max_depth, roots, include_scene_refs)
    }

    pub fn report(&self) -> Value {
        json!({
            "max_depth": self.max_depth,
            "roots": self.roots,
            "assets": self.roots.len(),
        })
    }
}

/// Fixed-step owner of the forward/reverse reference index.
pub struct ReferenceRuntime {
    settings: ReferenceSettings,
    forward: BTreeMap<String, BTreeSet<String>>,
    reverse: BTreeMap<String, BTreeSet<String>>,
    dirty: VecDeque<String>,
    tick: u64,
    revision: u64,
}

impl ReferenceRuntime {
    pub fn new(settings: ReferenceSettings) -> Self {
        Self {
            settings,
            forward: BTreeMap::new(),
            reverse: BTreeMap::new(),
            dirty: VecDeque::new(),
            tick: 0,
            revision: 0,
        }
    }

    pub fn settings(&self) -> &ReferenceSettings { &self.settings }
    pub fn dirty_len(&self) -> usize { self.dirty.len() }
    pub fn revision(&self) -> u64 { self.revision }

    /// Register (or replace) an asset and its direct dependencies.
    pub fn register(&mut self, id: String, deps: Vec<String>) -> Result<()> {
        non_blank(&id, "asset id")?;
        for dep in &deps {
            non_blank(dep, "dependency id")?;
            if dep == &id {
                return Err(KeystoneError::invalid("an asset cannot depend on itself"));
            }
        }
        // Re-registration detaches previous edges so the index stays a transpose.
        if let Some(previous) = self.forward.remove(&id) {
            for dep in previous {
                if let Some(referrers) = self.reverse.get_mut(&dep) {
                    referrers.remove(&id);
                    if referrers.is_empty() {
                        self.reverse.remove(&dep);
                    }
                }
            }
        }
        let sorted: BTreeSet<String> = deps.into_iter().collect();
        for dep in &sorted {
            self.reverse.entry(dep.clone()).or_default().insert(id.clone());
        }
        self.forward.insert(id.clone(), sorted);
        if !self.dirty.contains(&id) {
            self.dirty.push_back(id);
        }
        Ok(())
    }

    /// Remove an asset, all of its edges and every reference to it.
    pub fn unregister(&mut self, id: &str) -> Result<()> {
        if let Some(deps) = self.forward.remove(id) {
            for dep in deps {
                if let Some(referrers) = self.reverse.get_mut(&dep) {
                    referrers.remove(id);
                    if referrers.is_empty() {
                        self.reverse.remove(&dep);
                    }
                }
            }
        }
        for referrers in self.reverse.values_mut() {
            referrers.remove(id);
        }
        self.reverse.remove(id);
        self.reverse.retain(|_, referrers| !referrers.is_empty());
        Ok(())
    }

    /// Drain up to eight dirty ids FIFO. Queries remain on-demand.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("dt must be positive and finite"));
        }
        let had_dirty = !self.dirty.is_empty();
        for _ in 0..8 {
            if self.dirty.pop_front().is_none() { break; }
        }
        if had_dirty && self.dirty.is_empty() {
            self.revision += 1;
        }
        self.tick += 1;
        Ok(self.report())
    }

    /// Sorted direct referrers of an id.
    pub fn find_references(&self, id: &str) -> Vec<String> {
        self.reverse.get(id)
            .map(|referrers| referrers.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Root-reachable ids, capped at max_depth BFS layers.
    fn reachable_from_roots(&self) -> BTreeSet<String> {
        let mut reachable = BTreeSet::new();
        let mut queue: VecDeque<(String, usize)> = self.settings.roots.iter()
            .cloned()
            .map(|root| (root, 0usize))
            .collect();
        while let Some((node, depth)) = queue.pop_front() {
            if !reachable.insert(node.clone()) { continue; }
            if depth >= self.settings.max_depth { continue; }
            if let Some(deps) = self.forward.get(&node) {
                for dep in deps {
                    if !reachable.contains(dep) {
                        queue.push_back((dep.clone(), depth + 1));
                    }
                }
            }
        }
        reachable
    }

    /// Registered ids that no root can reach within max_depth.
    pub fn orphans(&self) -> Vec<String> {
        let reachable = self.reachable_from_roots();
        self.forward.keys()
            .filter(|id| !reachable.contains(*id))
            .cloned()
            .collect()
    }

    /// Deletion verdict: reachable blockers forbid deletion; affected lists
    /// every transitive dependent discovered through reverse edges.
    pub fn delete_plan(&self, id: &str) -> Value {
        let blockers = self.find_references(id);
        let reachable = self.reachable_from_roots();
        let deletable = !blockers.iter().any(|blocker| reachable.contains(blocker));

        let mut affected = BTreeSet::new();
        let mut queue: VecDeque<String> = VecDeque::new();
        queue.push_back(id.to_string());
        while let Some(node) = queue.pop_front() {
            if !affected.insert(node.clone()) { continue; }
            if let Some(referrers) = self.reverse.get(&node) {
                for referrer in referrers {
                    if !affected.contains(referrer) {
                        queue.push_back(referrer.clone());
                    }
                }
            }
        }
        affected.remove(id);
        json!({
            "deletable": deletable,
            "blockers": blockers,
            "affected": affected.into_iter().collect::<Vec<_>>(),
        })
    }

    pub fn report(&self) -> Value {
        let edges: usize = self.forward.values().map(BTreeSet::len).sum();
        json!({
            "schema": 1,
            "tick": self.tick,
            "revision": self.revision,
            "assets": self.forward.len(),
            "edges": edges,
            "roots": self.settings.roots,
            "dirty": self.dirty.len(),
            "orphans": self.orphans(),
        })
    }

    pub fn to_json(&self) -> Value {
        let forward: BTreeMap<String, Value> = self.forward.iter()
            .map(|(id, deps)| (id.clone(), json!(deps.iter().collect::<Vec<_>>())))
            .collect();
        let reverse: BTreeMap<String, Value> = self.reverse.iter()
            .map(|(dep, referrers)| (dep.clone(), json!(referrers.iter().collect::<Vec<_>>())))
            .collect();
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "forward": forward,
            "reverse": reverse,
            "dirty": self.dirty.iter().collect::<Vec<_>>(),
            "tick": self.tick,
            "revision": self.revision,
        })
    }

    /// Restore both maps verbatim from JSON; the serialized reverse index is
    /// trusted rather than recomputed from forward edges.
    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = ReferenceSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("runtime needs settings"))?
        )?;
        let decode_map = |key: &str| -> Result<BTreeMap<String, BTreeSet<String>>> {
            let object = value.get(key).and_then(Value::as_object)
                .ok_or_else(|| KeystoneError::invalid(format!("{} must be an object", key)))?;
            let mut map = BTreeMap::new();
            for (name, entries) in object {
                let list = entries.as_array()
                    .ok_or_else(|| KeystoneError::invalid(format!("{} entries must be arrays", key)))?;
                let mut set = BTreeSet::new();
                for entry in list {
                    let id = entry.as_str()
                        .ok_or_else(|| KeystoneError::invalid("reference ids must be strings"))?;
                    set.insert(id.to_string());
                }
                map.insert(name.clone(), set);
            }
            Ok(map)
        };
        let forward = decode_map("forward")?;
        let reverse = decode_map("reverse")?;
        let dirty: VecDeque<String> = value.get("dirty").and_then(Value::as_array)
            .map(|entries| entries.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect())
            .unwrap_or_else(VecDeque::new);
        let tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        let revision = value.get("revision").and_then(Value::as_u64).unwrap_or(0);
        Ok(Self { settings, forward, reverse, dirty, tick, revision })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_depth() {
        assert!(ReferenceSettings::new(0, vec!["root".to_string()], true).is_err());
        assert!(ReferenceSettings::new(65, vec!["root".to_string()], true).is_err());
        assert!(ReferenceSettings::new(16, vec!["  ".to_string()], true).is_err());
        assert!(ReferenceSettings::new(16, Vec::new(), true).is_err());
    }

    #[test]
    fn reverse_is_transpose() {
        let settings = ReferenceSettings::new(16, vec!["root".to_string()], true).unwrap();
        let mut runtime = ReferenceRuntime::new(settings);
        runtime.register("root".to_string(), vec!["a".to_string(), "b".to_string()]).unwrap();
        runtime.register("a".to_string(), vec!["c".to_string()]).unwrap();
        runtime.register("b".to_string(), vec!["c".to_string()]).unwrap();
        runtime.register("c".to_string(), Vec::new()).unwrap();
        assert_eq!(runtime.find_references("c"), vec!["a".to_string(), "b".to_string()]);
        assert_eq!(runtime.find_references("a"), vec!["root".to_string()]);
        assert_eq!(runtime.find_references("root"), Vec::<String>::new());
    }
}
