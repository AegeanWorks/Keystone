//! Deterministic node-graph editor state, property rows and drag-drop.

use crate::error::{KeystoneError, Result};
use crate::geometry::Material;
use crate::math3d::Vec3;
use crate::scene::{DirectionalLight, Transform};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Node roles in an authoring graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Scene,
    Mesh,
    Light,
    Material,
    Camera,
    Output,
}

impl NodeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Scene => "scene", Self::Mesh => "mesh", Self::Light => "light",
            Self::Material => "material", Self::Camera => "camera", Self::Output => "output",
        }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "scene" => Ok(Self::Scene), "mesh" => Ok(Self::Mesh),
            "light" => Ok(Self::Light), "material" => Ok(Self::Material),
            "camera" => Ok(Self::Camera), "output" => Ok(Self::Output),
            other => Err(KeystoneError::invalid(format!("unknown node kind: {other}"))),
        }
    }
}

/// One graph node with a stable id and canvas position.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphNode {
    pub id: String,
    pub kind: NodeKind,
    pub position: [f64; 2],
    pub label: String,
    pub properties: BTreeMap<String, String>,
}

impl GraphNode {
    pub fn new(id: &str, kind: NodeKind, position: [f64; 2]) -> Result<Self> {
        if id.trim().is_empty() || position.iter().any(|value| !value.is_finite()) {
            return Err(KeystoneError::invalid("graph node needs an id and finite position"));
        }
        Ok(Self {
            id: id.to_string(), kind, position, label: id.to_string(),
            properties: BTreeMap::new(),
        })
    }

    pub fn report(&self) -> Value {
        json!({"id": self.id, "kind": self.kind.as_str(),
            "position": self.position, "label": self.label,
            "properties": self.properties})
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
    pub slot: String,
}

/// Editable graph with stable, sorted nodes and edges.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeGraph {
    pub nodes: BTreeMap<String, GraphNode>,
    pub edges: Vec<GraphEdge>,
}

impl Default for NodeGraph {
    fn default() -> Self { Self { nodes: BTreeMap::new(), edges: Vec::new() } }
}

impl NodeGraph {
    pub fn new() -> Self { Self::default() }

    pub fn add_node(&mut self, node: GraphNode) -> Result<()> {
        if self.nodes.contains_key(&node.id) {
            return Err(KeystoneError::invalid("graph node id already exists"));
        }
        self.nodes.insert(node.id.clone(), node);
        Ok(())
    }

    pub fn remove_node(&mut self, id: &str) -> Result<()> {
        if self.nodes.remove(id).is_none() {
            return Err(KeystoneError::invalid("graph node does not exist"));
        }
        self.edges.retain(|edge| edge.from != id && edge.to != id);
        Ok(())
    }

    pub fn connect(&mut self, from: &str, to: &str, slot: &str) -> Result<()> {
        let source = self.nodes.get(from)
            .ok_or_else(|| KeystoneError::invalid("graph edge source does not exist"))?;
        if !self.nodes.contains_key(to) || slot.trim().is_empty() {
            return Err(KeystoneError::invalid("graph edge target and slot must be valid"));
        }
        if source.kind == NodeKind::Output {
            return Err(KeystoneError::invalid("output nodes cannot have outgoing edges"));
        }
        let edge = GraphEdge { from: from.to_string(), to: to.to_string(), slot: slot.to_string() };
        if !self.edges.contains(&edge) { self.edges.push(edge); }
        Ok(())
    }

    pub fn report(&self) -> Value {
        json!({
            "nodes": self.nodes.len(), "edges": self.edges.len(),
            "node_ids": self.nodes.keys().collect::<Vec<_>>(),
            "graph": self.nodes.values().map(|node| node.report()).collect::<Vec<_>>(),
            "links": self.edges.iter().map(|edge| json!({
                "from": edge.from, "to": edge.to, "slot": edge.slot,
            })).collect::<Vec<_>>(),
        })
    }
}

/// One reversible graph mutation.
#[derive(Debug, Clone, PartialEq)]
pub enum GraphEdit {
    AddNode(GraphNode),
    RemoveNode(String),
    Connect { from: String, to: String, slot: String },
    MoveNode { id: String, position: [f64; 2] },
    SetProperty { id: String, key: String, value: String },
}

/// Snapshot-based undo/redo for graph edits.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphHistory {
    current: NodeGraph,
    undo: Vec<NodeGraph>,
    redo: Vec<NodeGraph>,
}

impl GraphHistory {
    pub fn new(current: NodeGraph) -> Self { Self { current, undo: Vec::new(), redo: Vec::new() } }

    pub fn current(&self) -> &NodeGraph { &self.current }
    pub fn undo_depth(&self) -> usize { self.undo.len() }
    pub fn redo_depth(&self) -> usize { self.redo.len() }

