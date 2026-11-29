//! Deterministic animation state-machine controllers with fixed-step evaluation.

use crate::animation::AnimationClip;
use crate::animation_state::{AnimationState, AnimationStateMachine, AnimationTransition, Parameter};
use crate::editor_interaction::{PointerEvent, PointerPhase};
use crate::error::{KeystoneError, Result};
use crate::gui_widgets::{GuiFrame, GuiKind, GuiWidget};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn parameter_json(parameter: &Parameter) -> Value {
    match parameter {
        Parameter::Float(value) => json!(value),
        Parameter::Bool(value) => json!(value),
    }
}

fn parameter_from_json(value: &Value) -> Result<Parameter> {
    match value {
        Value::Bool(flag) => Ok(Parameter::Bool(*flag)),
        Value::Number(number) => number.as_f64().map(Parameter::Float)
            .ok_or_else(|| KeystoneError::invalid("animation parameter must be finite")),
        _ => Err(KeystoneError::invalid("animation parameter must be bool or number")),
    }
}

/// An editable state node carrying an existing animation clip.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimStateNode {
    pub name: String,
    pub clip: AnimationClip,
    pub position: [f64; 2],
    pub speed: f64,
    pub loop_enabled: bool,
}

impl AnimStateNode {
    pub fn new(name: &str, clip: AnimationClip, position: [f64; 2]) -> Result<Self> {
        if name.trim().is_empty() || position.iter().any(|value| !value.is_finite()) {
            return Err(KeystoneError::invalid("animation state needs a name and finite position"));
        }
        Ok(Self { name: name.to_string(), clip, position, speed: 1.0, loop_enabled: true })
    }

    pub fn report(&self) -> Value {
        json!({
            "name": self.name, "clip": self.clip.to_json(), "position": self.position,
            "speed": self.speed, "loop": self.loop_enabled,
        })
    }
}

/// A guarded transition between two states in the controller graph.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimTransitionEdge {
    pub source: String,
    pub target: String,
    pub parameter: String,
    pub operator: String,
    pub value: f64,
    pub duration: f64,
}

impl AnimTransitionEdge {
    pub fn new(
        source: &str, target: &str, parameter: &str, operator: &str, value: f64, duration: f64,
    ) -> Result<Self> {
        let validated = AnimationTransition::new(source, target, parameter, operator, value, duration)?;
        Ok(Self {
            source: validated.source, target: validated.target,
            parameter: validated.parameter, operator: validated.operator,
            value: validated.value, duration: validated.duration,
        })
    }

    pub fn report(&self) -> Value {
        json!({
            "source": self.source, "target": self.target, "parameter": self.parameter,
            "operator": self.operator, "value": self.value, "duration": self.duration,
        })
    }
}

/// Serializable animation controller graph reusable by the runtime and editor.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimControllerGraph {
    pub states: BTreeMap<String, AnimStateNode>,
    pub transitions: Vec<AnimTransitionEdge>,
    pub parameters: BTreeMap<String, Parameter>,
    pub initial: String,
}

impl Default for AnimControllerGraph {
    fn default() -> Self {
        let mut states = BTreeMap::new();
        let idle = AnimStateNode::new("idle", AnimationClip::empty("idle").expect("default clip is valid"), [10.0, 10.0])
            .expect("default idle state is valid");
        states.insert(idle.name.clone(), idle);
        Self { states, transitions: Vec::new(), parameters: BTreeMap::new(),
            initial: "idle".to_string() }
    }
}

impl AnimControllerGraph {
    pub fn new() -> Self { Self::default() }

    pub fn add_state(&mut self, node: AnimStateNode) -> Result<()> {
        if self.states.contains_key(&node.name) {
            return Err(KeystoneError::invalid("animation state name already exists"));
        }
        self.states.insert(node.name.clone(), node);
        Ok(())
    }

    pub fn remove_state(&mut self, name: &str) -> Result<()> {
        if self.states.len() <= 1 { return Err(KeystoneError::invalid("controller needs one state")); }
        if self.states.remove(name).is_none() {
            return Err(KeystoneError::invalid("animation state does not exist"));
        }
        self.transitions.retain(|edge| edge.source != name && edge.target != name);
        if self.initial == name {
            self.initial = self.states.keys().next().unwrap().clone();
        }
        Ok(())
    }

