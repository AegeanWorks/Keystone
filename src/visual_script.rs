//! Deterministic visual-scripting graphs, fixed-step interpreter and editor.

use crate::editor_interaction::{PointerEvent, PointerPhase};
use crate::error::{KeystoneError, Result};
use crate::gui_widgets::{GuiFrame, GuiKind, GuiWidget};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};

/// A serializable value carried along script edges.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptValue {
    Bool(bool),
    Number(f64),
    Text(String),
}

impl ScriptValue {
    pub fn as_bool(&self) -> bool {
        match self { Self::Bool(value) => *value, Self::Number(value) => *value != 0.0,
            Self::Text(value) => value == "true" }
    }

    pub fn as_f64(&self) -> f64 {
        match self { Self::Bool(value) => if *value { 1.0 } else { 0.0 },
            Self::Number(value) => *value, Self::Text(value) => value.parse().unwrap_or(0.0) }
    }

    pub fn to_json(&self) -> Value {
        match self { Self::Bool(value) => json!(value), Self::Number(value) => json!(value),
            Self::Text(value) => json!(value) }
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        match value {
            Value::Bool(flag) => Ok(Self::Bool(*flag)),
            Value::Number(number) => number.as_f64().map(Self::Number)
                .ok_or_else(|| KeystoneError::invalid("script number is not finite")),
            Value::String(text) => Ok(Self::Text(text.clone())),
            _ => Err(KeystoneError::invalid("script value must be bool, number or text")),
        }
    }
}

/// Executable node roles in a visual-script graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptNodeKind {
    Input, Const, Add, Multiply, Compare, Branch, Delay, Output,
}

impl ScriptNodeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Input => "input", Self::Const => "const", Self::Add => "add",
            Self::Multiply => "multiply", Self::Compare => "compare",
            Self::Branch => "branch", Self::Delay => "delay", Self::Output => "output",
        }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "input" => Ok(Self::Input), "const" => Ok(Self::Const), "add" => Ok(Self::Add),
            "multiply" => Ok(Self::Multiply), "compare" => Ok(Self::Compare),
            "branch" => Ok(Self::Branch), "delay" => Ok(Self::Delay),
            "output" => Ok(Self::Output),
            other => Err(KeystoneError::invalid(format!("unknown script node kind: {other}"))),
        }
    }
}

/// One script node with a stable id, canvas position and string properties.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptNode {
    pub id: String,
    pub kind: ScriptNodeKind,
    pub position: [f64; 2],
    pub properties: BTreeMap<String, String>,
}

impl ScriptNode {
    pub fn new(id: &str, kind: ScriptNodeKind, position: [f64; 2]) -> Result<Self> {
        if id.trim().is_empty() || position.iter().any(|value| !value.is_finite()) {
            return Err(KeystoneError::invalid("script node needs an id and finite position"));
        }
        Ok(Self { id: id.to_string(), kind, position, properties: BTreeMap::new() })
    }

    pub fn report(&self) -> Value {
        json!({"id": self.id, "kind": self.kind.as_str(), "position": self.position,
            "properties": self.properties})
    }
}

/// A typed dataflow connection between two script nodes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ScriptEdge {
    pub from: String,
    pub to: String,
    pub slot: String,
}

/// Serializable visual-script graph with stable node and edge ordering.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptGraph {
    pub nodes: BTreeMap<String, ScriptNode>,
    pub edges: Vec<ScriptEdge>,
}

impl Default for ScriptGraph {
    fn default() -> Self { Self { nodes: BTreeMap::new(), edges: Vec::new() } }
}

impl ScriptGraph {
    pub fn new() -> Self { Self::default() }

    pub fn add_node(&mut self, node: ScriptNode) -> Result<()> {
        if self.nodes.contains_key(&node.id) {
            return Err(KeystoneError::invalid("script node id already exists"));
        }
        self.nodes.insert(node.id.clone(), node);
        Ok(())
    }

    pub fn remove_node(&mut self, id: &str) -> Result<()> {
        if self.nodes.remove(id).is_none() {
            return Err(KeystoneError::invalid("script node does not exist"));
        }
        self.edges.retain(|edge| edge.from != id && edge.to != id);
        Ok(())
    }

    pub fn connect(&mut self, from: &str, to: &str, slot: &str) -> Result<()> {
        if !self.nodes.contains_key(from) || !self.nodes.contains_key(to) || slot.trim().is_empty() {
            return Err(KeystoneError::invalid("script edge needs valid nodes and slot"));
        }
        let edge = ScriptEdge { from: from.to_string(), to: to.to_string(), slot: slot.to_string() };
        if !self.edges.contains(&edge) { self.edges.push(edge); }
        Ok(())
    }

