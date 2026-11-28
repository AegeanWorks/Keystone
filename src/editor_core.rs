//! Pure functional core for editor state (selection, scene, undo/redo).
//!
//! No I/O, no JSON, no clocks: typed events and a total transition returning
//! a new state or a typed rejection. Scene mutations are stored as a persistent
//! delta chain and materialized only when the scene is read, so adding nodes
//! does not clone the whole scene for every immutable transition.

use crate::scene::{Node, Scene};
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

const MAX_SCENE_DELTA: usize = 1024;

/// Pure editor state; cloneable so transitions are value-based.
#[derive(Debug, Clone)]
pub struct EditorCoreState {
    scene_base: Arc<Scene>,
    scene_delta: Option<Arc<SceneDelta>>,
    scene_cache: Arc<OnceLock<Scene>>,
    selection: Vec<String>,
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    revision: u64,
}

impl PartialEq for EditorCoreState {
    fn eq(&self, other: &Self) -> bool {
        self.scene() == other.scene()
            && self.selection == other.selection
            && self.undo == other.undo
            && self.redo == other.redo
            && self.revision == other.revision
    }
}

impl EditorCoreState {
    pub const MAX_UNDO: usize = 32;

    pub fn new(scene: Scene) -> Self {
        Self {
            scene_base: Arc::new(scene),
            scene_delta: None,
            scene_cache: Arc::new(OnceLock::new()),
            selection: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
        }
    }

    pub fn scene(&self) -> &Scene {
        self.scene_cache.get_or_init(|| {
            let mut scene = self.scene_base.as_ref().clone();
            let mut events = Vec::with_capacity(self.delta_len());
            let mut cursor = self.scene_delta.as_deref();
            while let Some(delta) = cursor {
                events.push(delta.event.clone());
                cursor = delta.previous.as_deref();
            }
            events.reverse();
            for event in events {
                replay_scene_event(&mut scene, event);
            }
            scene
        })
    }

    pub fn selection(&self) -> &[String] { &self.selection }
    pub fn revision(&self) -> u64 { self.revision }
    pub fn undo_depth(&self) -> usize { self.undo.len() }
    pub fn redo_depth(&self) -> usize { self.redo.len() }

    fn delta_len(&self) -> usize {
        self.scene_delta.as_ref().map(|delta| delta.len).unwrap_or(0)
    }

    fn push_scene_event(&mut self, event: EditorEvent) {
        if self.delta_len() >= MAX_SCENE_DELTA {
            let scene = self.scene().clone();
            self.scene_base = Arc::new(scene);
            self.scene_delta = None;
            self.scene_cache = Arc::new(OnceLock::new());
        }
        let len = self.delta_len() + 1;
        self.scene_delta = Some(Arc::new(SceneDelta {
            event,
            previous: self.scene_delta.take(),
            len,
        }));
        self.scene_cache = Arc::new(OnceLock::new());
    }

    /// Fast path for the common add-only editor workload. Mutations that can
    /// change existing identities materialize once before the lookup.
    fn contains_id(&self, id: &str) -> bool {
        let mut cursor = self.scene_delta.as_deref();
        while let Some(delta) = cursor {
            match &delta.event {
                EditorEvent::AddNode(node) if node.find_by_id(id).is_some() => return true,
                EditorEvent::AddNodes(nodes) if nodes.iter().any(|node| node.find_by_id(id).is_some()) => return true,
                EditorEvent::RemoveNode(_) | EditorEvent::RemoveNodes(_)
                | EditorEvent::UpdateNode(_, _) | EditorEvent::UpdateNodes(_)
                | EditorEvent::Reparent { .. } => {
                    return self.scene().find(id).is_some();
                }
                _ => {}
            }
            cursor = delta.previous.as_deref();
        }
        self.scene_base.find(id).is_some()
    }
}

#[derive(Debug, Clone, PartialEq)]
struct SceneDelta {
    event: EditorEvent,
    previous: Option<Arc<SceneDelta>>,
    len: usize,
}

