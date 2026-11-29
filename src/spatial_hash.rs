//! Deterministic, CPU-only 2D spatial hash grid with replayable state.
//!
//! Every bucket is keyed by an integer cell coordinate and keeps its ids in
//! ascending order, so insertion order never changes queries or snapshots.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Largest coordinate magnitude accepted before cell computation.
const COORD_LIMIT: f64 = 1e12;

/// One point stored in the grid.
#[derive(Debug, Clone, PartialEq)]
pub struct SpatialEntry {
    pub id: u64,
    pub x: f64,
    pub y: f64,
}

impl SpatialEntry {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "x": self.x, "y": self.y})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("spatial entry needs id"))?;
        let x = value.get("x").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("spatial entry needs x"))?;
        let y = value.get("y").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("spatial entry needs y"))?;
        Ok(Self { id, x, y })
    }
}

/// Validated, serializable grid settings.
#[derive(Debug, Clone, PartialEq)]
pub struct SpatialSettings {
    pub cell_size: f64,
    pub max_entries: usize,
    pub max_results: usize,
}

impl SpatialSettings {
    pub fn new(cell_size: f64, max_entries: usize, max_results: usize) -> Result<Self> {
        if !cell_size.is_finite() || cell_size <= 0.0 {
            return Err(KeystoneError::invalid("cell_size must be positive and finite"));
        }
        if max_entries == 0 || max_results == 0 {
            return Err(KeystoneError::invalid("spatial capacities must be positive"));
        }
        Ok(Self { cell_size, max_entries, max_results })
    }

    pub fn to_json(&self) -> Value {
        json!({"cell_size": self.cell_size, "max_entries": self.max_entries,
            "max_results": self.max_results})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("cell_size").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("max_entries").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("max_results").and_then(Value::as_u64).unwrap_or(0) as usize,
        )
    }

    pub fn report(&self) -> Value {
        json!({"cell_size": self.cell_size, "max_entries": self.max_entries})
    }
}

/// Fixed-capacity spatial hash with deterministic bucket contents and queries.
pub struct SpatialRuntime {
    settings: SpatialSettings,
    entries: BTreeMap<u64, SpatialEntry>,
    buckets: BTreeMap<(i64, i64), Vec<u64>>,
    tick: u64,
}

impl SpatialRuntime {
    pub fn new(settings: SpatialSettings) -> Result<Self> {
        Ok(Self {
            settings,
            entries: BTreeMap::new(),
            buckets: BTreeMap::new(),
            tick: 0,
        })
    }