    /// Deterministic topological execution order; rejects cycles.
    pub fn validate(&self) -> Result<Vec<String>> {
        let mut indegree: BTreeMap<&str, usize> = self.nodes.keys().map(|id| (id.as_str(), 0)).collect();
        let mut outgoing: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for edge in &self.edges {
            if !self.nodes.contains_key(&edge.from) || !self.nodes.contains_key(&edge.to) {
                return Err(KeystoneError::invalid("script edge references a missing node"));
            }
            *indegree.get_mut(edge.to.as_str()).unwrap() += 1;
            outgoing.entry(edge.from.as_str()).or_default().push(edge.to.as_str());
        }
        let mut ready: VecDeque<String> = indegree.iter()
            .filter(|(_, count)| **count == 0).map(|(id, _)| id.to_string()).collect();
        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(id) = ready.pop_front() {
            if let Some(targets) = outgoing.get(id.as_str()) {
                for target in targets {
                    let count = indegree.get_mut(target).unwrap();
                    *count -= 1;
                    if *count == 0 { ready.push_back(target.to_string()); }
                }
            }
            order.push(id);
        }
        if order.len() != self.nodes.len() {
            return Err(KeystoneError::invalid("script graph contains a cycle"));
        }
        Ok(order)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "nodes": self.nodes.values().map(|node| node.report()).collect::<Vec<_>>(),
            "edges": self.edges.iter().map(|edge| json!({
                "from": edge.from, "to": edge.to, "slot": edge.slot,
            })).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let nodes = value.get("nodes").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("script graph nodes must be an array"))?;
        let edges = value.get("edges").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("script graph edges must be an array"))?;
        let mut graph = Self::new();
        for entry in nodes {
            let id = entry.get("id").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("script node needs a string id"))?;
            let kind = ScriptNodeKind::from_str(entry.get("kind").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("script node needs a kind"))?)?;
            let position = entry.get("position").and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("script node needs a position"))?;
            if position.len() != 2 { return Err(KeystoneError::invalid("script position needs two axes")); }
            let x = position[0].as_f64().ok_or_else(|| KeystoneError::invalid("bad script position"))?;
            let y = position[1].as_f64().ok_or_else(|| KeystoneError::invalid("bad script position"))?;
            let mut node = ScriptNode::new(id, kind, [x, y])?;
            if let Some(properties) = entry.get("properties").and_then(Value::as_object) {
                for (key, property) in properties {
                    let text = property.as_str()
                        .ok_or_else(|| KeystoneError::invalid("script property must be text"))?;
                    node.properties.insert(key.clone(), text.to_string());
                }
            }
            graph.add_node(node)?;
        }
        for entry in edges {
            let from = entry.get("from").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("script edge needs a source"))?;
            let to = entry.get("to").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("script edge needs a target"))?;
            let slot = entry.get("slot").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("script edge needs a slot"))?;
            graph.connect(from, to, slot)?;
        }
        Ok(graph)
    }

    pub fn report(&self) -> Value {
        json!({"nodes": self.nodes.len(), "edges": self.edges.len(),
            "node_ids": self.nodes.keys().collect::<Vec<_>>()})
    }
}

/// Fixed-step interpreter state; graph sources are never mutated.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptRuntime {
    graph: ScriptGraph,
    blackboard: BTreeMap<String, ScriptValue>,
    latched: BTreeMap<String, ScriptValue>,
    tick: u64,
    trace: Vec<String>,
}

impl ScriptRuntime {
    pub fn new(graph: ScriptGraph) -> Self {
        Self { graph, blackboard: BTreeMap::new(), latched: BTreeMap::new(), tick: 0,
            trace: Vec::new() }
    }

    pub fn set(&mut self, name: &str, value: ScriptValue) {
        self.blackboard.insert(name.to_string(), value);
    }

    fn input(&self, values: &BTreeMap<String, ScriptValue>, id: &str, slot: &str) -> ScriptValue {
        self.graph.edges.iter()
            .find(|edge| edge.to == id && edge.slot == slot)
            .and_then(|edge| values.get(&edge.from).cloned())
            .unwrap_or(ScriptValue::Number(0.0))
    }

