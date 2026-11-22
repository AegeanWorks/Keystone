//! Machine-diffable schema versions (port of `keystone.schema_diff`).

use crate::schema::{
    EDITOR_ACTIONS, EDITOR_SCHEMA_VERSION, PREFAB_SCHEMA_VERSION,
    SCENE_SCHEMA_VERSION, WEB_API_VERSION,
};
use serde_json::{json, Value};

/// Versions exported by the current source tree.
pub fn current_versions() -> Value {
    json!({
        "web_api": WEB_API_VERSION,
        "scene": SCENE_SCHEMA_VERSION,
        "editor": EDITOR_SCHEMA_VERSION,
        "prefab": PREFAB_SCHEMA_VERSION,
    })
}

/// Machine-diffable comparison of two editor schema version numbers.
///
/// Only the current source tree is available in the Rust project, so the
/// document reports the version delta and the current action set; historical
/// action sets are explicitly marked as unavailable rather than invented.
pub fn diff_versions(from: i64, to: i64) -> Value {
    json!({
        "schema": 1,
        "from": from,
        "to": to,
        "current": EDITOR_SCHEMA_VERSION,
        "changed": from != to,
        "action_count": EDITOR_ACTIONS.len(),
        "actions": EDITOR_ACTIONS,
        "history_available": false,
        "note": "Only current editor schema actions are stored; historical action sets are not available."
    })
}

/// A stable description of the current editor schema for downstream pins.
pub fn editor_schema_record() -> Value {
    json!({
        "schema": "editor",
        "version": EDITOR_SCHEMA_VERSION,
        "previous": EDITOR_SCHEMA_VERSION - 1,
        "action_count": EDITOR_ACTIONS.len(),
        "actions": EDITOR_ACTIONS,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_current_versions() {
        let versions = current_versions();
        assert_eq!(versions["web_api"], 1);
        assert_eq!(versions["scene"], 5);
        assert_eq!(versions["editor"], 66);
        assert_eq!(versions["prefab"], 2);
        let record = editor_schema_record();
        assert_eq!(record["action_count"], EDITOR_ACTIONS.len());
        assert_eq!(record["version"], 66);
        let diff = diff_versions(65, 66);
        assert_eq!(diff["from"], 65);
        assert_eq!(diff["to"], 66);
        assert_eq!(diff["changed"], true);
        assert_eq!(diff["history_available"], false);
        assert_eq!(diff_versions(66, 66)["changed"], false);
    }
}