    pub fn add_transition(&mut self, edge: AnimTransitionEdge) -> Result<()> {
        if !self.states.contains_key(&edge.source) || !self.states.contains_key(&edge.target) {
            return Err(KeystoneError::invalid("transition endpoints must be states"));
        }
        if !self.transitions.contains(&edge) { self.transitions.push(edge); }
        Ok(())
    }

    pub fn set_parameter(&mut self, key: &str, parameter: Parameter) {
        self.parameters.insert(key.to_string(), parameter);
    }

    pub fn build_machine(&self) -> Result<AnimationStateMachine> {
        if !self.states.contains_key(&self.initial) {
            return Err(KeystoneError::invalid("initial animation state is missing"));
        }
        let states = self.states.values().map(|node| {
            let mut state = AnimationState::new(&node.name, node.clip.clone())?;
            state.speed = node.speed;
            state.loop_enabled = node.loop_enabled;
            Ok(state)
        }).collect::<Result<Vec<_>>>()?;
        let transitions = self.transitions.iter().map(|edge| {
            AnimationTransition::new(&edge.source, &edge.target, &edge.parameter,
                &edge.operator, edge.value, edge.duration)
        }).collect::<Result<Vec<_>>>()?;
        AnimationStateMachine::new(states, transitions, self.parameters.clone(), Some(&self.initial))
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "initial": self.initial,
            "states": self.states.values().map(|node| node.report()).collect::<Vec<_>>(),
            "transitions": self.transitions.iter().map(|edge| edge.report()).collect::<Vec<_>>(),
            "parameters": self.parameters.iter()
                .map(|(key, value)| (key.clone(), parameter_json(value)))
                .collect::<BTreeMap<String, Value>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let states = value.get("states").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("animation states must be an array"))?;
        let transitions = value.get("transitions").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("animation transitions must be an array"))?;
        let mut graph = Self::new();
        graph.states.clear();
        for entry in states {
            let name = entry.get("name").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("animation state needs a name"))?;
            let clip = entry.get("clip").map(AnimationClip::from_json).transpose()?
                .unwrap_or_else(|| AnimationClip::empty(name).expect("empty clip is valid"));
            let position = entry.get("position").and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("animation state needs a position"))?;
            if position.len() != 2 { return Err(KeystoneError::invalid("animation position needs two axes")); }
            let x = position[0].as_f64().ok_or_else(|| KeystoneError::invalid("bad animation position"))?;
            let y = position[1].as_f64().ok_or_else(|| KeystoneError::invalid("bad animation position"))?;
            let mut node = AnimStateNode::new(name, clip, [x, y])?;
            if let Some(speed) = entry.get("speed").and_then(Value::as_f64) { node.speed = speed; }
            if let Some(loop_enabled) = entry.get("loop").and_then(Value::as_bool) {
                node.loop_enabled = loop_enabled;
            }
            graph.add_state(node)?;
        }
        if graph.states.is_empty() { return Err(KeystoneError::invalid("controller needs one state")); }
        for entry in transitions {
            let get = |key: &str| entry.get(key).and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("transition needs string fields"));
            graph.add_transition(AnimTransitionEdge::new(
                get("source")?, get("target")?, get("parameter")?, get("operator")?,
                entry.get("value").and_then(Value::as_f64).unwrap_or(0.0),
                entry.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
            )?)?;
        }
        if let Some(parameters) = value.get("parameters").and_then(Value::as_object) {
            for (key, parameter) in parameters {
                graph.set_parameter(key, parameter_from_json(parameter)?);
            }
        }
        let initial = value.get("initial").and_then(Value::as_str).unwrap_or("idle");
        if graph.states.contains_key(initial) { graph.initial = initial.to_string(); }
        Ok(graph)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "states": self.states.len(), "transitions": self.transitions.len(),
            "parameters": self.parameters.len(), "initial": self.initial,
            "state_ids": self.states.keys().collect::<Vec<_>>(),
        })
    }
}

