//! Deterministic skill tree with parent-gated spending and refunds.
//!
//! Nodes, ranks and settings are plain JSON values, so the same event stream
//! replays identically across runs. A skill can only be ranked once its parent
//! is fully ranked and a ranked skill with ranked children cannot be refunded.
//! The module is pure in-memory state: it owns its node and rank maps and has
//! no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// One authored skill in the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillNode {
    pub id: u32,
    pub name: String,
    pub parent: Option<u32>,
    pub cost: u32,
    pub max_rank: u32,
}

impl SkillNode {
    fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(KeystoneError::invalid("skill node needs a non-blank name"));
        }
        if self.cost == 0 || self.max_rank == 0 {
            return Err(KeystoneError::invalid(
                "skill node needs a positive cost and max_rank"));
        }
        Ok(())
    }

    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "parent": self.parent,
            "cost": self.cost,
            "max_rank": self.max_rank,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("skill node needs an id"))?;
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("skill node needs a name"))?;
        let cost = value.get("cost").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("skill node needs a cost"))?;
        let max_rank = value.get("max_rank").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("skill node needs a max_rank"))?;
        if id > u32::MAX as u64 || cost > u32::MAX as u64 || max_rank > u32::MAX as u64 {
            return Err(KeystoneError::invalid("skill node id, cost and max_rank must fit a u32"));
        }
        let parent = match value.get("parent") {
            None | Some(Value::Null) => None,
            Some(entry) => {
                let parent = entry.as_u64()
                    .ok_or_else(|| KeystoneError::invalid("skill node parent must be an id"))?;
                if parent > u32::MAX as u64 {
                    return Err(KeystoneError::invalid("skill node parent must fit a u32"));
                }
                Some(parent as u32)
            }
        };
        let node = Self {
            id: id as u32,
            name: name.to_string(),
            parent,
            cost: cost as u32,
            max_rank: max_rank as u32,
        };
        node.validate()?;
        Ok(node)
    }
}

/// Validated limits used at construction time.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillSettings {
    pub max_nodes: usize,
    pub max_points: u32,
}

impl SkillSettings {
    pub fn new(max_nodes: usize, max_points: u32) -> Result<Self> {
        if max_nodes == 0 || max_points == 0 {
            return Err(KeystoneError::invalid(
                "skill tree needs non-zero max_nodes and max_points"));
        }
        Ok(Self { max_nodes, max_points })
    }

    pub fn to_json(&self) -> Value {
        json!({ "max_nodes": self.max_nodes, "max_points": self.max_points })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_nodes = value.get("max_nodes").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("skill settings need max_nodes"))?;
        let max_points = value.get("max_points").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("skill settings need max_points"))?;
        if max_nodes > usize::MAX as u64 || max_points > u32::MAX as u64 {
            return Err(KeystoneError::invalid("skill settings exceed their field range"));
        }
        Self::new(max_nodes as usize, max_points as u32)
    }

    pub fn report(&self) -> Value {
        json!({ "max_nodes": self.max_nodes, "max_points": self.max_points })
    }
}

/// Fixed-capacity skill tree. Nodes and ranks are keyed by node id and stored
/// in BTreeMap, so JSON snapshots are byte-for-byte stable.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillRuntime {
    settings: SkillSettings,
    nodes: BTreeMap<u32, SkillNode>,
    ranks: BTreeMap<u32, u32>,
    points: u32,
    tick: u64,
}

impl SkillRuntime {
    pub fn new(settings: SkillSettings) -> Self {
        let points = settings.max_points;
        Self {
            settings,
            nodes: BTreeMap::new(),
            ranks: BTreeMap::new(),
            points,
            tick: 0,
        }
    }

    pub fn settings(&self) -> &SkillSettings { &self.settings }
    pub fn nodes(&self) -> &BTreeMap<u32, SkillNode> { &self.nodes }
    pub fn ranks(&self) -> &BTreeMap<u32, u32> { &self.ranks }
    pub fn points(&self) -> u32 { self.points }

    /// Register a validated node. Its parent, if any, must already exist.
    pub fn add_node(&mut self, node: SkillNode) -> Result<()> {
        node.validate()?;
        if self.nodes.contains_key(&node.id) {
            return Err(KeystoneError::invalid(format!("skill {} is already defined", node.id)));
        }
        if let Some(parent) = node.parent {
            if !self.nodes.contains_key(&parent) {
                return Err(KeystoneError::invalid(format!(
                    "skill {} parent {} is not defined", node.id, parent)));
            }
        }
        if self.nodes.len() >= self.settings.max_nodes {
            return Err(KeystoneError::state("skill tree node capacity reached"));
        }
        self.nodes.insert(node.id, node);
        Ok(())
    }

    /// Spend one rank on a known skill. Returns false when the skill is
    /// locked behind an unranked parent, already at max rank or unaffordable.
    pub fn spend(&mut self, id: u32) -> Result<bool> {
        let node = self.nodes.get(&id)
            .ok_or_else(|| KeystoneError::invalid(format!("skill {id} is not defined")))?
            .clone();
        if let Some(parent) = node.parent {
            let parent_node = self.nodes.get(&parent)
                .ok_or_else(|| KeystoneError::state(format!("skill {id} has an unknown parent")))?;
            let parent_rank = self.ranks.get(&parent).copied().unwrap_or(0);
            if parent_rank < parent_node.max_rank {
                return Ok(false);
            }
        }
        let rank = self.ranks.get(&id).copied().unwrap_or(0);
        if rank >= node.max_rank || self.points < node.cost {
            return Ok(false);
        }
        self.points -= node.cost;
        self.ranks.insert(id, rank + 1);
        Ok(true)
    }

