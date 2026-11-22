//! AI observation/action adapters with an append-only audit trail.
//! Port of `keystone.agents`.

use crate::error::{KeystoneError, Result};
use crate::headless::run_simulation;
use crate::input::ActionState;
use crate::persistence::{read_json, write_json_atomic};
use crate::plugin::{describe_game, GameModule};
use crate::replay::stable_hash;
use serde_json::{json, Value};
use std::path::Path;

/// Validate LLM-produced JSON into a list of `ActionState`.
pub fn parse_actions(payload: &Value) -> Result<Vec<ActionState>> {
    let items = match payload {
        Value::Object(map) => {
            let value = map.get("actions").or_else(|| map.get("frames")).unwrap_or(payload);
            match value {
                Value::Array(items) => items,
                _ => return Err(KeystoneError::invalid("actions payload must hold a list of action objects")),
            }
        }
        Value::Array(items) => items,
        _ => return Err(KeystoneError::invalid("actions payload must be a list of action objects")),
    };
    let mut result = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let obj = item.as_object().ok_or_else(|| {
            KeystoneError::invalid(format!("action {index} must be an object"))
        })?;
        let allowed = ["forward", "right", "up", "look_yaw", "look_pitch", "pressed", "held", "pointer", "mouse_clicked"];
        if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(KeystoneError::invalid(format!("action {index} has unknown keys: {key}")));
        }
        let mut clamped = obj.clone();
        for axis in ["forward", "right", "up", "look_yaw", "look_pitch"] {
            if let Some(value) = clamped.get(axis) {
                let number = value.as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| KeystoneError::invalid(format!("action {index} axis {axis} must be numeric")))?;
                clamped.insert(axis.to_string(), json!(number.clamp(-1.0, 1.0)));
            }
        }
        result.push(ActionState::from_json(&Value::Object(clamped))?);
    }
    if result.is_empty() { return Err(KeystoneError::invalid("actions payload must contain at least one action")); }
    Ok(result)
}

/// Build one auditable AI observation: discovery plus deterministic simulation.
pub fn observe<G: GameModule>(
    game: &mut G, frames: usize, actions: &[ActionState], step: f64,
) -> Result<Value> {
    if frames == 0 { return Err(KeystoneError::invalid("frames must be positive")); }
    let description = describe_game(game, false)?;
    let simulation = run_simulation(game, frames, actions, step, false)?;
    let hashed = json!({
        "game": description.get("game").cloned().unwrap_or(Value::Null),
        "actions": simulation.get("actions").cloned().unwrap_or(Value::Null),
        "final": simulation.get("final").cloned().unwrap_or(Value::Null),
    });
    Ok(json!({
        "schema": 1,
        "game": description.get("game").cloned().unwrap_or(Value::Null),
        "description": description,
        "simulation": simulation,
        "hash": stable_hash(&hashed)?,
    }))
}

/// Compress a frame report into an LLM-sized observation summary.
pub fn summarize_report(report: &Value, max_nodes: usize) -> Result<Value> {
    let obj = report.as_object().ok_or_else(|| KeystoneError::invalid("report must be a frame report mapping"))?;
    if !obj.contains_key("stats") || !obj.contains_key("scene") {
        return Err(KeystoneError::invalid("report must be a frame report mapping"));
    }
    let nodes = obj["scene"].get("nodes").and_then(Value::as_array).cloned().unwrap_or_default();
    let kept: Vec<Value> = nodes.iter().take(max_nodes).map(|node| {
        let material = node.get("material").cloned().unwrap_or(Value::Null);
        json!({
            "id": node.get("id").cloned().unwrap_or(Value::Null),
            "name": node.get("name").cloned().unwrap_or(Value::Null),
            "visible": node.get("visible").cloned().unwrap_or(Value::Null),
            "world": node.get("world").cloned().unwrap_or(Value::Null),
            "screen": node.get("screen").cloned().unwrap_or(Value::Null),
            "triangles": node.get("triangles").cloned().unwrap_or(Value::Null),
            "material": if material.is_null() { Value::Null } else { json!({
                "color": material.get("color").cloned().unwrap_or(Value::Null),
                "metallic": material.get("metallic").cloned().unwrap_or(json!(0.0)),
                "roughness": material.get("roughness").cloned().unwrap_or(json!(0.7)),
            }) },
        })
    }).collect();
    let stats = &obj["stats"];
    Ok(json!({
        "schema": 1,
        "hash": obj.get("hash").cloned().unwrap_or(Value::Null),
        "image_sha": obj.get("image").and_then(|image| image.get("rgba_sha256")).cloned().unwrap_or(Value::Null),
        "mean_luma": stats.get("mean_luma").cloned().unwrap_or(Value::Null),
        "content_ratio": stats.get("content_ratio").cloned().unwrap_or(Value::Null),
        "node_count": obj["scene"].get("node_count").cloned().unwrap_or(Value::Null),
        "truncated": nodes.len() > max_nodes,
        "nodes": kept,
        "ui": obj.get("ui").cloned().unwrap_or(Value::Null),
    }))
}