    pub fn apply(&mut self, edit: GraphEdit) -> Result<()> {
        let mut next = self.current.clone();
        match edit {
            GraphEdit::AddNode(node) => next.add_node(node)?,
            GraphEdit::RemoveNode(id) => next.remove_node(&id)?,
            GraphEdit::Connect { from, to, slot } => next.connect(&from, &to, &slot)?,
            GraphEdit::MoveNode { id, position } => {
                let node = next.nodes.get_mut(&id)
                    .ok_or_else(|| KeystoneError::invalid("graph node does not exist"))?;
                if position.iter().any(|value| !value.is_finite()) {
                    return Err(KeystoneError::invalid("node position must be finite"));
                }
                node.position = position;
            }
            GraphEdit::SetProperty { id, key, value } => {
                if key.trim().is_empty() { return Err(KeystoneError::invalid("property key must be non-blank")); }
                let node = next.nodes.get_mut(&id)
                    .ok_or_else(|| KeystoneError::invalid("graph node does not exist"))?;
                node.properties.insert(key, value);
            }
        }
        self.undo.push(self.current.clone());
        self.redo.clear();
        self.current = next;
        Ok(())
    }

    pub fn undo(&mut self) -> Result<()> {
        let previous = self.undo.pop().ok_or_else(|| KeystoneError::invalid("nothing to undo"))?;
        self.redo.push(self.current.clone());
        self.current = previous;
        Ok(())
    }

    pub fn redo(&mut self) -> Result<()> {
        let next = self.redo.pop().ok_or_else(|| KeystoneError::invalid("nothing to redo"))?;
        self.undo.push(self.current.clone());
        self.current = next;
        Ok(())
    }

    pub fn report(&self) -> Value {
        json!({
            "undo_depth": self.undo_depth(), "redo_depth": self.redo_depth(),
            "graph": self.current.report(),
        })
    }
}

/// One labelled inspector row in the editor property panel.
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyRow {
    pub label: String,
    pub value: String,
    pub rect: [f64; 4],
}

fn rows(values: Vec<(String, String)>) -> Vec<PropertyRow> {
    values.into_iter().enumerate().map(|(index, (label, value))| PropertyRow {
        label, value, rect: [8.0, 8.0 + index as f64 * 20.0, 240.0, 18.0],
    }).collect()
}

fn vector(value: Vec3) -> String {
    format!("[{:.3}, {:.3}, {:.3}]", value.x, value.y, value.z)
}

pub fn properties_for_transform(transform: &Transform) -> Result<Vec<PropertyRow>> {
    Ok(rows(vec![
        ("position".to_string(), vector(transform.position)),
        ("rotation".to_string(), vector(Vec3::new(
            transform.rotation.x, transform.rotation.y, transform.rotation.z))),
        ("scale".to_string(), vector(transform.scale)),
    ]))
}

pub fn properties_for_material(material: &Material) -> Result<Vec<PropertyRow>> {
    Ok(rows(vec![
        ("metallic".to_string(), format!("{:.3}", material.metallic)),
        ("roughness".to_string(), format!("{:.3}", material.roughness)),
        ("opacity".to_string(), format!("{:.3}", material.opacity)),
    ]))
}

pub fn properties_for_light(light: &DirectionalLight) -> Result<Vec<PropertyRow>> {
    Ok(rows(vec![
        ("direction".to_string(), vector(light.direction)),
        ("color".to_string(), vector(light.color)),
        ("intensity".to_string(), format!("{:.3}", light.intensity)),
    ]))
}

/// Resolve a dropped asset to the nearest graph node within a pixel radius.
pub fn resolve_drop(
    graph: &NodeGraph, asset: &str, point: [f64; 2], radius: f64,
) -> Option<String> {
    if asset.trim().is_empty() || !radius.is_finite() || radius <= 0.0 { return None; }
    graph.nodes.values()
        .filter(|node| {
            let dx = node.position[0] - point[0];
            let dy = node.position[1] - point[1];
            (dx * dx + dy * dy).sqrt() <= radius
        })
        .min_by(|a, b| {
            let distance = |node: &GraphNode| {
                let dx = node.position[0] - point[0];
                let dy = node.position[1] - point[1];
                dx * dx + dy * dy
            };
            distance(a).total_cmp(&distance(b)).then(a.id.cmp(&b.id))
        })
        .map(|node| node.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_kind_vocabulary_is_closed() {
        for kind in [NodeKind::Scene, NodeKind::Mesh, NodeKind::Light,
            NodeKind::Material, NodeKind::Camera, NodeKind::Output] {
            assert_eq!(NodeKind::from_str(kind.as_str()).unwrap(), kind);
        }
        assert!(NodeKind::from_str("other").is_err());
    }

    #[test]
    fn history_report_is_stable() {
        let history = GraphHistory::new(NodeGraph::new());
        assert_eq!(history.report(), history.report());
    }
}
