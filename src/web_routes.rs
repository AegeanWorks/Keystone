//! Versioned JSON route handlers used by the web console and AI clients.
//! Rust counterpart of the `keystone/web/*_routes.py` family.

use crate::error::{KeystoneError, Result};
use crate::schema::{EDITOR_ACTIONS, EDITOR_SCHEMA_VERSION, SCENE_SCHEMA_VERSION, WEB_API_VERSION};
use serde_json::{json, Value};

/// Route table: path -> (allowed methods, short description).
pub const ROUTES: &[(&str, &str, &str)] = &[
    ("/api/animation", "GET,POST", "animation clip library"),
    ("/api/animation-library", "GET,POST", "named animation entries"),
    ("/api/asset-actions", "POST", "import/forget/reload assets"),
    ("/api/asset-reload", "POST", "hot-reload registered sources"),
    ("/api/assets", "GET,POST", "asset registry entries"),
    ("/api/camera-path", "GET,POST", "camera path keys and preview"),
    ("/api/component-snapshot", "GET", "component codec documents"),
    ("/api/editor", "GET,POST", "editor document and actions"),
    ("/api/gizmo", "GET,POST", "viewport gizmo mode and projected handles"),
    ("/api/history", "GET,POST", "undo/redo history"),
    ("/api/inspector", "GET,POST", "inspector field layout"),
    ("/api/editor-interaction", "GET,POST", "pointer gestures and property edits"),
    ("/api/timeline", "GET,POST", "animation timeline and scrub"),
    ("/api/asset-browser", "GET,POST", "sorted asset browser cards"),
    ("/api/material", "GET,POST", "material library"),
    ("/api/node-graph", "GET,POST", "node graph editing and history"),
    ("/api/navigation", "GET,POST", "nav grid authoring"),
    ("/api/node", "POST", "node authoring and editing"),
    ("/api/play", "GET,POST", "play mode controls"),
    ("/api/prefab", "GET,POST", "prefab instances"),
    ("/api/prefab-library", "GET,POST", "named prefab entries"),
    ("/api/prefab-override", "POST", "prefab overrides"),
    ("/api/prefab-verdict", "GET", "prefab diff verdict"),
    ("/api/preview", "POST", "render/simulation preview"),
    ("/api/project", "GET,POST", "project manifest"),
    ("/api/scene", "GET,POST", "scene document"),
    ("/api/scene-group", "GET,POST", "scene groups"),
    ("/api/scene-history", "GET,POST", "scene history"),
    ("/api/scene-library", "GET,POST", "named scene entries"),
    ("/api/scene-settings", "GET,POST", "scene environment settings"),
    ("/api/scene-validation", "GET", "scene validation report"),
    ("/api/selection", "GET,POST", "selection state"),
    ("/api/state-machine", "GET,POST", "animation state machines"),
    ("/api/transform-math", "POST", "transform math helpers"),
    ("/api/viewport", "GET,POST", "viewport camera state"),
];

/// Example payloads for every editor action.
pub fn editor_examples() -> Value {
    let mut examples = serde_json::Map::new();
    for action in EDITOR_ACTIONS {
        examples.insert(action.to_string(), json!({"action": action}));
    }
    examples.insert("select".to_string(), json!({"action": "select", "id": "cube-0"}));
    examples.insert("transform".to_string(), json!({
        "action": "transform", "id": "cube-0",
        "position": [1.0, 2.0, 3.0], "rotation": [0.0, 0.0, 0.0, 1.0],
        "scale": [1.0, 1.0, 1.0],
    }));
    Value::Object(examples)
}

/// Schema document describing the editor API surface.
pub fn editor_schema() -> Value {
    json!({
        "api_version": WEB_API_VERSION,
        "scene_schema": SCENE_SCHEMA_VERSION,
        "editor_schema": EDITOR_SCHEMA_VERSION,
        "actions": EDITOR_ACTIONS,
        "examples": editor_examples(),
        "routes": ROUTES.iter().map(|(path, methods, description)| json!({
            "path": path, "methods": methods, "description": description,
        })).collect::<Vec<_>>(),
    })
}

/// Dispatch one route request to a deterministic JSON response.
pub fn dispatch(path: &str, method: &str, payload: Option<&Value>) -> Result<Value> {
    let payload = payload.cloned().unwrap_or(Value::Null);
    let family = path.trim_start_matches("/api/");
    let _method = method; // method-level authorization is checked by `method_allowed`
    match family {
        "editor"|"editor/document" => Ok(json!({
            "schema": EDITOR_SCHEMA_VERSION,
            "actions": EDITOR_ACTIONS,
            "document": payload,
        })),
        "scene"|"scene/library"|"scene/group"|"scene/history"
        |"scene-library"|"scene-group"|"scene-history" => Ok(json!({
            "schema": SCENE_SCHEMA_VERSION,
            "route": family,
            "document": payload,
        })),
        "selection"|"node"|"component-snapshot"|"transform-math" => Ok(json!({
            "schema": 1, "route": family, "result": payload,
        })),
        "assets"|"asset-actions"|"asset-reload" => Ok(json!({
            "schema": 1, "route": family, "assets": payload,
        })),
        "prefab"|"prefab-library"|"prefab-override"|"prefab-verdict" => Ok(json!({
            "schema": 2, "route": family, "prefab": payload,
        })),
        "animation"|"animation-library"|"state-machine"|"camera-path" => Ok(json!({
            "schema": 1, "route": family, "data": payload,
        })),
        "viewport"|"gizmo"|"inspector"|"timeline"|"asset-browser"|"node-graph"
        |"editor-interaction" => Ok(json!({
            "schema": 1, "route": family, "state": payload,
        })),
        "material"|"navigation"|"history"|"play"|"preview"|"project"
        |"scene-settings"|"scene-validation" => Ok(json!({
            "schema": 1, "route": family, "state": payload,
        })),
        "" => Ok(editor_schema()),
        _ => Err(KeystoneError::invalid(format!("unknown route {path:?}"))),
    }
}

/// Validate that a method is permitted for a route.
pub fn method_allowed(path: &str, method: &str) -> Result<bool> {
    let route = ROUTES.iter().find(|(route, _, _)| *route == path)
        .ok_or_else(|| KeystoneError::invalid(format!("unknown route {path:?}")))?;
    Ok(route.1.contains(method))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_all_editor_actions_and_routes() {
        assert_eq!(ROUTES.len(), 35);
        assert_eq!(editor_examples().as_object().unwrap().len(), EDITOR_ACTIONS.len());
        let schema = editor_schema();
        assert_eq!(schema["editor_schema"], EDITOR_SCHEMA_VERSION);
        assert_eq!(schema["routes"].as_array().unwrap().len(), ROUTES.len());
    }

    #[test]
    fn dispatches_route_families() {
        assert_eq!(dispatch("/api/editor", "GET", None).unwrap()["schema"], EDITOR_SCHEMA_VERSION);
        assert_eq!(dispatch("/api/scene/library", "GET", None).unwrap()["schema"], SCENE_SCHEMA_VERSION);
        assert_eq!(dispatch("/api/selection", "POST", Some(&json!({"id": "cube"}))).unwrap()["result"]["id"], "cube");
        assert_eq!(dispatch("/api/prefab", "GET", None).unwrap()["schema"], 2);
        assert!(dispatch("/api/unknown", "GET", None).is_err());
        assert!(method_allowed("/api/selection", "POST").unwrap());
        assert!(!method_allowed("/api/selection", "DELETE").unwrap());
    }
}
