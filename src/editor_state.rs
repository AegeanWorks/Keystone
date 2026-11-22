//! Stateful editor request handlers.
//!
//! `web_routes::dispatch` is deliberately a deterministic schema/echo surface
//! used by contract tests. This module owns real editor state — a scene, a
//! selection and undo/redo stacks — and mutates it in response to API calls.
//! Every mutation is snapshotted so the handlers are verifiable by `cargo test`.

use crate::error::{KeystoneError, Result};
use crate::scene::{Node, Scene};
use serde_json::{json, Value};

/// Live editor session behind the `/api/*` surface.
#[derive(Clone)]
pub struct EditorState {
    scene: Scene,
    selection: Vec<String>,
    undo: Vec<Scene>,
    redo: Vec<Scene>,
    revision: u64,
}

impl EditorState {
    pub fn new(scene: Scene) -> Self {
        Self { scene, selection: Vec::new(), undo: Vec::new(), redo: Vec::new(), revision: 0 }
    }

    pub fn scene(&self) -> &Scene { &self.scene }
    pub fn selection(&self) -> &[String] { &self.selection }
    pub fn revision(&self) -> u64 { self.revision }

    fn snapshot(&mut self) {
        self.undo.push(self.scene.clone());
        if self.undo.len() > 32 { self.undo.remove(0); }
        self.redo.clear();
        self.revision += 1;
    }

    /// Dispatch one stateful editor request.
    pub fn dispatch(&mut self, path: &str, method: &str, payload: Option<&Value>) -> Result<Value> {
        let family = path.trim_start_matches("/api/");
        let payload = payload.cloned().unwrap_or(Value::Null);
        match family {
            "scene" => self.scene_route(method, &payload),
            "selection" => self.selection_route(method, &payload),
            "node" => self.node_route(method, &payload),
            "history" => self.history_route(method, &payload),
            "scene-validation" => Ok(json!({
                "schema": 1,
                "valid": self.scene.root.validate_ids().is_ok(),
                "nodes": self.scene.nodes().len(),
                "revision": self.revision,
            })),
            _ => crate::web_routes::dispatch(path, method, Some(&payload)),
        }
    }

    fn scene_route(&mut self, method: &str, payload: &Value) -> Result<Value> {
        if method.eq_ignore_ascii_case("POST") {
            let document = payload.get("document")
                .ok_or_else(|| KeystoneError::invalid("scene POST needs a document"))?;
            let scene = Scene::from_json(document)?;
            self.snapshot();
            self.scene = scene;
        }
        Ok(json!({
            "schema": crate::schema::SCENE_SCHEMA_VERSION,
            "revision": self.revision,
            "document": self.scene.to_json(),
        }))
    }

