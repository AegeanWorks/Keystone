//! Imperative shell for editor requests. All decisions live in `editor_core`;
//! this module only parses JSON (I/O edge), applies events and renders results.

use crate::editor_core::{apply, EditorCoreState, EditorEvent, EditorRejection};
use crate::editor_snapping::SnapSettings;
use crate::math3d::{Quat, Vec3};
use crate::error::{KeystoneError, Result};
use crate::scene::Scene;
use serde_json::{json, Value};

fn vector(value: &Value, key: &str) -> Result<Vec3> {
    let array = value.get(key).and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid(format!("transform {key} must be an array")))?;
    if array.len() != 3 {
        return Err(KeystoneError::invalid(format!("transform {key} must have three values")));
    }
    let numbers = array.iter().map(|entry| entry.as_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(|| KeystoneError::invalid(format!("transform {key} must be finite")))
    ).collect::<Result<Vec<_>>>()?;
    Ok(Vec3::new(numbers[0], numbers[1], numbers[2]))
}

fn remap_tree(node: &crate::scene::Node, root_id: &str) -> crate::scene::Node {
    let mut copy = node.clone();
    copy.id = root_id.to_string();
    copy.name = format!("{} copy", node.name);
    for (index, child) in node.children.iter().enumerate() {
        copy.children[index] = remap_tree(child, &format!("{root_id}-{index}"));
    }
    copy
}

fn collect_ids(node: &crate::scene::Node, ids: &mut Vec<String>) {
    ids.push(node.id.clone());
    for child in &node.children {
        collect_ids(child, ids);
    }
}

fn duplicate_nodes(scene: &Scene, ids: &[String]) -> Result<Vec<crate::scene::Node>> {
    let mut copies = Vec::with_capacity(ids.len());
    for id in ids {
        let source = scene.find(id)
            .ok_or_else(|| KeystoneError::invalid(format!("unknown duplicate id: {id}")))?;
        let mut attempt = 1u64;
        loop {
            let root = if attempt == 1 {
                format!("{id}-copy")
            } else {
                format!("{id}-copy-{attempt}")
            };
            let copy = remap_tree(source, &root);
            let mut generated = Vec::new();
            collect_ids(&copy, &mut generated);
            let collision = generated.iter().any(|candidate| {
                scene.find(candidate).is_some()
                    || copies.iter().any(|existing| {
                        let mut existing_ids = Vec::new();
                        collect_ids(existing, &mut existing_ids);
                        existing_ids.contains(candidate)
                    })
            });
            if !collision {
                copies.push(copy);
                break;
            }
            attempt += 1;
        }
    }
    Ok(copies)
}

fn transform_event(scene: &Scene, selection: &[String], payload: &Value) -> Result<EditorEvent> {
    let ids = match payload.get("ids") {
        Some(value) => value.as_array()
            .ok_or_else(|| KeystoneError::invalid("transform ids must be an array"))?
            .iter().map(|entry| entry.as_str()
                .map(str::to_string)
                .ok_or_else(|| KeystoneError::invalid("transform ids must be strings")))
            .collect::<Result<Vec<_>>>()?,
        None => selection.to_vec(),
    };
    let operation = payload.get("operation").and_then(Value::as_str)
        .ok_or_else(|| KeystoneError::invalid("transform needs an operation"))?;
    let snap = payload.get("snap").map(SnapSettings::from_json).transpose()?;
    let mut updates = Vec::with_capacity(ids.len());
    for id in ids {
        let mut node = scene.find(&id).cloned()
            .ok_or_else(|| KeystoneError::invalid(format!("unknown transform id: {id}")))?;
        let mut transform = node.transform;
        match operation {
            "translate" => {
                let delta = vector(payload, "value")?;
                transform.position = transform.position + delta;
            }
            "scale" => {
                let factor = vector(payload, "value")?;
                transform.scale = Vec3::new(
                    transform.scale.x * factor.x,
                    transform.scale.y * factor.y,
                    transform.scale.z * factor.z,
                );
            }
            "rotate" => {
                let axis = vector(payload, "axis")?;
                if axis.length_squared() < 1e-12 {
                    return Err(KeystoneError::invalid("transform rotation axis must be non-zero"));
                }
                let degrees = payload.get("degrees").and_then(Value::as_f64)
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| KeystoneError::invalid("transform degrees must be finite"))?;
                let rotation = Quat::from_axis_angle(axis, degrees.to_radians())?;
                transform.rotation = (rotation * transform.rotation).normalized()?;
            }
            other => return Err(KeystoneError::invalid(format!("unknown transform operation: {other}"))),
        }
        if let Some(settings) = &snap {
            transform.position = settings.snap_position(transform.position)?;
            transform.rotation = settings.snap_quaternion(transform.rotation)?;
            transform.scale = settings.snap_scale(transform.scale)?;
        }
        transform.position.require_finite("transformed position")?;
        transform.scale.require_finite("transformed scale")?;
        transform.rotation.require_finite("transformed rotation")?;
        node.transform = transform;
        updates.push((id, node));
    }
    Ok(EditorEvent::UpdateNodes(updates))
}

