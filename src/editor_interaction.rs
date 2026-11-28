//! Deterministic pointer gestures for live node-graph editing.

use crate::error::{KeystoneError, Result};
use crate::node_graph_editor::{GraphEdit, GraphHistory, NodeGraph};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerButton { Left, Right }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerPhase { Down, Move, Up }

impl PointerPhase {
    pub fn as_str_static() -> &'static str { "down|move|up" }
    pub fn as_str(&self) -> &'static str {
        match self { Self::Down => "down", Self::Move => "move", Self::Up => "up" }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerEvent {
    pub phase: PointerPhase,
    pub button: PointerButton,
    pub x: f64,
    pub y: f64,
}

impl PointerEvent {
    pub fn new(phase: PointerPhase, button: PointerButton, x: f64, y: f64) -> Result<Self> {
        if !x.is_finite() || !y.is_finite() {
            return Err(KeystoneError::invalid("pointer position must be finite"));
        }
        Ok(Self { phase, button, x, y })
    }
}

const NODE_RADIUS: f64 = 30.0;
const PORT_X: f64 = 180.0;
const PORT_Y: f64 = 10.0;
const PORT_RADIUS: f64 = 12.0;

fn distance(point: [f64; 2], target: [f64; 2]) -> f64 {
    ((point[0] - target[0]).powi(2) + (point[1] - target[1]).powi(2)).sqrt()
}

/// Resolve a pointer position to the nearest node body.
pub fn hit_test(graph: &NodeGraph, point: [f64; 2], radius: f64) -> Option<String> {
    graph.nodes.values()
        .filter(|node| distance(point, node.position) <= radius)
        .min_by(|a, b| {
            distance(point, a.position).total_cmp(&distance(point, b.position))
                .then(a.id.cmp(&b.id))
        })
        .map(|node| node.id.clone())
}

fn port_hit(graph: &NodeGraph, point: [f64; 2]) -> Option<String> {
    graph.nodes.values()
        .filter(|node| {
            distance(point, [node.position[0] + PORT_X, node.position[1] + PORT_Y]) <= PORT_RADIUS
        })
        .min_by(|a, b| a.id.cmp(&b.id))
        .map(|node| node.id.clone())
}

/// Editor interaction state driven by pointer events.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorInteraction {
    graph: NodeGraph,
    history: GraphHistory,
    hovered: Option<String>,
    dragging: Option<(String, [f64; 2])>,
    link_from: Option<String>,
}

impl EditorInteraction {
    pub fn new(graph: NodeGraph) -> Self {
        Self {
            history: GraphHistory::new(graph.clone()), graph,
            hovered: None, dragging: None, link_from: None,
        }
    }

    pub fn graph(&self) -> &NodeGraph { &self.graph }
    pub fn history(&self) -> &GraphHistory { &self.history }
    pub fn hovered(&self) -> Option<String> { self.hovered.clone() }
    pub fn dragging(&self) -> Option<String> { self.dragging.as_ref().map(|d| d.0.clone()) }
    pub fn linking(&self) -> Option<String> { self.link_from.clone() }

    fn sync(&mut self) { self.graph = self.history.current().clone(); }

    pub fn undo(&mut self) -> Result<()> { self.history.undo()?; self.sync(); Ok(()) }
    pub fn redo(&mut self) -> Result<()> { self.history.redo()?; self.sync(); Ok(()) }

    pub fn set_property(&mut self, id: &str, key: &str, value: &str) -> Result<()> {
        self.history.apply(GraphEdit::SetProperty {
            id: id.to_string(), key: key.to_string(), value: value.to_string(),
        })?;
        self.sync();
        Ok(())
    }

    /// Feed one pointer event and return the current interaction report.
    pub fn pointer(&mut self, event: &PointerEvent) -> Result<Value> {
        let point = [event.x, event.y];
        match event.phase {
            PointerPhase::Down => {
                if event.button == PointerButton::Left {
                    if let Some(id) = port_hit(&self.graph, point) {
                        self.link_from = Some(id);
                    } else if let Some(id) = hit_test(&self.graph, point, NODE_RADIUS) {
                        if let Some(node) = self.graph.nodes.get(&id) {
                            let offset = [node.position[0] - point[0], node.position[1] - point[1]];
                            self.dragging = Some((id.clone(), offset));
                        }
                        self.hovered = Some(id);
                    }
                }
            }
            PointerPhase::Move => {
                self.hovered = hit_test(&self.graph, point, NODE_RADIUS)
                    .or_else(|| port_hit(&self.graph, point));
                if let Some((id, offset)) = self.dragging.clone() {
                    if let Some(node) = self.graph.nodes.get_mut(&id) {
                        node.position = [point[0] + offset[0], point[1] + offset[1]];
                    }
                }
            }
            PointerPhase::Up => {
                if let Some(from) = self.link_from.take() {
                    if let Some(to) = hit_test(&self.graph, point, NODE_RADIUS) {
                        if to != from {
                            self.history.apply(GraphEdit::Connect {
                                from, to, slot: "link".to_string(),
                            })?;
                        }
                    }
                }
                if let Some((id, offset)) = self.dragging.take() {
                    self.history.apply(GraphEdit::MoveNode {
                        id, position: [point[0] + offset[0], point[1] + offset[1]],
                    })?;
                }
                self.sync();
            }
        }
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "hovered": self.hovered, "dragging": self.dragging,
            "linking": self.link_from, "graph": self.graph.report(),
            "history": self.history.report(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node_graph_editor::{GraphNode, NodeKind};

    fn small() -> NodeGraph {
        let mut graph = NodeGraph::new();
        graph.add_node(GraphNode::new("n", NodeKind::Mesh, [0.0, 0.0]).unwrap()).unwrap();
        graph
    }

    #[test]
    fn port_hit_precedes_body_hit() {
        let interaction = EditorInteraction::new(small());
        assert_eq!(port_hit(interaction.graph(), [180.0, 10.0]), Some("n".to_string()));
    }

    #[test]
    fn pointer_event_validates_coordinates() {
        assert!(PointerEvent::new(PointerPhase::Down, PointerButton::Left,
            f64::NAN, 0.0).is_err());
    }
}