/// Append-only, hash-chained audit log for AI-driven runs.
pub struct AuditTrail {
    pub path: Option<std::path::PathBuf>,
    pub entries: Vec<Value>,
}

impl AuditTrail {
    pub fn new(path: Option<impl AsRef<Path>>) -> Result<Self> {
        let mut entries = Vec::new();
        if let Some(path) = &path {
            let path = path.as_ref();
            if path.exists() {
                let document = read_json(path)?;
                if document.get("schema").and_then(Value::as_i64) != Some(1) {
                    return Err(KeystoneError::invalid("audit trail must use schema 1"));
                }
                let saved = document.get("entries").and_then(Value::as_array)
                    .ok_or_else(|| KeystoneError::invalid("audit trail entries must be a list"))?;
                entries = saved.clone();
            }
        }
        Ok(Self { path: path.map(|p| p.as_ref().to_path_buf()), entries })
    }

    pub fn record(&mut self, kind: &str, payload: &Value) -> Result<Value> {
        if kind.trim().is_empty() { return Err(KeystoneError::invalid("audit kind must be non-blank")); }
        if !payload.is_object() { return Err(KeystoneError::invalid("audit payload must be a mapping")); }
        let previous = self.entries.last()
            .and_then(|entry| entry.get("hash").and_then(Value::as_str))
            .unwrap_or("genesis").to_string();
        let entry = json!({
            "index": self.entries.len(),
            "kind": kind,
            "payload": payload,
            "previous": previous,
            "hash": stable_hash(&json!({"previous": previous, "kind": kind, "payload": payload}))?,
        });
        let mut entries = self.entries.clone();
        entries.push(entry.clone());
        if let Some(path) = &self.path {
            write_json_atomic(path, &json!({"schema": 1, "entries": entries}), false)?;
        }
        self.entries = entries;
        Ok(entry)
    }

    pub fn verify(&self) -> bool {
        let mut previous = "genesis".to_string();
        for (index, entry) in self.entries.iter().enumerate() {
            if entry.get("index").and_then(Value::as_u64) != Some(index as u64) { return false; }
            if entry.get("previous").and_then(Value::as_str) != Some(previous.as_str()) { return false; }
            let kind = entry.get("kind").and_then(Value::as_str).unwrap_or("");
            let payload = entry.get("payload").cloned().unwrap_or(Value::Null);
            let recomputed = match stable_hash(&json!({"previous": previous, "kind": kind, "payload": payload})) {
                Ok(hash) => hash,
                Err(_) => return false,
            };
            if recomputed != entry.get("hash").and_then(Value::as_str).unwrap_or("") { return false; }
            previous = entry.get("hash").and_then(Value::as_str).unwrap_or("").to_string();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Scene;
    use std::fs;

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
    fn parses_and_clamps_actions() {
        let actions = parse_actions(&json!({
            "actions": [{"forward": 5.0, "right": -5.0}]
        })).unwrap();
        assert_eq!(actions[0].forward, 1.0);
        assert_eq!(actions[0].right, -1.0);
        assert!(parse_actions(&json!({"nope": 1})).is_err());
    }

    #[test]
    fn observes_and_summaries() {
        let mut game = Demo;
        let observation = observe(&mut game, 2, &[], 0.5).unwrap();
        assert_eq!(observation["schema"], 1);
        assert_eq!(observation["simulation"]["frames"], 2);
        assert_eq!(observation["hash"].as_str().unwrap().len(), 32);
        let report = json!({"stats": {"mean_luma": 1.0}, "scene": {"nodes": [], "node_count": 0}});
        assert_eq!(summarize_report(&report, 24).unwrap()["node_count"], 0);
    }

    #[test]
    fn audit_trail_is_hash_chained() {
        let dir = std::env::temp_dir().join(format!("keystone_audit_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.json");
        let mut trail = AuditTrail::new(Some(&path)).unwrap();
        let first = trail.record("observe", &json!({"frames": 2})).unwrap();
        assert_eq!(first["index"], 0);
        assert_eq!(first["previous"], "genesis");
        trail.record("act", &json!({"forward": 1.0})).unwrap();
        assert!(trail.verify());
        assert_eq!(AuditTrail::new(Some(&path)).unwrap().entries.len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }
}
