//! Data-driven behavior trees for gameplay, driven by JSON and ECS state.
//!
//! Evaluation is pure and deterministic: given the same blackboard it emits
//! the same actions in the same order, so replay hashes stay stable. No native
//! code execution is involved — this is a safe alternative to a script VM.

use crate::ecs::{CommandBuffer, System, World};
use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Result of ticking one behavior node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BehaviorStatus {
    Success,
    Failure,
    Running,
}

impl BehaviorStatus {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Success => "success", Self::Failure => "failure", Self::Running => "running" }
    }
}

/// A behavior tree node.
#[derive(Debug, Clone, PartialEq)]
pub enum BehaviorNode {
    /// Run children in order until one succeeds (or all fail).
    Selector(Vec<BehaviorNode>),
    /// Run children in order until one fails (or all succeed).
    Sequence(Vec<BehaviorNode>),
    /// Read a boolean from the blackboard.
    Condition(String),
    /// Emit a named action for the game to consume.
    Action(String),
}

impl BehaviorNode {
    pub fn to_json(&self) -> Value {
        match self {
            Self::Selector(children) => json!({
                "kind": "selector",
                "children": children.iter().map(|child| child.to_json()).collect::<Vec<_>>(),
            }),
            Self::Sequence(children) => json!({
                "kind": "sequence",
                "children": children.iter().map(|child| child.to_json()).collect::<Vec<_>>(),
            }),
            Self::Condition(key) => json!({"kind": "condition", "key": key}),
            Self::Action(name) => json!({"kind": "action", "name": name}),
        }
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let kind = value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("behavior node needs a kind"))?;
        match kind {
            "selector" | "sequence" => {
                let children = value.get("children").and_then(Value::as_array)
                    .ok_or_else(|| KeystoneError::invalid("behavior composite needs children"))?
                    .iter().map(Self::from_json).collect::<Result<Vec<_>>>()?;
                if kind == "selector" { Ok(Self::Selector(children)) } else { Ok(Self::Sequence(children)) }
            }
            "condition" => {
                let key = value.get("key").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("condition needs a key"))?;
                if key.trim().is_empty() { return Err(KeystoneError::invalid("condition key must be non-blank")); }
                Ok(Self::Condition(key.to_string()))
            }
            "action" => {
                let name = value.get("name").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("action needs a name"))?;
                if name.trim().is_empty() { return Err(KeystoneError::invalid("action name must be non-blank")); }
                Ok(Self::Action(name.to_string()))
            }
            other => Err(KeystoneError::invalid(format!("unknown behavior node kind: {other}"))),
        }
    }

    fn tick(&self, blackboard: &BTreeMap<String, bool>, emitted: &mut Vec<String>) -> BehaviorStatus {
        match self {
            Self::Selector(children) => {
                for child in children {
                    let status = child.tick(blackboard, emitted);
                    if status != BehaviorStatus::Failure { return status; }
                }
                BehaviorStatus::Failure
            }
            Self::Sequence(children) => {
                for child in children {
                    let status = child.tick(blackboard, emitted);
                    if status != BehaviorStatus::Success { return status; }
                }
                BehaviorStatus::Success
            }
            Self::Condition(key) => {
                if blackboard.get(key).copied().unwrap_or(false) { BehaviorStatus::Success } else { BehaviorStatus::Failure }
            }
            Self::Action(name) => {
                emitted.push(name.clone());
                BehaviorStatus::Success
            }
        }
    }
}

/// A reusable behavior tree document.
#[derive(Debug, Clone, PartialEq)]
pub struct BehaviorTree {
    pub root: BehaviorNode,
}

impl BehaviorTree {
    pub fn new(root: BehaviorNode) -> Self { Self { root } }

    pub fn from_json(value: &Value) -> Result<Self> {
        Ok(Self { root: BehaviorNode::from_json(value)? })
    }

    pub fn to_json(&self) -> Value { self.root.to_json() }

    /// Evaluate once, returning the status and the ordered actions emitted.
    pub fn tick(&self, blackboard: &BTreeMap<String, bool>) -> (BehaviorStatus, Vec<String>) {
        let mut emitted = Vec::new();
        let status = self.root.tick(blackboard, &mut emitted);
        (status, emitted)
    }