/// Live editor session behind the `/api/*` surface.
#[derive(Clone)]
pub struct EditorState {
    core: EditorCoreState,
    pub viewport: crate::editor_authoring::ViewportCamera,
    pub gizmo_mode: crate::editor_authoring::GizmoMode,
    pub graph: crate::node_graph_editor::NodeGraph,
    pub graph_history: crate::node_graph_editor::GraphHistory,
    pub interaction: crate::editor_interaction::EditorInteraction,
}

impl EditorState {
    pub fn new(scene: Scene) -> Self {
        Self {
            core: EditorCoreState::new(scene),
            viewport: crate::editor_authoring::ViewportCamera::default(),
            gizmo_mode: crate::editor_authoring::GizmoMode::Translate, // aikit:allow-secret -- Rust module path, not a credential
            graph: crate::node_graph_editor::NodeGraph::new(),
            graph_history: crate::node_graph_editor::GraphHistory::new(
                crate::node_graph_editor::NodeGraph::new()),
            interaction: crate::editor_interaction::EditorInteraction::new(
                crate::node_graph_editor::NodeGraph::new()),
        }
    }

    pub fn scene(&self) -> &Scene { self.core.scene() }
    pub fn selection(&self) -> &[String] { self.core.selection() }
    pub fn revision(&self) -> u64 { self.core.revision() }

    fn commit(&mut self, event: EditorEvent) -> Result<()> {
        self.core = apply(&self.core, event)
            .map_err(|rejection: EditorRejection| KeystoneError::invalid(rejection.message()))?;
        Ok(())
    }

