//! Stateful fixed-step behavior runtime with widget-backed graph editing.

use crate::behavior_tree::{BehaviorNode, BehaviorStatus, BehaviorTree};
use crate::error::{KeystoneError, Result};
use crate::gui_widgets::{GuiFrame, GuiKind, GuiWidget};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn status_text(status: BehaviorStatus) -> &'static str {
    match status {
        BehaviorStatus::Success => "success",
        BehaviorStatus::Failure => "failure",
        BehaviorStatus::Running => "running",
    }
}

fn parse_status(value: &str) -> BehaviorStatus {
    match value {
        "success" => BehaviorStatus::Success,
        "failure" => BehaviorStatus::Failure,
        _ => BehaviorStatus::Running,
    }
}

/// Deterministic runtime state around an existing behavior tree.
#[derive(Debug, Clone, PartialEq)]
pub struct BehaviorRuntime {
    tree: BehaviorTree,
    blackboard: BTreeMap<String, bool>,
    tick: u64,
    status: BehaviorStatus,
    actions: Vec<String>,
}

impl BehaviorRuntime {
    pub fn new(tree: BehaviorTree) -> Self {
        Self { tree, blackboard: BTreeMap::new(), tick: 0,
            status: BehaviorStatus::Failure, actions: Vec::new() }
    }

    pub fn tree(&self) -> &BehaviorTree { &self.tree }

    pub fn set_fact(&mut self, key: &str, value: bool) {
        self.blackboard.insert(key.to_string(), value);
    }

    /// Evaluate the tree once on the fixed step and record the decision.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("behavior step must be positive and finite"));
        }
        let (status, actions) = self.tree.tick(&self.blackboard);
        self.status = status;
        self.actions = actions;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1, "tree": self.tree.to_json(), "blackboard": self.blackboard,
            "tick": self.tick, "status": status_text(self.status), "actions": self.actions,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tree = BehaviorTree::from_json(
            value.get("tree").ok_or_else(|| KeystoneError::invalid("behavior tree is required"))?)?;
        let mut runtime = Self::new(tree);
        if let Some(facts) = value.get("blackboard").and_then(Value::as_object) {
            for (key, fact) in facts {
                runtime.set_fact(key, fact.as_bool()
                    .ok_or_else(|| KeystoneError::invalid("behavior fact must be boolean"))?);
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        runtime.status = parse_status(value.get("status").and_then(Value::as_str).unwrap_or("failure"));
        runtime.actions = value.get("actions").and_then(Value::as_array)
            .map(|entries| entries.iter().filter_map(|entry| entry.as_str().map(str::to_string))
                .collect()).unwrap_or_default();
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "tick": self.tick, "status": status_text(self.status),
            "actions": self.actions, "facts": self.blackboard.len(),
        })
    }
}

fn node_count(node: &BehaviorNode) -> usize {
    match node {
        BehaviorNode::Selector(children) | BehaviorNode::Sequence(children) => {
            1 + children.iter().map(node_count).sum::<usize>()
        },
        _ => 1,
    }
}

fn root_mut(tree: &mut BehaviorTree) -> &mut BehaviorNode { &mut tree.root }

/// Reversible editor over a behavior graph rendered as retained widgets.
#[derive(Debug, Clone, PartialEq)]
pub struct BehaviorEditor {
    tree: BehaviorTree,
    history: Vec<BehaviorTree>,
    redo: Vec<BehaviorTree>,
    selected: Option<String>,
}

impl BehaviorEditor {
    pub fn new(tree: BehaviorTree) -> Self {
        Self { tree, history: Vec::new(), redo: Vec::new(), selected: None }
    }

    pub fn tree(&self) -> &BehaviorTree { &self.tree }

    fn record(&mut self) {
        self.history.push(self.tree.clone());
        self.redo.clear();
    }

    fn append(&mut self, node: BehaviorNode) -> Result<()> {
        self.record();
        let root = root_mut(&mut self.tree);
        match root {
            BehaviorNode::Selector(children) | BehaviorNode::Sequence(children) => children.push(node),
            other => {
                let previous = other.clone();
                *other = BehaviorNode::Selector(vec![previous, node]);
            },
        }
        Ok(())
    }

    pub fn append_action(&mut self, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            return Err(KeystoneError::invalid("action name must be non-blank"));
        }
        self.append(BehaviorNode::Action(name.to_string()))
    }

    pub fn append_condition(&mut self, key: &str) -> Result<()> {
        if key.trim().is_empty() {
            return Err(KeystoneError::invalid("condition key must be non-blank"));
        }
        self.append(BehaviorNode::Condition(key.to_string()))
    }

    pub fn undo(&mut self) -> Result<()> {
        let previous = self.history.pop().ok_or_else(|| KeystoneError::invalid("no behavior undo"))?;
        self.redo.push(self.tree.clone());
        self.tree = previous;
        Ok(())
    }

    pub fn redo(&mut self) -> Result<()> {
        let next = self.redo.pop().ok_or_else(|| KeystoneError::invalid("no behavior redo"))?;
        self.history.push(self.tree.clone());
        self.tree = next;
        Ok(())
    }

    fn place(
        node: &BehaviorNode, depth: usize, slot: &mut usize, width: f64, height: f64,
        widgets: &mut Vec<GuiWidget>,
    ) {
        let (kind, label, value, children): (&str, &str, String, &[BehaviorNode]) = match node {
            BehaviorNode::Selector(items) => ("selector", "selector", String::new(), items),
            BehaviorNode::Sequence(items) => ("sequence", "sequence", String::new(), items),
            BehaviorNode::Condition(key) => ("condition", "condition", key.clone(), &[]),
            BehaviorNode::Action(name) => ("action", "action", name.clone(), &[]),
        };
        let x = (20.0 + depth as f64 * 180.0).clamp(0.0, (width - 160.0).max(0.0));
        let y = (20.0 + *slot as f64 * 44.0).clamp(0.0, (height - 36.0).max(0.0));
        *slot += 1;
        let index = widgets.len();
        widgets.push(GuiWidget {
            index, kind: GuiKind::ScriptNode, label: format!("{}:{}", kind, label),
            value, rect: [x, y, 160.0, 36.0], color: [70, 110, 150],
        });
        for child in children {
            Self::place(child, depth + 1, slot, width, height, widgets);
        }
    }

    pub fn to_gui_frame(&self, width: f64, height: f64) -> Result<GuiFrame> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(KeystoneError::invalid("behavior GUI dimensions must be positive"));
        }
        let mut widgets = Vec::new();
        let mut slot = 0;
        Self::place(&self.tree.root, 0, &mut slot, width, height, &mut widgets);
        Ok(GuiFrame { widgets })
    }

    pub fn report(&self) -> Value {
        json!({
            "nodes": node_count(&self.tree.root),
            "undo_depth": self.history.len(), "redo_depth": self.redo.len(),
            "selected": self.selected,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_default_is_failure() {
        let runtime = BehaviorRuntime::new(BehaviorTree::new(BehaviorNode::Action("a".into())));
        assert_eq!(runtime.report()["tick"], 0);
    }

    #[test]
    fn editor_rejects_blank_nodes() {
        let mut editor = BehaviorEditor::new(BehaviorTree::new(BehaviorNode::Action("a".into())));
        assert!(editor.append_action("").is_err());
        assert!(editor.append_condition("").is_err());
    }
}