    /// Execute exactly one deterministic fixed step.
    pub fn step(&mut self) -> Result<Value> {
        let order = self.graph.validate()?;
        let mut values: BTreeMap<String, ScriptValue> = BTreeMap::new();
        let mut next_latches: BTreeMap<String, ScriptValue> = BTreeMap::new();
        let mut trace = Vec::with_capacity(order.len());
        for id in order {
            let node = &self.graph.nodes[&id];
            let value = match node.kind {
                ScriptNodeKind::Input => self.blackboard.get(
                    node.properties.get("name").map(String::as_str).unwrap_or(""))
                    .cloned().unwrap_or(ScriptValue::Number(0.0)),
                ScriptNodeKind::Const => {
                    let text = node.properties.get("value").map(String::as_str).unwrap_or("0");
                    match text {
                        "true" => ScriptValue::Bool(true), "false" => ScriptValue::Bool(false),
                        other => ScriptValue::Number(other.parse().unwrap_or(0.0)),
                    }
                },
                ScriptNodeKind::Add => ScriptValue::Number(
                    self.input(&values, &id, "a").as_f64() + self.input(&values, &id, "b").as_f64()),
                ScriptNodeKind::Multiply => ScriptValue::Number(
                    self.input(&values, &id, "a").as_f64() * self.input(&values, &id, "b").as_f64()),
                ScriptNodeKind::Compare => ScriptValue::Bool(
                    self.input(&values, &id, "a").as_f64() > self.input(&values, &id, "b").as_f64()),
                ScriptNodeKind::Branch => {
                    let condition = self.input(&values, &id, "condition").as_bool();
                    let slot = if condition { "true" } else { "false" };
                    self.input(&values, &id, slot)
                },
                ScriptNodeKind::Delay => {
                    let incoming = self.input(&values, &id, "value");
                    next_latches.insert(id.clone(), incoming);
                    self.latched.get(&id).cloned().unwrap_or(ScriptValue::Number(0.0))
                },
                ScriptNodeKind::Output => {
                    let incoming = self.input(&values, &id, "value");
                    let name = node.properties.get("name").map(String::as_str).unwrap_or("out");
                    self.blackboard.insert(name.to_string(), incoming.clone());
                    incoming
                },
            };
            trace.push(format!("{}={:?}", id, value));
            values.insert(id, value);
        }
        self.latched = next_latches;
        self.tick += 1;
        self.trace = trace;
        Ok(self.report())
    }

    pub fn trace(&self) -> Value { json!(self.trace) }

    pub fn report(&self) -> Value {
        let blackboard: BTreeMap<String, Value> = self.blackboard.iter()
            .map(|(name, value)| (name.clone(), value.to_json())).collect();
        json!({
            "schema": 1, "tick": self.tick, "nodes": self.graph.nodes.len(),
            "edges": self.graph.edges.len(), "blackboard": blackboard, "trace": self.trace,
        })
    }
}

/// Editor state around a script graph with reversible mutations.
#[derive(Debug, Clone, PartialEq)]
pub struct VisualScriptEditor {
    graph: ScriptGraph,
    history: Vec<ScriptGraph>,
    redo: Vec<ScriptGraph>,
    selected: Option<String>,
    link_from: Option<String>,
}

impl VisualScriptEditor {
    pub fn new(graph: ScriptGraph) -> Self {
        Self { graph, history: Vec::new(), redo: Vec::new(), selected: None, link_from: None }
    }

    pub fn graph(&self) -> &ScriptGraph { &self.graph }

    fn record(&mut self) {
        self.history.push(self.graph.clone());
        self.redo.clear();
    }

    pub fn add_node(&mut self, id: &str, kind: ScriptNodeKind, position: [f64; 2]) -> Result<()> {
        self.record();
        let result = self.graph.add_node(ScriptNode::new(id, kind, position)?);
        if result.is_err() { self.undo_state_only(); }
        result
    }

    pub fn remove_node(&mut self, id: &str) -> Result<()> {
        self.record();
        let result = self.graph.remove_node(id);
        if result.is_err() { self.undo_state_only(); }
        result
    }

    pub fn connect(&mut self, from: &str, to: &str, slot: &str) -> Result<()> {
        self.record();
        let result = self.graph.connect(from, to, slot);
        if result.is_err() { self.undo_state_only(); }
        result
    }

