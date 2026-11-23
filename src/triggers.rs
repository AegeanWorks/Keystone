//! Game-agnostic trigger volumes with enter/exit tracking.
//! Port of `keystone.triggers`.

use crate::error::{KeystoneError, Result};
use crate::physics::{aabb_overlap, AABB};
use std::collections::BTreeSet;

/// A named AABB that reports when a body enters or leaves it.
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerVolume {
    pub name: String,
    pub box_: AABB,
}

impl TriggerVolume {
    pub fn new(name: impl Into<String>, box_: AABB) -> Result<Self> {
        let name = name.into();
        if name.is_empty() {
            return Err(KeystoneError::invalid("trigger name must be a non-empty string"));
        }
        Ok(Self { name, box_ })
    }

    pub fn contains(&self, body: AABB) -> bool {
        aabb_overlap(self.box_, body)
    }
}

/// The enter, exit and active sets for one tracker update.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TriggerEvents {
    pub entered: Vec<String>,
    pub exited: Vec<String>,
    pub active: BTreeSet<String>,
}

/// Remember active trigger names across updates.
#[derive(Debug, Clone, Default)]
pub struct TriggerTracker {
    pub active: BTreeSet<String>,
}

impl TriggerTracker {
    pub fn new() -> Self { Self::default() }

    pub fn update(&mut self, body: AABB, volumes: &[TriggerVolume]) -> TriggerEvents {
        let current: BTreeSet<String> = volumes.iter()
            .filter(|volume| volume.contains(body))
            .map(|volume| volume.name.clone())
            .collect();
        let names: Vec<String> = current.iter().cloned().collect();
        let diff = crate::edge_state_cores::triggers::diff(&self.active, &names);
        self.active = current;
        TriggerEvents { entered: diff.entered, exited: diff.exited, active: self.active.clone() }
    }

    pub fn reset(&mut self) { self.active.clear(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math3d::Vec3;

    fn volume(name: &str, x: f64) -> TriggerVolume {
        TriggerVolume::new(name, AABB::new(Vec3::new(x, 0.0, 0.0), Vec3::ONE).unwrap()).unwrap()
    }

    #[test]
    fn enter_exit_events_are_sorted_and_stable() {
        let volumes = [volume("b", 0.0), volume("a", 0.0), volume("far", 20.0)];
        let mut tracker = TriggerTracker::new();
        let body = AABB::new(Vec3::ZERO, Vec3::new(0.1, 0.1, 0.1)).unwrap();
        let first = tracker.update(body, &volumes);
        assert_eq!(first.entered, vec!["a", "b"]);
        assert!(first.exited.is_empty());
        assert_eq!(first.active.len(), 2);

        let away = AABB::new(Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.1, 0.1, 0.1)).unwrap();
        let second = tracker.update(away, &volumes);
        assert!(second.entered.is_empty());
        assert_eq!(second.exited, vec!["a", "b"]);
        tracker.reset();
        assert!(tracker.active.is_empty());
    }

    #[test]
    fn validation() {
        assert!(TriggerVolume::new("", AABB::new(Vec3::ZERO, Vec3::ONE).unwrap()).is_err());
    }
}