    /// Remove one rank from a known skill. A ranked child blocks the refund.
    pub fn refund(&mut self, id: u32) -> Result<bool> {
        let node = self.nodes.get(&id)
            .ok_or_else(|| KeystoneError::invalid(format!("skill {id} is not defined")))?;
        let rank = self.ranks.get(&id).copied().unwrap_or(0);
        if rank == 0 {
            return Ok(false);
        }
        if self.nodes.values().any(|child| {
            child.parent == Some(id) && self.ranks.get(&child.id).copied().unwrap_or(0) > 0
        }) {
            return Ok(false);
        }
        let cost = node.cost;
        self.points += cost;
        if rank == 1 {
            self.ranks.remove(&id);
        } else {
            self.ranks.insert(id, rank - 1);
        }
        Ok(true)
    }

    /// Advance one deterministic tick. Elapsed time is validated but does not
    /// affect ranks; callers drive spending explicitly through spend or refund.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("step needs a finite, positive dt"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "nodes": self.nodes.len(),
            "points": self.points,
            "spent": self.settings.max_points.saturating_sub(self.points),
            "ranked": self.ranks.values().filter(|&&rank| rank > 0).count(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "nodes": self.nodes.values().map(SkillNode::to_json).collect::<Vec<_>>(),
            "ranks": self.ranks.iter()
                .map(|(id, rank)| json!({ "id": id, "rank": rank }))
                .collect::<Vec<_>>(),
            "points": self.points,
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim after validating its schema and contents.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("skill snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported skill tree schema"));
        }
        let settings = SkillSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("skill snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);

        let nodes = value.get("nodes").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("skill nodes must be an array"))?;
        if nodes.len() > runtime.settings.max_nodes {
            return Err(KeystoneError::state("skill snapshot exceeds node capacity"));
        }
        for entry in nodes {
            let node = SkillNode::from_json(entry)?;
            if runtime.nodes.contains_key(&node.id) {
                return Err(KeystoneError::invalid(format!("skill {} is already defined", node.id)));
            }
            runtime.nodes.insert(node.id, node);
        }
        for node in runtime.nodes.values() {
            if let Some(parent) = node.parent {
                if !runtime.nodes.contains_key(&parent) {
                    return Err(KeystoneError::invalid(format!(
                        "skill {} parent {} is not defined", node.id, parent)));
                }
            }
        }

        let ranks = value.get("ranks").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("skill ranks must be an array"))?;
        for entry in ranks {
            let id = entry.get("id").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("skill rank needs an id"))?;
            let rank = entry.get("rank").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("skill rank needs a rank"))?;
            if id > u32::MAX as u64 || rank == 0 || rank > u32::MAX as u64 {
                return Err(KeystoneError::invalid("skill rank has invalid fields"));
            }
            let id = id as u32;
            let node = runtime.nodes.get(&id)
                .ok_or_else(|| KeystoneError::invalid(format!("ranked skill {id} is not defined")))?;
            if rank > node.max_rank as u64 {
                return Err(KeystoneError::invalid(format!("ranked skill {id} exceeds max_rank")));
            }
            if runtime.ranks.contains_key(&id) {
                return Err(KeystoneError::invalid(format!("duplicate skill rank for {id}")));
            }
            runtime.ranks.insert(id, rank as u32);
        }
        for (&id, &rank) in runtime.ranks.clone().iter() {
            if let Some(parent) = runtime.nodes[&id].parent {
                let parent_max = runtime.nodes[&parent].max_rank as u64;
                if runtime.ranks.get(&parent).copied().unwrap_or(0) as u64 != parent_max {
                    return Err(KeystoneError::invalid(format!(
                        "ranked skill {id} has an unranked parent {parent}")));
                }
            }
            if rank == 0 { return Err(KeystoneError::invalid("zero rank in snapshot")); }
        }

        let points = value.get("points").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("skill snapshot needs points"))?;
        if points > runtime.settings.max_points as u64 {
            return Err(KeystoneError::invalid("skill points exceed max_points"));
        }
        runtime.points = points as u32;
        let spent: u64 = runtime.ranks.iter()
            .map(|(&id, &rank)| runtime.nodes[&id].cost as u64 * rank as u64)
            .sum();
        if spent + runtime.points as u64 != runtime.settings.max_points as u64 {
            return Err(KeystoneError::invalid("skill snapshot violates the point invariant"));
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("skill snapshot needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(SkillSettings::new(0, 8).is_err());
        assert!(SkillSettings::new(8, 0).is_err());
        let settings = SkillSettings::new(8, 8).unwrap();
        assert_eq!(settings.report()["max_nodes"], 8);
        assert_eq!(SkillSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn spend_requires_parent() {
        let mut runtime = SkillRuntime::new(SkillSettings::new(4, 10).unwrap());
        runtime.add_node(SkillNode {
            id: 1, name: "root".to_string(), parent: None, cost: 2, max_rank: 1,
        }).unwrap();
        runtime.add_node(SkillNode {
            id: 2, name: "child".to_string(), parent: Some(1), cost: 3, max_rank: 1,
        }).unwrap();
        assert!(!runtime.spend(2).unwrap());
        assert!(runtime.spend(1).unwrap());
        assert!(runtime.spend(2).unwrap());
        assert_eq!(runtime.points(), 5);
    }
}