    pub fn move_node(&mut self, id: &str, position: [f64; 2]) -> Result<()> {
        self.record();
        let node = self.graph.nodes.get_mut(id)
            .ok_or_else(|| KeystoneError::invalid("script node does not exist"))?;
        if position.iter().any(|value| !value.is_finite()) {
            self.undo_state_only();
            return Err(KeystoneError::invalid("script position must be finite"));
        }
        node.position = position;
        Ok(())
    }

    pub fn set_property(&mut self, id: &str, key: &str, value: &str) -> Result<()> {
        self.record();
        let node = self.graph.nodes.get_mut(id)
            .ok_or_else(|| KeystoneError::invalid("script node does not exist"))?;
        node.properties.insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn undo_state_only(&mut self) {
        if let Some(previous) = self.history.pop() { self.graph = previous; }
        self.redo.clear();
    }

    fn node_at(&self, x: f64, y: f64) -> Option<String> {
        self.graph.nodes.values()
            .filter(|node| (node.position[0] - x).abs() <= 80.0 && (node.position[1] - y).abs() <= 24.0)
            .max_by(|a, b| a.id.cmp(&b.id))
            .map(|node| node.id.clone())
    }

    pub fn pointer(&mut self, event: &PointerEvent) -> Result<Value> {
        match event.phase {
            PointerPhase::Down => {
                self.selected = self.node_at(event.x, event.y);
                self.link_from = self.selected.clone();
            },
            PointerPhase::Move => {},
            PointerPhase::Up => {
                if let Some(from) = self.link_from.take() {
                    if let Some(to) = self.node_at(event.x, event.y) {
                        self.connect(&from, &to, "value")?;
                    }
                }
            },
        }
        Ok(self.report())
    }

    pub fn undo(&mut self) -> Result<()> {
        let previous = self.history.pop().ok_or_else(|| KeystoneError::invalid("no script undo"))?;
        self.redo.push(self.graph.clone());
        self.graph = previous;
        Ok(())
    }

    pub fn redo(&mut self) -> Result<()> {
        let next = self.redo.pop().ok_or_else(|| KeystoneError::invalid("no script redo"))?;
        self.history.push(self.graph.clone());
        self.graph = next;
        Ok(())
    }

    /// Convert the editable graph into drawable widgets for the GUI overlay.
    pub fn to_gui_frame(&self, width: f64, height: f64) -> Result<GuiFrame> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(KeystoneError::invalid("script GUI dimensions must be positive"));
        }
        let mut widgets = Vec::new();
        for node in self.graph.nodes.values() {
            let x = node.position[0].clamp(0.0, (width - 150.0).max(0.0));
            let y = node.position[1].clamp(0.0, (height - 40.0).max(0.0));
            let color = if self.selected.as_deref() == Some(node.id.as_str()) { [220, 180, 70] }
                else { [60, 100, 160] };
            let index = widgets.len();
            widgets.push(GuiWidget { index, kind: GuiKind::ScriptNode, label: node.id.clone(),
                value: node.kind.as_str().to_string(), rect: [x, y, 150.0, 40.0], color });
        }
        for edge in &self.graph.edges {
            let (Some(from), Some(to)) = (self.graph.nodes.get(&edge.from),
                self.graph.nodes.get(&edge.to)) else { continue; };
            let x1 = from.position[0].clamp(0.0, width);
            let y1 = (from.position[1] + 20.0).clamp(0.0, height);
            let x2 = to.position[0].clamp(0.0, width);
            let y2 = (to.position[1] + 20.0).clamp(0.0, height);
            let index = widgets.len();
            widgets.push(GuiWidget { index, kind: GuiKind::ScriptLink,
                label: format!("{}->{}", edge.from, edge.to), value: edge.slot.clone(),
                rect: [x1.min(x2), y1.min(y2), (x2 - x1).abs().max(2.0), (y2 - y1).abs().max(2.0)],
                color: [80, 140, 100] });
        }
        Ok(GuiFrame { widgets })
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "nodes": self.graph.nodes.len(), "edges": self.graph.edges.len(),
            "selected": self.selected, "link_from": self.link_from,
            "undo_depth": self.history.len(), "redo_depth": self.redo.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_graph_has_no_execution_order() {
        assert!(ScriptGraph::new().validate().unwrap().is_empty());
    }

    #[test]
    fn script_value_json_round_trips() {
        assert_eq!(ScriptValue::from_json(&json!(true)).unwrap(), ScriptValue::Bool(true));
        assert_eq!(ScriptValue::from_json(&json!(2.5)).unwrap(), ScriptValue::Number(2.5));
        assert!(ScriptValue::from_json(&json!([])).is_err());
    }
}