/// Typed facts the core accepts. They contain data, not I/O results.
#[derive(Debug, Clone, PartialEq)]
pub enum EditorEvent {
    Select(Vec<String>),
    SetScene(Scene),
    AddNode(Node),
    AddNodes(Vec<Node>),
    RemoveNode(String),
    RemoveNodes(Vec<String>),
    UpdateNode(String, Node),
    UpdateNodes(Vec<(String, Node)>),
    Reparent { child: String, parent: String },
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

fn remove_child(node: &mut Node, id: &str) -> Option<Node> {
    if let Some(index) = node.children.iter().position(|child| child.id == id) {
        return Some(node.children.remove(index));
    }
    for child in &mut node.children {
        if let Some(found) = remove_child(child, id) {
            return Some(found);
        }
    }
    None
}

fn insert_child(node: &mut Node, parent: &str, child: Node) -> bool {
    if node.id == parent {
        node.children.push(child);
        return true;
    }
    for descendant in &mut node.children {
        if insert_child(descendant, parent, child.clone()) {
            return true;
        }
    }
    false
}

fn find_parent(node: &Node, id: &str) -> Option<String> {
    if node.children.iter().any(|child| child.id == id) {
        return Some(node.id.clone());
    }
    node.children.iter().find_map(|child| find_parent(child, id))
}

fn collect_descendants(node: &Node, ids: &mut Vec<String>) {
    for child in &node.children {
        ids.push(child.id.clone());
        collect_descendants(child, ids);
    }
}

/// Replay an already-validated scene event without fallible I/O or allocation
/// beyond the owned event payload. Duplicate-id validation happened at append.
fn replay_scene_event(scene: &mut Scene, event: EditorEvent) {
    match event {
        EditorEvent::SetScene(next) => *scene = next,
        EditorEvent::AddNode(node) => scene.root.children.push(node),
        EditorEvent::AddNodes(nodes) => scene.root.children.extend(nodes),
        EditorEvent::RemoveNode(id) => {
            scene.root.children.retain(|child| child.id != id);
        }
        EditorEvent::RemoveNodes(ids) => {
            scene.root.children.retain(|child| !ids.contains(&child.id));
        }
        EditorEvent::UpdateNode(id, node) => {
            if let Some(target) = scene.root.find_by_id_mut(&id) {
                *target = node;
            }
        }
        EditorEvent::UpdateNodes(nodes) => {
            for (id, node) in nodes {
                if let Some(target) = scene.root.find_by_id_mut(&id) {
                    *target = node;
                }
            }
        }
        EditorEvent::Reparent { child, parent } => {
            if let Some(node) = remove_child(&mut scene.root, &child) {
                insert_child(&mut scene.root, &parent, node);
            }
        }
        EditorEvent::Select(_) | EditorEvent::Undo | EditorEvent::Redo => {}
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
                if !next.contains_id(id) && id != "root" {
                    return Err(EditorRejection::UnknownId(id.clone()));
                }
            }
            next.selection = ids;
        }
        EditorEvent::SetScene(scene) => {
            let inverse = EditorEvent::SetScene(next.scene().clone());
            let forward = EditorEvent::SetScene(scene.clone());
            next.scene_base = Arc::new(scene);
            next.scene_delta = None;
            next.scene_cache = Arc::new(OnceLock::new());
            next.selection.retain(|id| next.scene_base.find(id).is_some());
            if record { push_history(&mut next, HistoryEntry { inverse, forward }); }
        }
        EditorEvent::AddNode(node) => {
            if !node.id.is_empty() && next.contains_id(&node.id) {
                return Err(EditorRejection::RootRemoval);
            }
            let inverse = EditorEvent::RemoveNode(node.id.clone());
            let forward = EditorEvent::AddNode(node.clone());
            next.push_scene_event(EditorEvent::AddNode(node));
            if record { push_history(&mut next, HistoryEntry { inverse, forward }); }
        }
        EditorEvent::RemoveNode(id) => {
            if id == "root" { return Err(EditorRejection::RootRemoval); }
            let removed = next.scene().find(&id).cloned()
                .ok_or_else(|| EditorRejection::UnknownId(id.clone()))?;
            let inverse = EditorEvent::AddNode(removed);
            let forward = EditorEvent::RemoveNode(id.clone());
            next.selection.retain(|selected| selected != &id);
            next.push_scene_event(EditorEvent::RemoveNode(id));
            if record { push_history(&mut next, HistoryEntry { inverse, forward }); }
        }
        EditorEvent::UpdateNode(id, node) => {
            let old = next.scene().find(&id).cloned()
                .ok_or_else(|| EditorRejection::UnknownId(id.clone()))?;
            let inverse = EditorEvent::UpdateNode(id.clone(), old);
            let forward = EditorEvent::UpdateNode(id.clone(), node.clone());
            next.push_scene_event(EditorEvent::UpdateNode(id, node));
            if record { push_history(&mut next, HistoryEntry { inverse, forward }); }
        }
        EditorEvent::UpdateNodes(nodes) => {
            let mut inverse = Vec::with_capacity(nodes.len());
            let mut forward = Vec::with_capacity(nodes.len());
            for (id, node) in &nodes {
                let old = next.scene().find(id).cloned()
                    .ok_or_else(|| EditorRejection::UnknownId(id.clone()))?;
                inverse.push((id.clone(), old));
                forward.push((id.clone(), node.clone()));
            }
            next.push_scene_event(EditorEvent::UpdateNodes(nodes));
            if record {
                push_history(&mut next, HistoryEntry {
                    inverse: EditorEvent::UpdateNodes(inverse),
                    forward: EditorEvent::UpdateNodes(forward),
                });
            }
        }
        EditorEvent::AddNodes(nodes) => {
            let mut ids = Vec::with_capacity(nodes.len());
            for node in &nodes {
                if node.id.is_empty() || next.contains_id(&node.id) {
                    return Err(EditorRejection::RootRemoval);
                }
                ids.push(node.id.clone());
            }
            if ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
                return Err(EditorRejection::RootRemoval);
            }
            let inverse = EditorEvent::RemoveNodes(ids);
            let forward = EditorEvent::AddNodes(nodes.clone());
            next.push_scene_event(EditorEvent::AddNodes(nodes));
            if record { push_history(&mut next, HistoryEntry { inverse, forward }); }
        }
        EditorEvent::RemoveNodes(ids) => {
            let mut removed = Vec::with_capacity(ids.len());
            for id in &ids {
                if id == "root" { return Err(EditorRejection::RootRemoval); }
                removed.push(next.scene().find(id).cloned()
                    .ok_or_else(|| EditorRejection::UnknownId(id.clone()))?);
            }
            let inverse = EditorEvent::AddNodes(removed);
            let forward = EditorEvent::RemoveNodes(ids.clone());
            next.selection.retain(|selected| !ids.contains(selected));
            next.push_scene_event(EditorEvent::RemoveNodes(ids));
            if record { push_history(&mut next, HistoryEntry { inverse, forward }); }
        }
        EditorEvent::Reparent { child, parent } => {
            if child == "root" || parent == child {
                return Err(EditorRejection::RootRemoval);
            }
            let node = next.scene().find(&child).cloned()
                .ok_or_else(|| EditorRejection::UnknownId(child.clone()))?;
            if parent != "root" && next.scene().find(&parent).is_none() {
                return Err(EditorRejection::UnknownId(parent.clone()));
            }
            let mut descendants = Vec::new();
            collect_descendants(&node, &mut descendants);
            if descendants.contains(&parent) {
                return Err(EditorRejection::RootRemoval);
            }
            let old_parent = find_parent(&next.scene().root, &child)
                .ok_or_else(|| EditorRejection::UnknownId(child.clone()))?;
            let inverse = EditorEvent::Reparent { child: child.clone(), parent: old_parent };
            let forward = EditorEvent::Reparent { child: child.clone(), parent: parent.clone() };
            next.push_scene_event(EditorEvent::Reparent { child, parent });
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
