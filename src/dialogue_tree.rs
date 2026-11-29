//! Deterministic, CPU-only dialogue trees with bounded replay history.
//!
//! Nodes are stored in an id-keyed BTreeMap so authoring order never affects
//! traversal, reports, or serialized state. No native code execution and no
//! GPU path are involved.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// One line of dialogue plus its labelled transitions.
///
/// A choice target of 0 ends the conversation; every other target must name
/// an existing node id.
#[derive(Debug, Clone, PartialEq)]
pub struct DialogueNode {
    pub id: u32,
    pub speaker: String,
    pub text: String,
    pub choices: Vec<(String, u32)>,
}

impl DialogueNode {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "speaker": self.speaker,
            "text": self.text,
            "choices": self.choices.iter().map(|(label, target)| json!([label, target]))
                .collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .and_then(|id| u32::try_from(id).ok())
            .ok_or_else(|| KeystoneError::invalid("dialogue node needs a u32 id"))?;
        let speaker = value.get("speaker").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("dialogue node needs a speaker"))?;
        let text = value.get("text").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("dialogue node needs text"))?;
        if speaker.trim().is_empty() || text.trim().is_empty() {
            return Err(KeystoneError::invalid("dialogue node needs non-blank speaker and text"));
        }
        let choices = value.get("choices").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("dialogue choices must be an array"))?
            .iter()
            .map(|entry| {
                let pair = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("dialogue choice must be a pair"))?;
                if pair.len() != 2 {
                    return Err(KeystoneError::invalid("dialogue choice needs a label and target"));
                }
                let label = pair[0].as_str()
                    .ok_or_else(|| KeystoneError::invalid("dialogue choice label must be a string"))?;
                let target = pair[1].as_u64()
                    .and_then(|id| u32::try_from(id).ok())
                    .ok_or_else(|| KeystoneError::invalid("dialogue choice target must be a u32"))?;
                Ok((label.to_string(), target))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self { id, speaker: speaker.to_string(), text: text.to_string(), choices })
    }
}

/// Capacity limits for a dialogue runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogueSettings {
    pub max_nodes: usize,
    pub max_history: usize,
}

impl DialogueSettings {
    pub fn new(max_nodes: usize, max_history: usize) -> Result<Self> {
        if max_nodes == 0 || max_history == 0 {
            return Err(KeystoneError::invalid("dialogue capacities must be positive"));
        }
        Ok(Self { max_nodes, max_history })
    }

    pub fn to_json(&self) -> Value {
        json!({ "max_nodes": self.max_nodes, "max_history": self.max_history })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_nodes = value.get("max_nodes").and_then(Value::as_u64)
            .and_then(|count| usize::try_from(count).ok())
            .ok_or_else(|| KeystoneError::invalid("dialogue settings need max_nodes"))?;
        let max_history = value.get("max_history").and_then(Value::as_u64)
            .and_then(|count| usize::try_from(count).ok())
            .ok_or_else(|| KeystoneError::invalid("dialogue settings need max_history"))?;
        Self::new(max_nodes, max_history)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// One recorded line of a conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct DialogueStep {
    pub node: u32,
    pub speaker: String,
    pub text: String,
}

impl DialogueStep {
    pub fn to_json(&self) -> Value {
        json!({ "node": self.node, "speaker": self.speaker, "text": self.text })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let node = value.get("node").and_then(Value::as_u64)
            .and_then(|id| u32::try_from(id).ok())
            .ok_or_else(|| KeystoneError::invalid("dialogue step needs a u32 node"))?;
        let speaker = value.get("speaker").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("dialogue step needs a speaker"))?;
        let text = value.get("text").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("dialogue step needs text"))?;
        Ok(Self { node, speaker: speaker.to_string(), text: text.to_string() })
    }
}

/// Fixed-step driver for a serializable conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct DialogueRuntime {
    settings: DialogueSettings,
    nodes: BTreeMap<u32, DialogueNode>,
    current: Option<u32>,
    history: Vec<DialogueStep>,
    tick: u64,
}

impl DialogueRuntime {
    pub fn new(settings: DialogueSettings) -> Self {
        Self {
            settings,
            nodes: BTreeMap::new(),
            current: None,
            history: Vec::new(),
            tick: 0,
        }
    }

    pub fn settings(&self) -> &DialogueSettings { &self.settings }
    pub fn nodes(&self) -> &BTreeMap<u32, DialogueNode> { &self.nodes }
    pub fn current(&self) -> Option<u32> { self.current }
    pub fn history(&self) -> &[DialogueStep] { &self.history }