/// Fixed-step driver for a serializable animation controller.
pub struct AnimStateRuntime {
    graph: AnimControllerGraph,
    machine: AnimationStateMachine,
    step: f64,
    tick: u64,
    trace: Vec<String>,
    pose_nodes: usize,
}

impl AnimStateRuntime {
    pub fn new(graph: AnimControllerGraph, step: f64) -> Result<Self> {
        if !step.is_finite() || step <= 0.0 {
            return Err(KeystoneError::invalid("animation step must be positive and finite"));
        }
        let machine = graph.build_machine()?;
        Ok(Self { graph, machine, step, tick: 0, trace: Vec::new(), pose_nodes: 0 })
    }

    pub fn set_parameter(&mut self, key: &str, parameter: Parameter) -> Result<()> {
        self.graph.set_parameter(key, parameter);
        self.machine.set_parameter(key, parameter)
    }

    /// Advance exactly one fixed step and evaluate the blended pose.
    pub fn step(&mut self) -> Result<Value> {
        let pose = self.machine.advance(self.step)?;
        self.pose_nodes = pose.len();
        self.tick += 1;
        let state = self.machine.report()["current"].as_str().unwrap_or("unknown").to_string();
        self.trace.push(format!("{}:{}:{}", self.tick, state, self.pose_nodes));
        Ok(self.report())
    }

    pub fn trace(&self) -> Value { json!(self.trace) }

    pub fn report(&self) -> Value {
        let machine = self.machine.report();
        json!({
            "schema": 1, "tick": self.tick, "step": self.step,
            "state": machine["current"], "clip": machine["clip"],
            "blending": machine["blending"], "pose_nodes": self.pose_nodes,
            "states": self.graph.states.len(), "transitions": self.graph.transitions.len(),
            "trace": self.trace,
        })
    }
}

/// Reversible editor over animation states and transitions.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimStateEditor {
    graph: AnimControllerGraph,
    history: Vec<AnimControllerGraph>,
    redo: Vec<AnimControllerGraph>,
    selected: Option<String>,
    link_from: Option<String>,
}

impl AnimStateEditor {
    pub fn new(graph: AnimControllerGraph) -> Self {
        Self { graph, history: Vec::new(), redo: Vec::new(), selected: None, link_from: None }
    }

    pub fn graph(&self) -> &AnimControllerGraph { &self.graph }

    fn record(&mut self) {
        self.history.push(self.graph.clone());
        self.redo.clear();
    }

    fn rollback(&mut self) {
        if let Some(previous) = self.history.pop() { self.graph = previous; }
        self.redo.clear();
    }

    pub fn add_state(&mut self, name: &str, position: [f64; 2]) -> Result<()> {
        self.record();
        let node = AnimStateNode::new(name, AnimationClip::empty(name)?, position)?;
        let result = self.graph.add_state(node);
        if result.is_err() { self.rollback(); }
        result
    }

    pub fn remove_state(&mut self, name: &str) -> Result<()> {
        self.record();
        let result = self.graph.remove_state(name);
        if result.is_err() { self.rollback(); }
        result
    }

    pub fn move_state(&mut self, name: &str, position: [f64; 2]) -> Result<()> {
        self.record();
        let node = self.graph.states.get_mut(name)
            .ok_or_else(|| KeystoneError::invalid("animation state does not exist"))?;
        if position.iter().any(|value| !value.is_finite()) {
            self.rollback();
            return Err(KeystoneError::invalid("animation position must be finite"));
        }
        node.position = position;
        Ok(())
    }

    pub fn set_state_property(&mut self, name: &str, key: &str, value: &str) -> Result<()> {
        self.record();
        let node = self.graph.states.get_mut(name)
            .ok_or_else(|| KeystoneError::invalid("animation state does not exist"))?;
        match key {
            "speed" => {
                let speed: f64 = value.parse()
                    .map_err(|_| KeystoneError::invalid("animation speed must be a number"))?;
                if !speed.is_finite() { return Err(KeystoneError::invalid("animation speed must be finite")); }
                node.speed = speed;
            },
            "loop" => node.loop_enabled = value == "true",
            _ => return Err(KeystoneError::invalid("unknown animation state property")),
        }
        Ok(())
    }