    fn event_for(path: &str, method: &str, payload: &Value) -> Result<Option<EditorEvent>> {
        let family = path.trim_start_matches("/api/");
        if !method.eq_ignore_ascii_case("POST") { return Ok(None); }
        match family {
            "scene" => {
                let document = payload.get("document")
                    .ok_or_else(|| KeystoneError::invalid("scene POST needs a document"))?;
                Ok(Some(EditorEvent::SetScene(Scene::from_json(document)?)))
            }
            "selection" => {
                let ids = payload.get("ids").and_then(Value::as_array)
                    .ok_or_else(|| KeystoneError::invalid("selection POST needs an ids array"))?
                    .iter().map(|entry| entry.as_str()
                        .map(str::to_string)
                        .ok_or_else(|| KeystoneError::invalid("selection ids must be strings")))
                    .collect::<Result<Vec<String>>>()?;
                Ok(Some(EditorEvent::Select(ids)))
            }
            "node" => {
                let action = payload.get("action").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("node POST needs an action"))?;
                match action {
                    "add" | "update" => {
                        let node_value = payload.get("node")
                            .ok_or_else(|| KeystoneError::invalid("node POST needs a node document"))?;
                        let mut node = crate::scene::Node::from_json(node_value)?;
                        if let Some(snap_value) = payload.get("snap") {
                            let settings = SnapSettings::from_json(snap_value)?;
                            node.transform.position = settings.snap_position(node.transform.position)?;
                            node.transform.rotation = settings.snap_quaternion(node.transform.rotation)?;
                            node.transform.scale = settings.snap_scale(node.transform.scale)?;
                        }
                        if action == "add" {
                            Ok(Some(EditorEvent::AddNode(node)))
                        } else {
                            let id = payload.get("id").and_then(Value::as_str)
                                .ok_or_else(|| KeystoneError::invalid("node update needs an id"))?;
                            Ok(Some(EditorEvent::UpdateNode(id.to_string(), node)))
                        }
                    }
                    "remove" => {
                        let id = payload.get("id").and_then(Value::as_str)
                            .ok_or_else(|| KeystoneError::invalid("node remove needs an id"))?;
                        Ok(Some(EditorEvent::RemoveNode(id.to_string())))
                    }
                    other => Err(KeystoneError::invalid(format!("unknown node action: {other}"))),
                }
            }
            "history" => {
                let action = payload.get("action").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("history POST needs an action"))?;
                match action {
                    "undo" => Ok(Some(EditorEvent::Undo)),
                    "redo" => Ok(Some(EditorEvent::Redo)),
                    other => Err(KeystoneError::invalid(format!("unknown history action: {other}"))),
                }
            }
            _ => Ok(None),
        }
    }

    /// Dispatch one stateful editor request.
    pub fn dispatch(&mut self, path: &str, method: &str, payload: Option<&Value>) -> Result<Value> {
        let payload = payload.cloned().unwrap_or(Value::Null);
        let family = path.trim_start_matches("/api/");
        if family == "transform" && method.eq_ignore_ascii_case("POST") {
            let event = transform_event(self.core.scene(), self.selection(), &payload)?;
            self.commit(event)?;
            return Ok(json!({
                "schema": 1,
                "revision": self.revision(),
                "nodes": self.scene().nodes().len(),
            }));
        }
        if family == "node" && method.eq_ignore_ascii_case("POST")
            && payload.get("action").and_then(Value::as_str) == Some("reparent")
        {
            let child = payload.get("id").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("reparent needs an id"))?.to_string();
            let parent = payload.get("parent").and_then(Value::as_str)
                .unwrap_or("root").to_string();
            self.commit(EditorEvent::Reparent { child, parent })?;
            return Ok(json!({
                "schema": 1,
                "revision": self.revision(),
                "nodes": self.scene().nodes().len(),
            }));
        }
        if family == "node" && method.eq_ignore_ascii_case("POST")
            && payload.get("action").and_then(Value::as_str) == Some("delete")
        {
            let ids = match payload.get("ids") {
                Some(value) => value.as_array()
                    .ok_or_else(|| KeystoneError::invalid("delete ids must be an array"))?
                    .iter().map(|entry| entry.as_str()
                        .map(str::to_string)
                        .ok_or_else(|| KeystoneError::invalid("delete ids must be strings")))
                    .collect::<Result<Vec<_>>>()?,
                None => self.selection().to_vec(),
            };
            self.commit(EditorEvent::RemoveNodes(ids))?;
            return Ok(json!({
                "schema": 1,
                "revision": self.revision(),
                "nodes": self.scene().nodes().len(),
            }));
        }
        if family == "node" && method.eq_ignore_ascii_case("POST")
            && payload.get("action").and_then(Value::as_str) == Some("duplicate")
        {
            let ids = match payload.get("ids") {
                Some(value) => value.as_array()
                    .ok_or_else(|| KeystoneError::invalid("duplicate ids must be an array"))?
                    .iter().map(|entry| entry.as_str()
                        .map(str::to_string)
                        .ok_or_else(|| KeystoneError::invalid("duplicate ids must be strings")))
                    .collect::<Result<Vec<_>>>()?,
                None => self.selection().to_vec(),
            };
            let copies = duplicate_nodes(self.core.scene(), &ids)?;
            self.commit(EditorEvent::AddNodes(copies))?;
            return Ok(json!({
                "schema": 1,
                "revision": self.revision(),
                "nodes": self.scene().nodes().len(),
            }));
        }
        if family == "viewport" {
            if method.eq_ignore_ascii_case("POST") {
                let target = match payload.get("target") {
                    Some(Value::Array(values)) if values.len() == 3 => {
                        let numbers: Result<Vec<f64>> = values.iter().map(|value| value.as_f64()
                            .ok_or_else(|| KeystoneError::invalid("viewport target must be numeric"))
                        ).collect();
                        let numbers = numbers?;
                        crate::math3d::Vec3::new(numbers[0], numbers[1], numbers[2])
                    }
                    Some(_) => return Err(KeystoneError::invalid("viewport target needs three numbers")),
                    None => self.viewport.target,
                };
                let number = |key: &str, fallback: f64| payload.get(key)
                    .and_then(Value::as_f64).unwrap_or(fallback);
                self.viewport = crate::editor_authoring::ViewportCamera::new(
                    target, number("distance", self.viewport.distance),
                    number("yaw", self.viewport.yaw), number("pitch", self.viewport.pitch),
                    number("fov_y_degrees", self.viewport.fov_y_degrees),
                )?;
            }
            let mut report = self.viewport.report();
            report["schema"] = json!(1);
            return Ok(report);
        }
        if family == "gizmo" {
            if method.eq_ignore_ascii_case("POST") {
                let mode = payload.get("mode").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("gizmo POST needs a mode"))?;
                self.gizmo_mode = crate::editor_authoring::GizmoMode::from_str(mode)?;
            }
            let handles = self.projected_gizmo(320, 240)?;
            return Ok(json!({
                "schema": 1, "mode": self.gizmo_mode.as_str(),
                "handles": handles.iter().map(|handle| handle.report()).collect::<Vec<_>>(),
            }));
        }
        if family == "editor-interaction" {
            if method.eq_ignore_ascii_case("POST") {
                let action = payload.get("action").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("interaction POST needs an action"))?;
                let number = |key: &str| payload.get(key).and_then(Value::as_f64)
                    .ok_or_else(|| KeystoneError::invalid(format!("interaction needs {key}")));
                match action {
                    "pointer" => {
                        let phase = payload.get("phase").and_then(Value::as_str)
                            .ok_or_else(|| KeystoneError::invalid("pointer needs a phase"))?;
                        let phase = match phase {
                            "down" => crate::editor_interaction::PointerPhase::Down,
                            "move" => crate::editor_interaction::PointerPhase::Move,
                            "up" => crate::editor_interaction::PointerPhase::Up,
                            other => return Err(KeystoneError::invalid(format!("unknown phase: {other}"))),
                        };
                        let button = if payload.get("button").and_then(Value::as_str) == Some("right") {
                            crate::editor_interaction::PointerButton::Right
                        } else { crate::editor_interaction::PointerButton::Left };
                        let event = crate::editor_interaction::PointerEvent::new(
                            phase, button, number("x")?, number("y")?)?;
                        self.interaction.pointer(&event)?;
                    }
                    "property" => {
                        let id = payload.get("id").and_then(Value::as_str)
                            .ok_or_else(|| KeystoneError::invalid("property needs an id"))?;
                        let key = payload.get("key").and_then(Value::as_str)
                            .ok_or_else(|| KeystoneError::invalid("property needs a key"))?;
                        let value = payload.get("value").and_then(Value::as_str).unwrap_or("");
                        self.interaction.set_property(id, key, value)?;
                    }
                    "undo" => self.interaction.undo()?,
                    "redo" => self.interaction.redo()?,
                    other => return Err(KeystoneError::invalid(format!("unknown interaction action: {other}"))),
                }
                self.graph = self.interaction.graph().clone();
                self.graph_history = self.interaction.history().clone();
            }
            return Ok(self.interaction.report());
        }
        if family == "node-graph" {
            if method.eq_ignore_ascii_case("POST") {
                let action = payload.get("action").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("node-graph POST needs an action"))?;
                let edit = match action {
                    "add" => {
                        let id = payload.get("id").and_then(Value::as_str)
                            .ok_or_else(|| KeystoneError::invalid("node add needs an id"))?;
                        let kind = payload.get("kind").and_then(Value::as_str)
                            .ok_or_else(|| KeystoneError::invalid("node add needs a kind"))?;
                        let number = |key: &str| payload.get(key).and_then(Value::as_f64).unwrap_or(0.0);
                        crate::node_graph_editor::GraphEdit::AddNode(
                            crate::node_graph_editor::GraphNode::new(
                                id, crate::node_graph_editor::NodeKind::from_str(kind)?,
                                [number("x"), number("y")])?)
                    }
                    "remove" => {
                        let id = payload.get("id").and_then(Value::as_str)
                            .ok_or_else(|| KeystoneError::invalid("node remove needs an id"))?;
                        crate::node_graph_editor::GraphEdit::RemoveNode(id.to_string())
                    }
                    "undo" => { self.graph_history.undo()?; return Ok(self.graph_history.report()); }
                    "redo" => { self.graph_history.redo()?; return Ok(self.graph_history.report()); }
                    other => return Err(KeystoneError::invalid(format!("unknown graph action: {other}"))),
                };
                self.graph_history.apply(edit)?;
                self.graph = self.graph_history.current().clone();
            }
            return Ok(json!({
                "schema": 1, "graph": self.graph.report(),
                "history": self.graph_history.report(),
            }));
        }
        if matches!(family, "inspector" | "timeline" | "asset-browser") {
            let transform = self.selection().first()
                .and_then(|id| self.scene().root.find_by_name(id))
                .map(|node| node.transform.clone())
                .unwrap_or_default();
            let mut frame = crate::editor_widgets::WidgetFrame::empty();
            frame.rows = crate::editor_widgets::inspector_rows(&transform, None)?;
            return Ok(json!({
                "schema": 1, "route": family, "widgets": frame.report(),
            }));
        }
        if let Some(event) = Self::event_for(path, method, &payload)? {
            self.commit(event)?;
        }
        Ok(match family {
            "scene" => json!({
                "schema": crate::schema::SCENE_SCHEMA_VERSION,
                "revision": self.revision(),
                "document": self.scene().to_json(),
            }),
            "selection" => json!({
                "schema": 1, "revision": self.revision(), "ids": self.selection(),
            }),
            "node" => json!({
                "schema": 1, "revision": self.revision(), "nodes": self.scene().nodes().len(),
            }),
            "history" => json!({
                "schema": 1, "revision": self.revision(),
                "undo_depth": self.core.undo_depth(), "redo_depth": self.core.redo_depth(),
            }),
            "scene-validation" => json!({
                "schema": 1,
                "valid": self.scene().root.validate_ids().is_ok(),
                "nodes": self.scene().nodes().len(),
                "revision": self.revision(),
            }),
            _ => crate::web_routes::dispatch(path, method, Some(&payload))?,
        })
    }

    /// Project the selected node's gizmo into viewport pixels.
    pub fn projected_gizmo(
        &self, width: usize, height: usize,
    ) -> Result<Vec<crate::editor_authoring::GizmoHandle>> {
        let transform = self.selection().first()
            .and_then(|id| self.scene().root.find_by_name(id))
            .map(|node| node.transform.clone())
            .unwrap_or_default();
        crate::editor_authoring::gizmo_handles(
            &self.viewport, self.gizmo_mode, &transform, width, height)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "revision": self.revision(),
            "selection": self.selection(), "nodes": self.scene().nodes().len(),
            "viewport": self.viewport.report(),
            "graph": self.graph.report(),
            "graph_history": self.graph_history.report(),
            "interaction": self.interaction.report(),
            "status": crate::editor_authoring::EditorStatusSnapshot::new(
                self.revision(), self.core.undo_depth(), self.core.redo_depth(),
                self.selection().len(),
            ).report(),
        })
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
        let mut cube = crate::scene::Node::new("cube").with_id("cube-1").unwrap();
        cube.transform = Transform::with_position(Vec3::new(1.0, 0.0, 0.0)).unwrap();
        state.dispatch("/api/node", "POST", Some(&json!({
            "action": "add", "node": cube.to_json(),
        }))).unwrap();

        let mut moved = crate::scene::Node::new("cube").with_id("cube-1").unwrap();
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

    #[cfg(feature = "window")]
    #[test]
    fn native_window_opens_when_display_exists() {
        let config = crate::window_surface::WindowConfig::new("Keystone Test", 320, 240).unwrap();
        let Some(window) = crate::window_surface::NativeWindow::new(&config) else {
            println!("no display available; skipping native window check");
            return;
        };
        assert_eq!(window.title(), "Keystone Test".to_string());
        window.request_redraw();
    }
}
