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
    }
}