    pub fn add_transition(
        &mut self, source: &str, target: &str, parameter: &str,
        operator: &str, value: f64, duration: f64,
    ) -> Result<()> {
        self.record();
        let edge = AnimTransitionEdge::new(source, target, parameter, operator, value, duration)?;
        let result = self.graph.add_transition(edge);
        if result.is_err() { self.rollback(); }
        result
    }

    fn state_at(&self, x: f64, y: f64) -> Option<String> {
        self.graph.states.values()
            .filter(|node| (node.position[0] - x).abs() <= 80.0 && (node.position[1] - y).abs() <= 24.0)
            .max_by(|a, b| a.name.cmp(&b.name))
            .map(|node| node.name.clone())
    }

    pub fn pointer(&mut self, event: &PointerEvent) -> Result<Value> {
        match event.phase {
            PointerPhase::Down => {
                self.selected = self.state_at(event.x, event.y);
                self.link_from = self.selected.clone();
            },
            PointerPhase::Move => {},
            PointerPhase::Up => {
                if let Some(from) = self.link_from.take() {
                    if let Some(to) = self.state_at(event.x, event.y) {
                        if from != to {
                            self.add_transition(&from, &to, "trigger", "trigger", 0.0, 0.05)?;
                        }
                    }
                }
            },
        }
        Ok(self.report())
    }

    pub fn undo(&mut self) -> Result<()> {
        let previous = self.history.pop().ok_or_else(|| KeystoneError::invalid("no animation undo"))?;
        self.redo.push(self.graph.clone());
        self.graph = previous;
        Ok(())
    }

    pub fn redo(&mut self) -> Result<()> {
        let next = self.redo.pop().ok_or_else(|| KeystoneError::invalid("no animation redo"))?;
        self.history.push(self.graph.clone());
        self.graph = next;
        Ok(())
    }

    /// Draw states and transitions with the shared visual-script widget kinds.
    pub fn to_gui_frame(&self, width: f64, height: f64) -> Result<GuiFrame> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(KeystoneError::invalid("animation GUI dimensions must be positive"));
        }
        let mut widgets = Vec::new();
        for node in self.graph.states.values() {
            let x = node.position[0].clamp(0.0, (width - 150.0).max(0.0));
            let y = node.position[1].clamp(0.0, (height - 40.0).max(0.0));
            let index = widgets.len();
            widgets.push(GuiWidget {
                index, kind: GuiKind::ScriptNode, label: node.name.clone(),
                value: node.clip.name.clone(), rect: [x, y, 150.0, 40.0],
                color: if self.selected.as_deref() == Some(node.name.as_str()) {
                    [220, 160, 70]
                } else { [70, 90, 150] },
            });
        }
        for edge in &self.graph.transitions {
            let (Some(from), Some(to)) = (
                self.graph.states.get(&edge.source), self.graph.states.get(&edge.target)) else { continue; };
            let x1 = from.position[0].clamp(0.0, width);
            let y1 = (from.position[1] + 20.0).clamp(0.0, height);
            let x2 = to.position[0].clamp(0.0, width);
            let y2 = (to.position[1] + 20.0).clamp(0.0, height);
            let index = widgets.len();
            widgets.push(GuiWidget {
                index, kind: GuiKind::ScriptLink,
                label: format!("{}->{}", edge.source, edge.target),
                value: edge.parameter.clone(),
                rect: [x1.min(x2), y1.min(y2), (x2 - x1).abs().max(2.0), (y2 - y1).abs().max(2.0)],
                color: [90, 130, 90],
            });
        }
        Ok(GuiFrame { widgets })
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "states": self.graph.states.len(),
            "transitions": self.graph.transitions.len(), "selected": self.selected,
            "link_from": self.link_from, "undo_depth": self.history.len(),
            "redo_depth": self.redo.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_controller_has_one_state() {
        assert_eq!(AnimControllerGraph::new().report()["states"], 1);
        assert!(AnimStateRuntime::new(AnimControllerGraph::new(), 1.0 / 60.0).is_ok());
    }
}