    pub fn settings(&self) -> &SpatialSettings { &self.settings }
    pub fn entries(&self) -> &BTreeMap<u64, SpatialEntry> { &self.entries }
    pub fn buckets(&self) -> &BTreeMap<(i64, i64), Vec<u64>> { &self.buckets }
    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }

    /// Cell coordinates for a point; extreme coordinates are clamped first so
    /// the floating-point to integer conversion cannot overflow.
    fn cell(&self, x: f64, y: f64) -> (i64, i64) {
        let cell_size = self.settings.cell_size;
        let cx = (x.clamp(-COORD_LIMIT, COORD_LIMIT) / cell_size).floor() as i64;
        let cy = (y.clamp(-COORD_LIMIT, COORD_LIMIT) / cell_size).floor() as i64;
        (cx, cy)
    }

    pub fn insert(&mut self, entry: SpatialEntry) -> Result<()> {
        if !entry.x.is_finite() || !entry.y.is_finite() {
            return Err(KeystoneError::invalid("spatial entry coordinates must be finite"));
        }
        if self.entries.contains_key(&entry.id) {
            return Err(KeystoneError::invalid(format!("duplicate spatial id {}", entry.id)));
        }
        if self.entries.len() >= self.settings.max_entries {
            return Err(KeystoneError::state("spatial grid is at capacity"));
        }
        let cell = self.cell(entry.x, entry.y);
        {
            let ids = self.buckets.entry(cell).or_default();
            match ids.binary_search(&entry.id) {
                Ok(_) => return Err(KeystoneError::state("duplicate spatial id in bucket")),
                Err(at) => ids.insert(at, entry.id),
            }
        }
        self.entries.insert(entry.id, entry);
        Ok(())
    }

    pub fn remove(&mut self, id: u64) -> Result<bool> {
        let Some(entry) = self.entries.remove(&id) else { return Ok(false); };
        let cell = self.cell(entry.x, entry.y);
        let empty = if let Some(ids) = self.buckets.get_mut(&cell) {
            ids.retain(|&member| member != id);
            ids.is_empty()
        } else {
            false
        };
        if empty {
            self.buckets.remove(&cell);
        }
        Ok(true)
    }

    /// Ids within the radius, ordered by id and capped by max_results.
    pub fn query(&self, x: f64, y: f64, radius: f64) -> Result<Vec<u64>> {
        if !x.is_finite() || !y.is_finite() || !radius.is_finite() || radius < 0.0 {
            return Err(KeystoneError::invalid(
                "query point and radius must be finite and non-negative"));
        }
        let (cx, cy) = self.cell(x, y);
        let reach = (radius / self.settings.cell_size).ceil() as i64;
        let radius_sq = radius * radius;
        let mut found = Vec::new();
        for dx in -reach..=reach {
            for dy in -reach..=reach {
                let cell = (cx.saturating_add(dx), cy.saturating_add(dy));
                let Some(ids) = self.buckets.get(&cell) else { continue; };
                for &id in ids {
                    let entry = &self.entries[&id];
                    let ox = entry.x - x;
                    let oy = entry.y - y;
                    if ox * ox + oy * oy <= radius_sq {
                        found.push(id);
                    }
                }
            }
        }
        found.sort_unstable();
        found.truncate(self.settings.max_results);
        Ok(found)
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("dt must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "entries": self.entries.len(),
            "buckets": self.buckets.len(), "cells": self.buckets.len()})
    }

    pub fn to_json(&self) -> Value {
        let entries = self.entries.values()
            .map(SpatialEntry::to_json)
            .collect::<Vec<_>>();
        json!({"schema": 1, "settings": self.settings.to_json(),
            "entries": entries, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = SpatialSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("spatial settings required"))?
        )?;
        let mut runtime = Self::new(settings)?;
        if let Some(entries) = value.get("entries").and_then(Value::as_array) {
            for item in entries {
                runtime.insert(SpatialEntry::from_json(item)?)?;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_cell() {
        assert!(SpatialSettings::new(0.0, 8, 4).is_err());
        assert!(SpatialSettings::new(-1.0, 8, 4).is_err());
        assert!(SpatialSettings::new(f64::NAN, 8, 4).is_err());
        assert!(SpatialSettings::new(f64::INFINITY, 8, 4).is_err());
        assert!(SpatialSettings::new(1.0, 0, 4).is_err());
        assert!(SpatialSettings::new(1.0, 8, 0).is_err());
        assert_eq!(SpatialSettings::new(1.0, 8, 4).unwrap().report()["cell_size"], 1.0);
    }

    #[test]
    fn query_is_local() {
        let mut grid = SpatialRuntime::new(SpatialSettings::new(1.0, 16, 8).unwrap()).unwrap();
        grid.insert(SpatialEntry { id: 3, x: 0.5, y: 0.5 }).unwrap();
        grid.insert(SpatialEntry { id: 1, x: 0.1, y: -0.2 }).unwrap();
        grid.insert(SpatialEntry { id: 9, x: 50.0, y: 50.0 }).unwrap();
        assert_eq!(grid.query(0.0, 0.0, 1.0).unwrap(), vec![1, 3]);
        assert_eq!(grid.query(50.0, 50.0, 0.25).unwrap(), vec![9]);
        assert!(grid.query(0.0, 0.0, -1.0).is_err());
        assert!(grid.query(f64::NAN, 0.0, 1.0).is_err());
        assert_eq!(grid.buckets()[&(0, 0)], vec![3]);
        assert!(grid.remove(1).unwrap());
        assert!(!grid.remove(1).unwrap());
        assert_eq!(grid.query(0.0, 0.0, 1.0).unwrap(), vec![3]);
    }
}