    fn selection_route(&mut self, method: &str, payload: &Value) -> Result<Value> {
        if method.eq_ignore_ascii_case("POST") {
            let ids = payload.get("ids").and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("selection POST needs an ids array"))?
                .iter().map(|entry| entry.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| KeystoneError::invalid("selection ids must be strings")))
                .collect::<Result<Vec<String>>>()?;
            for id in &ids {
                if self.scene.find(id).is_none() {
                    return Err(KeystoneError::invalid(format!("unknown selection id: {id}")));
                }
            }
            self.selection = ids;
        }
        Ok(json!({"schema": 1, "revision": self.revision, "ids": self.selection}))
    }

    fn node_route(&mut self, method: &str, payload: &Value) -> Result<Value> {
        if !method.eq_ignore_ascii_case("POST") {
            return Ok(json!({"schema": 1, "revision": self.revision, "nodes": self.scene.nodes().len()}));
        }
        let action = payload.get("action").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("node POST needs an action"))?;
        self.snapshot();
        match action {
            "add" => {
                let node_payload = payload.get("node")
                    .ok_or_else(|| KeystoneError::invalid("node add needs a node document"))?;
                let node = Node::from_json(node_payload)?;
                self.scene.add(node)?;
            }
            "remove" => {
                let id = payload.get("id").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("node remove needs an id"))?;
                if id == "root" { return Err(KeystoneError::invalid("the scene root cannot be removed")); }
                let before = self.scene.root.children.len();
                self.scene.root.children.retain(|child| child.id != id);
                if self.scene.root.children.len() == before {
                    return Err(KeystoneError::invalid(format!("unknown node id: {id}")));
                }
                self.selection.retain(|selected| selected != id);
            }
            "update" => {
                let id = payload.get("id").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("node update needs an id"))?;
                let node_payload = payload.get("node")
                    .ok_or_else(|| KeystoneError::invalid("node update needs a node document"))?;
                let replacement = Node::from_json(node_payload)?;
                let target = self.scene.root.find_by_id_mut(id)
                    .ok_or_else(|| KeystoneError::invalid(format!("unknown node id: {id}")))?;
                *target = replacement;
            }
            other => return Err(KeystoneError::invalid(format!("unknown node action: {other}"))),
        }
        Ok(json!({
            "schema": 1, "revision": self.revision,
            "action": action, "nodes": self.scene.nodes().len(),
        }))
    }

    fn history_route(&mut self, method: &str, payload: &Value) -> Result<Value> {
        if method.eq_ignore_ascii_case("POST") {
            let action = payload.get("action").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("history POST needs an action"))?;
            match action {
                "undo" => {
                    let previous = self.undo.pop()
                        .ok_or_else(|| KeystoneError::invalid("nothing to undo"))?;
                    self.redo.push(self.scene.clone());
                    self.scene = previous;
                    self.revision += 1;
                }
                "redo" => {
                    let next = self.redo.pop()
                        .ok_or_else(|| KeystoneError::invalid("nothing to redo"))?;
                    self.undo.push(self.scene.clone());
                    self.scene = next;
                    self.revision += 1;
                }
                other => return Err(KeystoneError::invalid(format!("unknown history action: {other}"))),
            }
        }
        Ok(json!({
            "schema": 1, "revision": self.revision,
            "undo_depth": self.undo.len(), "redo_depth": self.redo.len(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math3d::Vec3;
    use crate::scene::Transform;

    fn node(id: &str) -> Value {
        crate::scene::Node::new(id).with_id(id).unwrap().to_json()
    }

    #[test]
    fn scene_and_selection_routes_mutate_state() {
        let mut state = EditorState::new(Scene::new("demo"));
        let initial = state.dispatch("/api/scene", "GET", None).unwrap();
        assert_eq!(initial["revision"], 0);

        let added = state.dispatch("/api/node", "POST", Some(&json!({
            "action": "add", "node": node("cube-1"),
        }))).unwrap();
        assert_eq!(added["nodes"], 2, "root plus the added node");
        assert_eq!(state.revision(), 1);

        let selected = state.dispatch("/api/selection", "POST", Some(&json!({
            "ids": ["cube-1"],
        }))).unwrap();
        assert_eq!(selected["ids"][0], "cube-1");
        assert!(state.dispatch("/api/selection", "POST", Some(&json!({
            "ids": ["missing"],
        }))).is_err());

        let scene = state.dispatch("/api/scene", "GET", None).unwrap();
        assert_eq!(scene["revision"], 1);
        assert_eq!(scene["document"]["root"]["children"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn undo_and_redo_restore_the_scene() {
        let mut state = EditorState::new(Scene::new("demo"));
        state.dispatch("/api/node", "POST", Some(&json!({
            "action": "add", "node": node("cube-1"),
        }))).unwrap();
        assert_eq!(state.scene().nodes().len(), 2);

        state.dispatch("/api/history", "POST", Some(&json!({"action": "undo"}))).unwrap();
        assert_eq!(state.scene().nodes().len(), 1);

        state.dispatch("/api/history", "POST", Some(&json!({"action": "redo"}))).unwrap();
        assert_eq!(state.scene().nodes().len(), 2);
        assert!(state.dispatch("/api/history", "POST", Some(&json!({"action": "undo"}))).is_ok());
    }

    #[test]
    fn node_update_and_remove_are_stateful() {
        let mut state = EditorState::new(Scene::new("demo"));
        let mut cube = Node::new("cube").with_id("cube-1").unwrap();
        cube.transform = Transform::with_position(Vec3::new(1.0, 0.0, 0.0)).unwrap();
        state.dispatch("/api/node", "POST", Some(&json!({
            "action": "add", "node": cube.to_json(),
        }))).unwrap();

        let mut moved = Node::new("cube").with_id("cube-1").unwrap();
        moved.transform = Transform::with_position(Vec3::new(5.0, 0.0, 0.0)).unwrap();
        state.dispatch("/api/node", "POST", Some(&json!({
            "action": "update", "id": "cube-1", "node": moved.to_json(),
        }))).unwrap();
        assert_eq!(state.scene().find("cube-1").unwrap().transform.position.x, 5.0);

        state.dispatch("/api/node", "POST", Some(&json!({
            "action": "remove", "id": "cube-1",
        }))).unwrap();
        assert!(state.scene().find("cube-1").is_none());
        assert!(state.dispatch("/api/node", "POST", Some(&json!({
            "action": "remove", "id": "root",
        }))).is_err());
    }

    #[test]
    fn unknown_routes_keep_the_existing_contract() {
        let mut state = EditorState::new(Scene::new("demo"));
        let result = state.dispatch("/api/material", "GET", None).unwrap();
        assert_eq!(result["route"], "material");
        assert!(state.dispatch("/api/nope", "GET", None).is_err());
    }
}
