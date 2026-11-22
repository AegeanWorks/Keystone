//! Pure functional core for editor state (selection, scene, undo/redo).
//!
//! No I/O, no JSON, no clocks: typed events and a total transition returning
//! a new state or a typed rejection. Undo/redo are stored as inverse/forward
//! event pairs, not full scene clones — this keeps `AddNode` O(1) instead of
//! O(scene size). See `reports/keystone-architecture-audit-2026-11-22.md`.

use crate::scene::{Node, Scene};

/// Pure editor state; cloneable so transitions are value-based.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorCoreState {
    scene: Scene,
    selection: Vec<String>,
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    revision: u64,
}

impl EditorCoreState {
    pub const MAX_UNDO: usize = 32;

    pub fn new(scene: Scene) -> Self {
        Self { scene, selection: Vec::new(), undo: Vec::new(), redo: Vec::new(), revision: 0 }
    }

    pub fn scene(&self) -> &Scene { &self.scene }
    pub fn selection(&self) -> &[String] { &self.selection }
    pub fn revision(&self) -> u64 { self.revision }
    pub fn undo_depth(&self) -> usize { self.undo.len() }
    pub fn redo_depth(&self) -> usize { self.redo.len() }
}

/// Typed facts the core accepts. They contain data, not I/O results.
#[derive(Debug, Clone, PartialEq)]
pub enum EditorEvent {
    Select(Vec<String>),
    SetScene(Scene),
    AddNode(Node),
    RemoveNode(String),
    UpdateNode(String, Node),
    Undo,
    Redo,
}

/// A recorded transition: how to reverse it and how to replay it.
#[derive(Debug, Clone, PartialEq)]
struct HistoryEntry {
    inverse: EditorEvent,
    forward: EditorEvent,
}

/// Typed rejection: pure data, converted to an error by the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorRejection {
    UnknownId(String),
    RootRemoval,
    EmptyUndo,
    EmptyRedo,
}

impl EditorRejection {
    pub fn message(&self) -> String {
        match self {
            Self::UnknownId(id) => format!("unknown node id: {id}"),
            Self::RootRemoval => "the scene root cannot be removed".to_string(),
            Self::EmptyUndo => "nothing to undo".to_string(),
            Self::EmptyRedo => "nothing to redo".to_string(),
        }
    }
}

/// Total, pure transition. Never panics; illegal events become rejections.
pub fn apply(state: &EditorCoreState, event: EditorEvent) -> Result<EditorCoreState, EditorRejection> {
    apply_inner(state, event, true)
}

fn apply_inner(
    state: &EditorCoreState, event: EditorEvent, record: bool,
) -> Result<EditorCoreState, EditorRejection> {
    let mut next = state.clone();
    match event {
        EditorEvent::Select(ids) => {
            for id in &ids {
                if next.scene.find(id).is_none() && id != "root" {
                    return Err(EditorRejection::UnknownId(id.clone()));
                }
            }
            next.selection = ids;
        }
        EditorEvent::SetScene(scene) => {
            let inverse = EditorEvent::SetScene(next.scene.clone());
            let forward = EditorEvent::SetScene(scene.clone());
            next.scene = scene;
            next.selection.retain(|id| next.scene.find(id).is_some());
            if record { push_history(&mut next, HistoryEntry { inverse, forward }); }
        }
        EditorEvent::AddNode(node) => {
            let inverse = EditorEvent::RemoveNode(node.id.clone());
            let forward = EditorEvent::AddNode(node.clone());
            next.scene.add(node).map_err(|_| EditorRejection::RootRemoval)?;
            if record { push_history(&mut next, HistoryEntry { inverse, forward }); }
        }
        EditorEvent::RemoveNode(id) => {
            if id == "root" { return Err(EditorRejection::RootRemoval); }
            let removed = next.scene.find(&id).cloned()
                .ok_or_else(|| EditorRejection::UnknownId(id.clone()))?;
            let inverse = EditorEvent::AddNode(removed);
            let forward = EditorEvent::RemoveNode(id.clone());
            next.scene.root.children.retain(|child| child.id != id);
            next.selection.retain(|selected| selected != &id);
            if record { push_history(&mut next, HistoryEntry { inverse, forward }); }
        }
        EditorEvent::UpdateNode(id, node) => {
            let old = next.scene.find(&id).cloned()
                .ok_or_else(|| EditorRejection::UnknownId(id.clone()))?;
            let inverse = EditorEvent::UpdateNode(id.clone(), old);
            let forward = EditorEvent::UpdateNode(id.clone(), node.clone());
            let target = next.scene.root.find_by_id_mut(&id)
                .ok_or_else(|| EditorRejection::UnknownId(id.clone()))?;
            *target = node;
            if record { push_history(&mut next, HistoryEntry { inverse, forward }); }
        }
        EditorEvent::Undo => {
            let entry = next.undo.pop().ok_or(EditorRejection::EmptyUndo)?;
            next = apply_inner(&next, entry.inverse.clone(), false)?;
            next.redo.push(entry);
            next.revision += 1;
            return Ok(next);
        }
        EditorEvent::Redo => {
            let entry = next.redo.pop().ok_or(EditorRejection::EmptyRedo)?;
            next = apply_inner(&next, entry.forward.clone(), false)?;
            next.undo.push(entry);
            next.revision += 1;
            return Ok(next);
        }
    }
    Ok(next)
}

fn push_history(state: &mut EditorCoreState, entry: HistoryEntry) {
    state.revision += 1;
    state.undo.push(entry);
    if state.undo.len() > EditorCoreState::MAX_UNDO { state.undo.remove(0); }
    state.redo.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_never_panics_on_any_event() {
        let state = EditorCoreState::new(Scene::new("x"));
        let root = Node::new("n").with_id("n").unwrap();
        let events = [
            EditorEvent::Select(vec!["missing".into()]),
            EditorEvent::SetScene(Scene::new("y")),
            EditorEvent::AddNode(root.clone()),
            EditorEvent::RemoveNode("root".into()),
            EditorEvent::UpdateNode("missing".into(), root),
            EditorEvent::Undo,
            EditorEvent::Redo,
        ];
        for event in events {
            let _ = apply(&state, event);
        }
    }
}