    /// Add a node, keeping the graph id-sorted and reference-consistent.
    pub fn add_node(&mut self, node: DialogueNode) -> Result<()> {
        if node.speaker.trim().is_empty() || node.text.trim().is_empty() {
            return Err(KeystoneError::invalid("dialogue node needs non-blank speaker and text"));
        }
        if self.nodes.contains_key(&node.id) {
            return Err(KeystoneError::invalid("dialogue node id already exists"));
        }
        if self.nodes.len() >= self.settings.max_nodes {
            return Err(KeystoneError::invalid("dialogue node capacity reached"));
        }
        for (_, target) in &node.choices {
            if *target != 0 && !self.nodes.contains_key(target) {
                return Err(KeystoneError::invalid("dialogue choice target must exist or be 0"));
            }
        }
        self.nodes.insert(node.id, node);
        Ok(())
    }

    fn push_step(&mut self, id: u32) {
        if let Some(node) = self.nodes.get(&id) {
            if self.history.len() >= self.settings.max_history {
                self.history.remove(0);
            }
            self.history.push(DialogueStep {
                node: id,
                speaker: node.speaker.clone(),
                text: node.text.clone(),
            });
        }
    }

    /// Start a fresh conversation at a known node.
    pub fn begin(&mut self, id: u32) -> Result<()> {
        if !self.nodes.contains_key(&id) {
            return Err(KeystoneError::invalid("dialogue node does not exist"));
        }
        self.current = Some(id);
        self.history.clear();
        self.push_step(id);
        Ok(())
    }

    /// Follow a choice of the current node; target 0 ends the conversation.
    pub fn choose(&mut self, index: usize) -> Result<()> {
        let current = self.current
            .ok_or_else(|| KeystoneError::state("no active dialogue node"))?;
        let target = self.nodes.get(&current)
            .and_then(|node| node.choices.get(index))
            .map(|(_, target)| *target)
            .ok_or_else(|| KeystoneError::invalid("dialogue choice index out of range"))?;
        if target == 0 {
            self.current = None;
            return Ok(());
        }
        if !self.nodes.contains_key(&target) {
            return Err(KeystoneError::state("dialogue choice target is missing"));
        }
        self.current = Some(target);
        self.push_step(target);
        Ok(())
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("dialogue step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "nodes": self.nodes.len(),
            "history": self.history.len(),
            "current": self.current,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "nodes": self.nodes.values().map(|node| node.to_json()).collect::<Vec<_>>(),
            "current": self.current,
            "history": self.history.iter().map(|step| step.to_json()).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = DialogueSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("dialogue settings are missing"))?,
        )?;
        let mut runtime = Self::new(settings);

        let nodes = value.get("nodes").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("dialogue nodes must be an array"))?;
        for entry in nodes {
            let node = DialogueNode::from_json(entry)?;
            if runtime.nodes.contains_key(&node.id) {
                return Err(KeystoneError::invalid("duplicate dialogue node id in json"));
            }
            if runtime.nodes.len() >= runtime.settings.max_nodes {
                return Err(KeystoneError::invalid("dialogue node capacity exceeded in json"));
            }
            runtime.nodes.insert(node.id, node);
        }
        // Targets are checked after every node is present so id-sorted JSON
        // can reference forward ids without depending on authoring order.
        for node in runtime.nodes.values() {
            for (_, target) in &node.choices {
                if *target != 0 && !runtime.nodes.contains_key(target) {
                    return Err(KeystoneError::invalid("dialogue choice target must exist or be 0"));
                }
            }
        }

        runtime.current = match value.get("current") {
            None | Some(Value::Null) => None,
            Some(entry) => {
                let id = entry.as_u64()
                    .and_then(|id| u32::try_from(id).ok())
                    .ok_or_else(|| KeystoneError::invalid("bad dialogue current id"))?;
                if !runtime.nodes.contains_key(&id) {
                    return Err(KeystoneError::invalid("dialogue current id is missing"));
                }
                Some(id)
            },
        };

        let history = value.get("history").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("dialogue history must be an array"))?
            .iter()
            .map(DialogueStep::from_json)
            .collect::<Result<Vec<_>>>()?;
        let excess = history.len().saturating_sub(runtime.settings.max_history);
        runtime.history = history.into_iter().skip(excess).collect();
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(DialogueSettings::new(0, 8).is_err());
        assert!(DialogueSettings::new(8, 0).is_err());
        assert!(DialogueSettings::new(8, 8).is_ok());
    }

    #[test]
    fn begin_requires_known_node() {
        let mut runtime = DialogueRuntime::new(DialogueSettings::new(4, 4).unwrap());
        assert!(runtime.begin(7).is_err());
        assert_eq!(runtime.current(), None);
        runtime.add_node(DialogueNode {
            id: 1,
            speaker: "narrator".to_string(),
            text: "Hello.".to_string(),
            choices: Vec::new(),
        }).unwrap();
        runtime.begin(1).unwrap();
        assert_eq!(runtime.current(), Some(1));
    }
}