    /// Evaluate from named perception facts; conditions such as
    /// `visible:enemy` or `heard:enemy` are read directly by selectors.
    pub fn tick_blackboard(
        &self, board: &crate::perception::Blackboard,
    ) -> (BehaviorStatus, Vec<String>) {
        let mut facts = BTreeMap::new();
        for (key, value) in &board.facts { facts.insert(key.clone(), *value); }
        self.tick(&facts)
    }

    /// Sense-then-decide in one call for agents driven by a perception pass.
    pub fn tick_perception(
        &self, snapshot: &crate::perception::PerceptionSnapshot,
    ) -> (BehaviorStatus, Vec<String>) {
        self.tick_blackboard(&crate::perception::Blackboard::from_snapshot(snapshot))
    }
}

/// ECS component binding a tree to per-entity state.
#[derive(Debug, Clone, PartialEq)]
pub struct Behavior {
    pub tree: BehaviorTree,
    pub blackboard: BTreeMap<String, bool>,
}

/// Resource collecting actions emitted this frame, in entity order.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct BehaviorActions(pub Vec<String>);

impl BehaviorActions {
    pub fn to_json(&self) -> Value { json!({"actions": self.0}) }
}

/// ECS system ticking every behaving entity.
pub struct BehaviorSystem;

impl System for BehaviorSystem {
    fn name(&self) -> &'static str { "behavior" }

    fn run(&mut self, world: &mut World, _commands: &mut CommandBuffer) {
        if world.resource::<BehaviorActions>().is_none() {
            world.insert_resource(BehaviorActions::default());
        }
        let mut emitted = Vec::new();
        for (_, behavior) in world.query::<Behavior>() {
            let (_, mut actions) = behavior.tree.tick(&behavior.blackboard);
            emitted.append(&mut actions);
        }
        if let Some(resource) = world.resource_mut::<BehaviorActions>() { resource.0 = emitted; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::Schedule;

    fn cond(key: &str) -> BehaviorNode { BehaviorNode::Condition(key.to_string()) }
    fn action(name: &str) -> BehaviorNode { BehaviorNode::Action(name.to_string()) }

    #[test]
    fn selector_and_sequence_evaluate_in_order() {
        let tree = BehaviorTree::new(BehaviorNode::Selector(vec![
            cond("ready"), action("fallback"),
        ]));
        let mut board = BTreeMap::new();
        assert_eq!(tree.tick(&board), (BehaviorStatus::Success, vec!["fallback".to_string()]));
        board.insert("ready".to_string(), true);
        assert_eq!(tree.tick(&board), (BehaviorStatus::Success, Vec::<String>::new()));

        let sequence = BehaviorTree::new(BehaviorNode::Sequence(vec![
            cond("ready"), action("fire"),
        ]));
        assert_eq!(sequence.tick(&board), (BehaviorStatus::Success, vec!["fire".to_string()]));
        board.insert("ready".to_string(), false);
        assert_eq!(sequence.tick(&board).0, BehaviorStatus::Failure);
    }

    #[test]
    fn json_round_trip_and_validation() {
        let tree = BehaviorTree::new(BehaviorNode::Selector(vec![
            BehaviorNode::Sequence(vec![cond("alert"), action("flee")]),
            action("patrol"),
        ]));
        let encoded = tree.to_json();
        assert_eq!(BehaviorTree::from_json(&encoded).unwrap(), tree);
        assert!(BehaviorNode::from_json(&json!({"kind": "unknown"})).is_err());
        assert!(BehaviorNode::from_json(&json!({"kind": "action", "name": ""})).is_err());
    }

    #[test]
    fn system_emits_actions_in_entity_order() {
        let mut world = World::new();
        let first = world.spawn_with(Behavior {
            tree: BehaviorTree::new(action("first")),
            blackboard: BTreeMap::new(),
        });
        let second = world.spawn_with(Behavior {
            tree: BehaviorTree::new(action("second")),
            blackboard: BTreeMap::new(),
        });
        assert!(first < second);
        let mut schedule = Schedule::new();
        schedule.add(BehaviorSystem);
        schedule.run(&mut world);
        assert_eq!(world.resource::<BehaviorActions>().unwrap().0,
                   vec!["first".to_string(), "second".to_string()]);
    }
}
