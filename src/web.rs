//! Minimal JSON web console (Rust counterpart of `keystone/web/*`).

use crate::error::{KeystoneError, Result};
use crate::headless::run_simulation;
use crate::input::ActionState;
use crate::plugin::GameModule;
use crate::schema::{WEB_API_VERSION, SCENE_SCHEMA_VERSION, EDITOR_SCHEMA_VERSION};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

pub const ENDPOINTS: &[&str] = &[
    "/api", "/api/health", "/api/describe", "/api/scene",
    "/api/inspector", "/api/editor", "/api/simulate",
];

/// A deterministic request/response handler; no threads or sockets needed.
pub struct WebApi<G: GameModule> {
    pub game: G,
}

impl<G: GameModule> WebApi<G> {
    pub fn new(game: G) -> Self { Self { game } }

    /// Dispatch one request to a JSON response `(status, body)`.
    pub fn handle(&mut self, method: &str, path: &str, body: Option<&Value>) -> Result<(u16, Value)> {
        match (method, path) {
            ("GET", "/api") | ("GET", "/api/health") => Ok((200, self.root())),
            ("GET", "/api/describe") => Ok((200, crate::plugin::describe_game(&self.game, false)?)),
            ("GET", "/api/scene") => Ok((200, self.scene())),
            ("GET", "/api/inspector") => Ok((200, self.inspector())),
            ("GET", "/api/editor") => Ok((200, self.editor())),
            ("POST", "/api/simulate") => self.simulate(body),
            _ => Ok((404, json!({"error": "unknown endpoint", "path": path}))),
        }
    }

    fn root(&self) -> Value {
        json!({
            "schema": 1,
            "api_version": WEB_API_VERSION,
            "scene_schema": SCENE_SCHEMA_VERSION,
            "endpoints": ENDPOINTS,
        })
    }

    fn scene(&self) -> Value {
        let scene = self.game.build_scene().unwrap_or_default();
        json!({"schema": SCENE_SCHEMA_VERSION, "scene": scene.to_json()})
    }

    fn inspector(&self) -> Value {
        let scene = self.game.build_scene().unwrap_or_default();
        let nodes: Vec<Value> = scene.nodes().iter().map(|node| json!({
            "id": node.id, "name": node.name, "layer": node.layer,
            "visible": node.visible, "tags": node.tags.iter().collect::<Vec<_>>(),
        })).collect();
        json!({"schema": 1, "nodes": nodes})
    }

    fn editor(&self) -> Value {
        json!({"schema": EDITOR_SCHEMA_VERSION, "actions": crate::schema::EDITOR_ACTIONS})
    }

    fn simulate(&mut self, body: Option<&Value>) -> Result<(u16, Value)> {
        let payload = body.ok_or_else(|| KeystoneError::invalid("simulate needs a JSON body"))?;
        let frames = payload.get("frames").and_then(Value::as_u64).unwrap_or(1) as usize;
        let actions = match payload.get("actions") {
            None => Vec::new(),
            Some(Value::Array(items)) => items.iter().map(ActionState::from_json).collect::<Result<Vec<_>>>()?,
            _ => return Err(KeystoneError::invalid("simulate actions must be a list")),
        };
        let report = run_simulation(&mut self.game, frames, &actions, 1.0 / 60.0, false)?;
        Ok((200, report))
    }
}

/// Serve one HTTP request over a connected stream.
pub fn serve_stream<G: GameModule>(stream: &mut TcpStream, api: &mut WebApi<G>) -> Result<()> {
    let mut buffer = [0u8; 8192];
    let count = stream.read(&mut buffer)?;
    let request = String::from_utf8_lossy(&buffer[..count]);
    let mut lines = request.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/").split('?').next().unwrap_or("/");
    let body = if method == "POST" {
        let raw = lines.last().unwrap_or("");
        serde_json::from_str(raw).ok()
    } else { None };
    let (status, payload) = api.handle(method, path, body.as_ref())?;
    let body_text = serde_json::to_string(&payload)?;
    let reason = if status == 200 { "OK" } else { "Not Found" };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body_text}",
        body_text.len()
    );
    stream.write_all(response.as_bytes())?;
    Ok(())
}

/// Bind a listener; the caller owns the accept loop.
pub fn bind(addr: &str) -> Result<TcpListener> {
    TcpListener::bind(addr).map_err(KeystoneError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Scene;

    struct Demo;
    impl GameModule for Demo {
        fn name(&self) -> &str { "demo" }
        fn build_scene(&self) -> Result<Scene> { Ok(Scene::new("demo")) }
        fn update(&mut self, _dt: f64, _actions: &ActionState) -> Result<()> { Ok(()) }
        fn snapshot(&self) -> Value { json!({"time": 0.0}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "demo".to_string() }
    }

    #[test]
    fn dispatches_api_routes() {
        let mut api = WebApi::new(Demo);
        let (status, root) = api.handle("GET", "/api", None).unwrap();
        assert_eq!(status, 200);
        assert_eq!(root["api_version"], WEB_API_VERSION);
        assert_eq!(root["endpoints"].as_array().unwrap().len(), 7);
        assert_eq!(api.handle("GET", "/api/describe", None).unwrap().1["game"], "demo");
        assert_eq!(api.handle("GET", "/api/inspector", None).unwrap().1["schema"], 1);
        assert_eq!(api.handle("GET", "/api/editor", None).unwrap().1["schema"], EDITOR_SCHEMA_VERSION);
        let (status, report) = api.handle("POST", "/api/simulate", Some(&json!({"frames": 2}))).unwrap();
        assert_eq!(status, 200);
        assert_eq!(report["frames"], 2);
        assert_eq!(api.handle("GET", "/nope", None).unwrap().0, 404);
    }
}
