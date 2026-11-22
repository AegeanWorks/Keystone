//! Structured diffs between versioned scene snapshot documents.
//! Port of `keystone.scene_diff`.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Map, Value};

pub const SCENE_DIFF_SCHEMA_VERSION: i32 = 4;

pub const NODE_FIELDS: &[&str] = &[
    "name", "parent_id", "tags", "layer", "visible", "transform", "mesh",
    "material", "prefab_link", "prefab_base", "scene_group", "components",
];

fn node_map(document: &Value) -> Result<Map<String, Value>> {
    let obj = document.as_object().ok_or_else(|| {
        KeystoneError::invalid("scene diff documents must be mappings")
    })?;
    let raw_nodes = match obj.get("nodes") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        _ => return Err(KeystoneError::invalid("scene diff nodes must be a list")),
    };
    let mut nodes = Map::new();
    for raw in raw_nodes {
        let node = raw.as_object().ok_or_else(|| {
            KeystoneError::invalid("scene diff node must be a mapping")
        })?;
        let id = match node.get("id") {
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            _ => return Err(KeystoneError::invalid("scene diff node id must be a non-blank string")),
        };
        if nodes.contains_key(&id) {
            return Err(KeystoneError::invalid(format!("scene diff has duplicate node id {id:?}")));
        }
        nodes.insert(id, Value::Object(node.clone()));
    }
    Ok(nodes)
}

fn section_diff(before: Option<&Value>, after: Option<&Value>) -> Map<String, Value> {
    let empty = Map::new();
    let left = before.and_then(Value::as_object).unwrap_or(&empty);
    let right = after.and_then(Value::as_object).unwrap_or(&empty);
    let mut keys: Vec<&String> = left.keys().chain(right.keys()).collect();
    keys.sort();
    keys.dedup();
    let mut changed = Map::new();
    for key in keys {
        let a = left.get(key);
        let b = right.get(key);
        if a != b {
            changed.insert(key.clone(), json!({
                "before": a.cloned().unwrap_or(Value::Null),
                "after": b.cloned().unwrap_or(Value::Null),
            }));
        }
    }
    changed
}

/// Compare two scene snapshot documents and return a structured diff.
pub fn diff_scene_documents(before: &Value, after: &Value) -> Result<Value> {
    let before_nodes = node_map(before)?;
    let after_nodes = node_map(after)?;
    let mut before_ids: Vec<&String> = before_nodes.keys().collect();
    let mut after_ids: Vec<&String> = after_nodes.keys().collect();
    before_ids.sort();
    after_ids.sort();
    let added: Vec<Value> = after_ids.iter()
        .filter(|id| !before_nodes.contains_key(**id))
        .map(|id| json!(id))
        .collect();
    let removed: Vec<Value> = before_ids.iter()
        .filter(|id| !after_nodes.contains_key(**id))
        .map(|id| json!(id))
        .collect();
    let mut changed = Vec::new();
    for id in before_ids.iter().filter(|id| after_nodes.contains_key(**id)) {
        let lhs = &before_nodes[*id];
        let rhs = &after_nodes[*id];
        let mut fields = Map::new();
        for field in NODE_FIELDS {
            let a = lhs.get(field).cloned().unwrap_or(Value::Null);
            let b = rhs.get(field).cloned().unwrap_or(Value::Null);
            if a != b {
                fields.insert((*field).to_string(), json!({ "before": a, "after": b }));
            }
        }
        if !fields.is_empty() {
            changed.push(json!({ "id": id, "fields": fields }));
        }
    }
    let before_obj = before.as_object();
    let after_obj = after.as_object();
    let camera = section_diff(
        before_obj.and_then(|o| o.get("camera")), after_obj.and_then(|o| o.get("camera")),
    );
    let environment = section_diff(
        before_obj.and_then(|o| o.get("environment")), after_obj.and_then(|o| o.get("environment")),
    );
    let root = section_diff(
        before_obj.and_then(|o| o.get("root")), after_obj.and_then(|o| o.get("root")),
    );
    let has_changes = !added.is_empty() || !removed.is_empty() || !changed.is_empty()
        || !camera.is_empty() || !environment.is_empty() || !root.is_empty();
    Ok(json!({
        "schema": SCENE_DIFF_SCHEMA_VERSION,
        "added": added,
        "removed": removed,
        "changed": changed,
        "camera": camera,
        "environment": environment,
        "root": root,
        "has_changes": has_changes,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(nodes: Vec<Value>) -> Value {
        json!({ "schema": 5, "nodes": nodes })
    }

    #[test]
    fn reports_added_removed_and_changed_nodes() {
        let before = doc(vec![
            json!({"id": "a", "name": "cube", "visible": true}),
            json!({"id": "b", "name": "light", "tags": ["warm"]}),
        ]);
        let after = doc(vec![
            json!({"id": "a", "name": "cube", "visible": false}),
            json!({"id": "c", "name": "camera"}),
        ]);
        let diff = diff_scene_documents(&before, &after).unwrap();
        assert_eq!(diff["schema"], 4);
        assert_eq!(diff["added"], json!(["c"]));
        assert_eq!(diff["removed"], json!(["b"]));
        assert_eq!(diff["changed"][0]["id"], "a");
        assert_eq!(diff["changed"][0]["fields"]["visible"]["before"], true);
        assert_eq!(diff["changed"][0]["fields"]["visible"]["after"], false);
        assert_eq!(diff["has_changes"], true);

        let same = diff_scene_documents(&before, &before).unwrap();
        assert_eq!(same["has_changes"], false);
    }

    #[test]
    fn compares_sections_one_level_deep() {
        let before = json!({"nodes": [], "camera": {"fov": 60, "near": 0.1}});
        let after = json!({"nodes": [], "camera": {"fov": 75, "near": 0.1}});
        let diff = diff_scene_documents(&before, &after).unwrap();
        assert_eq!(diff["camera"]["fov"]["before"], 60);
        assert_eq!(diff["camera"]["fov"]["after"], 75);
        assert_eq!(diff["camera"].as_object().unwrap().len(), 1);
    }

    #[test]
    fn rejects_invalid_documents() {
        assert!(diff_scene_documents(&json!([]), &json!({})).is_err());
        assert!(diff_scene_documents(
            &json!({"nodes": [{"id": "x"}, {"id": "x"}]}), &json!({"nodes": []})
        ).is_err());
    }
}
