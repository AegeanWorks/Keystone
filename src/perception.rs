//! Deterministic sight and hearing perception feeding a named blackboard.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::navmesh::NavMesh;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const EPS: f64 = 1e-9;

/// A listener with a forward-facing sight cone and an omnidirectional ear.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Observer {
    pub position: Vec3,
    pub forward: Vec3,
    pub sight_range: f64,
    pub sight_half_angle: f64,
    pub hearing_range: f64,
}

impl Observer {
    pub fn new(
        position: Vec3, forward: Vec3, sight_range: f64, sight_half_angle: f64, hearing_range: f64,
    ) -> Result<Self> {
        position.require_finite("observer position")?;
        forward.require_finite("observer forward")?;
        if forward.length_squared() < EPS { return Err(KeystoneError::invalid("observer forward must be non-zero")); }
        if !sight_range.is_finite() || sight_range < 0.0 || !hearing_range.is_finite() || hearing_range < 0.0 {
            return Err(KeystoneError::invalid("perception ranges must be non-negative and finite"));
        }
        if !sight_half_angle.is_finite() || !(0.0..=std::f64::consts::PI).contains(&sight_half_angle) {
            return Err(KeystoneError::invalid("sight half-angle must be within [0, PI]"));
        }
        Ok(Self { position, forward, sight_range, sight_half_angle, hearing_range })
    }
}

/// A named target with an optional emitted noise radius.
#[derive(Debug, Clone, PartialEq)]
pub struct Observed {
    pub id: String,
    pub position: Vec3,
    pub noise: f64,
}

impl Observed {
    pub fn new(id: &str, position: Vec3, noise: f64) -> Result<Self> {
        if id.trim().is_empty() { return Err(KeystoneError::invalid("observed id must be non-blank")); }
        position.require_finite("observed position")?;
        if !noise.is_finite() || noise < 0.0 {
            return Err(KeystoneError::invalid("observed noise must be non-negative and finite"));
        }
        Ok(Self { id: id.to_string(), position, noise })
    }
}

/// The ordered, comparable result of one perception pass.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PerceptionSnapshot {
    pub visible: BTreeSet<String>,
    pub heard: BTreeSet<String>,
    pub distances: BTreeMap<String, f64>,
}

impl PerceptionSnapshot {
    pub fn report(&self) -> Value {
        json!({
            "visible": self.visible.iter().collect::<Vec<_>>(),
            "heard": self.heard.iter().collect::<Vec<_>>(),
            "distances": self.distances,
        })
    }
}

/// Sense every target. A navmesh, when supplied, gates sight by polygon LOS;
/// without one the observer stands in open terrain. Hearing ignores occlusion.
pub fn observe(
    observer: &Observer, targets: &[Observed], mesh: Option<&NavMesh>,
) -> Result<PerceptionSnapshot> {
    let mut snapshot = PerceptionSnapshot::default();
    let forward = observer.forward.normalized();
    let cone_cosine = observer.sight_half_angle.cos();
    for target in targets {
        let offset = target.position - observer.position;
        let distance = offset.length();
        let rounded = (distance * 1e6).round() / 1e6;
        let in_range = distance <= observer.sight_range;
        let in_cone = distance <= EPS || forward.dot(offset.normalized()) >= cone_cosine;
        let unobstructed = match mesh {
            Some(mesh) => mesh.line_of_sight(observer.position, target.position),
            None => true,
        };
        if in_range && in_cone && unobstructed {
            snapshot.visible.insert(target.id.clone());
        }
        if distance <= observer.hearing_range + target.noise {
            snapshot.heard.insert(target.id.clone());
        }
        snapshot.distances.insert(target.id.clone(), rounded);
    }
    Ok(snapshot)
}

/// Named facts consumed by behavior-tree conditions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Blackboard {
    pub facts: BTreeMap<String, bool>,
    pub distances: BTreeMap<String, f64>,
}

impl Blackboard {
    pub fn from_snapshot(snapshot: &PerceptionSnapshot) -> Self {
        let mut facts = BTreeMap::new();
        for id in &snapshot.visible { facts.insert(format!("visible:{id}"), true); }
        for id in &snapshot.heard { facts.insert(format!("heard:{id}"), true); }
        facts.insert("enemy_visible".to_string(), !snapshot.visible.is_empty());
        facts.insert("enemy_heard".to_string(), !snapshot.heard.is_empty());
        Self { facts, distances: snapshot.distances.clone() }
    }

    pub fn report(&self) -> Value {
        json!({"facts": self.facts, "distances": self.distances})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blackboard_names_are_stable() {
        let mut snapshot = PerceptionSnapshot::default();
        snapshot.visible.insert("enemy".to_string());
        let board = Blackboard::from_snapshot(&snapshot);
        assert!(board.facts["visible:enemy"]);
        assert!(board.facts["enemy_visible"]);
        assert!(!board.facts["enemy_heard"]);
    }
}
