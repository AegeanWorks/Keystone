//! Deterministic scene streaming / level-of-detail policy.
//!
//! A pure-Rust decision layer: it selects a detail level from camera distance
//! (with hysteresis to avoid thrashing) and caps resident high-detail entries
//! with a budget that evicts the farthest first. No GPU or asset-format changes.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// One detail level, active from `distance` (metres) outward.
#[derive(Debug, Clone, PartialEq)]
pub struct LodLevel {
    pub name: String,
    pub distance: f64,
    pub triangles: usize,
}

impl LodLevel {
    pub fn new(name: &str, distance: f64, triangles: usize) -> Result<Self> {
        if name.trim().is_empty() { return Err(KeystoneError::invalid("LOD name must be non-blank")); }
        if !distance.is_finite() || distance < 0.0 {
            return Err(KeystoneError::invalid("LOD distance must be finite and non-negative"));
        }
        if triangles == 0 { return Err(KeystoneError::invalid("LOD triangle count must be positive")); }
        Ok(Self { name: name.to_string(), distance, triangles })
    }
}

/// An object with several detail levels. `select` is stateful: hysteresis is
/// applied relative to the previously selected level.
#[derive(Debug, Clone, PartialEq)]
pub struct LodGroup {
    pub id: String,
    pub position: Vec3,
    pub levels: Vec<LodLevel>,
    current: usize,
}

impl LodGroup {
    pub fn new(id: &str, position: Vec3, levels: Vec<LodLevel>) -> Result<Self> {
        if id.trim().is_empty() { return Err(KeystoneError::invalid("LOD group id must be non-blank")); }
        if levels.is_empty() { return Err(KeystoneError::invalid("LOD group needs at least one level")); }
        for pair in levels.windows(2) {
            if pair[0].distance >= pair[1].distance {
                return Err(KeystoneError::invalid("LOD distances must be strictly increasing"));
            }
        }
        Ok(Self { id: id.to_string(), position, levels, current: 0 })
    }

    pub fn set_position(&mut self, position: Vec3) { self.position = position; }

    /// Select a level using a hysteresis fraction around each boundary.
    pub fn select(&mut self, hysteresis: f64) -> LodLevel {
        if !hysteresis.is_finite() || hysteresis < 0.0 || hysteresis >= 1.0 { return self.levels[self.current].clone(); }
        let distance = self.position.length();
        let mut desired = 0;
        for (index, level) in self.levels.iter().enumerate() {
            if distance >= level.distance { desired = index; }
        }
        if desired > self.current {
            let boundary = self.levels[desired].distance * (1.0 + hysteresis);
            if distance < boundary { desired = self.current; }
        } else if desired < self.current {
            let boundary = self.levels[self.current].distance * (1.0 - hysteresis);
            if distance >= boundary { desired = self.current; }
        }
        self.current = desired;
        self.levels[desired].clone()
    }
}

/// Normalized screen-space error; larger values need coarser geometry.
pub fn select_screen_error_level(
    distance: f64, object_size: f64, screen_height: f64, pixel_error: f64,
) -> f64 {
    if distance <= 0.0 || object_size <= 0.0 || screen_height <= 0.0 || pixel_error <= 0.0 {
        return f64::INFINITY;
    }
    distance * pixel_error / (object_size * screen_height)
}

/// Maximum number of simultaneously resident entries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamBudget {
    pub max_resident: usize,
}

impl StreamBudget {
    pub fn new(max_resident: usize) -> Result<Self> {
        if max_resident == 0 { return Err(KeystoneError::invalid("stream budget must be positive")); }
        Ok(Self { max_resident })
    }
}

/// A resident detail entry after budget resolution.
#[derive(Debug, Clone, PartialEq)]
pub struct Resident {
    pub group_id: String,
    pub level: String,
    pub distance: f64,
    pub triangles: usize,
}

impl Resident {
    pub fn to_json(&self) -> Value {
        json!({
            "group": self.group_id, "level": self.level,
            "distance": self.distance, "triangles": self.triangles,
        })
    }
}

/// Streaming decisions for one frame, accumulated with `submit` and resolved
/// deterministically by distance (nearest entries survive the budget).
#[derive(Debug, Clone)]
pub struct StreamingState {
    budget: StreamBudget,
    pending: Vec<Resident>,
}

impl StreamingState {
    pub fn new(budget: StreamBudget) -> Self { Self { budget, pending: Vec::new() } }

    pub fn submit(&mut self, group: &LodGroup) {
        let mut copy = group.clone();
        let level = copy.select(0.05);
        self.pending.push(Resident {
            group_id: copy.id.clone(),
            level: level.name,
            distance: copy.position.length(),
            triangles: level.triangles,
        });
    }

    /// Resolve the budget. Ties are broken by group id for stable output.
    pub fn resolve(&self) -> Vec<Resident> {
        let mut ordered = self.pending.clone();
        ordered.sort_by(|a, b| {
            a.distance.total_cmp(&b.distance)
                .then_with(|| a.group_id.cmp(&b.group_id))
        });
        ordered.truncate(self.budget.max_resident);
        ordered
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "max_resident": self.budget.max_resident,
            "pending": self.pending.len(),
            "resident": self.resolve().iter().map(Resident::to_json).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_and_budget_validation() {
        assert!(LodLevel::new("ok", 0.0, 10).is_ok());
        assert!(LodLevel::new("", 0.0, 10).is_err());
        assert!(StreamBudget::new(1).is_ok());
        assert!(StreamBudget::new(0).is_err());
        assert!(LodGroup::new("x", Vec3::ZERO, vec![]).is_err());
    }
}
