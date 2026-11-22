//! Machine-diffable schema versions and a checked-in history table
//! (port of `keystone.schema_diff`, remediation milestone M4 / capability 4).
//!
//! The history file is generated from `git log -S EDITOR_SCHEMA_VERSION --
//! keystone/schema.py`; it is embedded so the diff tool is deterministic and
//! works without git. A contract test pins its last entry to the current
//! `EDITOR_SCHEMA_VERSION`, so bumping the constant without a history entry
//! fails the suite.

use crate::schema::{
    EDITOR_ACTIONS, EDITOR_SCHEMA_VERSION, PREFAB_SCHEMA_VERSION,
    SCENE_SCHEMA_VERSION, WEB_API_VERSION,
};
use serde_json::{json, Value};

const HISTORY_JSON: &str = include_str!("../assets/schema_history.json");

/// Versions exported by the current source tree.
pub fn current_versions() -> Value {
    json!({
        "web_api": WEB_API_VERSION,
        "scene": SCENE_SCHEMA_VERSION,
        "editor": EDITOR_SCHEMA_VERSION,
        "prefab": PREFAB_SCHEMA_VERSION,
    })
}

/// The full checked-in history table, parsed from `assets/schema_history.json`.
pub fn schema_history() -> Value {
    serde_json::from_str(HISTORY_JSON).expect("schema_history.json must be valid JSON")
}

fn history_entries() -> Vec<Value> {
    schema_history()["entries"].as_array().cloned().unwrap_or_default()
}

/// Machine-diffable comparison of two editor schema versions.
///
/// Lists every bump in `(from, to]` with its commit, date and added actions,
/// and names the consumer pins in `[from, to)` that the bump breaks, so a
/// downstream pin can be updated from data instead of re-reading `schema.py`.
pub fn diff_versions(from: i64, to: i64) -> Value {
    let entries = history_entries();
    let bumps: Vec<Value> = entries.iter()
        .filter(|entry| {
            let version = entry["version"].as_i64().unwrap_or(0);
            version > from && version <= to
        })
        .cloned()
        .collect();
    // A consumer pinned to `from` breaks when moving to `to`, plus every
    // intermediate version that exists in the history table.
    let mut broken_pins: Vec<i64> = entries.iter()
        .filter_map(|entry| {
            let version = entry["version"].as_i64().unwrap_or(0);
            (version > from && version < to).then_some(version)
        })
        .collect();
    if from < to { broken_pins.insert(0, from); }
    broken_pins.sort_unstable();
    broken_pins.dedup();
    let current = EDITOR_SCHEMA_VERSION as i64;
    json!({
        "schema": 1,
        "from": from,
        "to": to,
        "current": current,
        "changed": from != to,
        "action_count": EDITOR_ACTIONS.len(),
        "actions": EDITOR_ACTIONS,
        "history_available": true,
        "history_source": schema_history()["source"],
        "bumps": bumps,
        "bump_count": bumps.len(),
        "broken_pins": broken_pins,
        "in_current_range": from <= current && to >= current,
        "note": "Each bump in (from, to] lists commit, date and added actions; broken_pins are consumer pins in [from, to) that must be updated."
    })
}

/// A stable description of the current editor schema for downstream pins.
pub fn editor_schema_record() -> Value {
    let history_len = history_entries().len();
    json!({
        "schema": "editor",
        "version": EDITOR_SCHEMA_VERSION,
        "previous": EDITOR_SCHEMA_VERSION - 1,
        "action_count": EDITOR_ACTIONS.len(),
        "actions": EDITOR_ACTIONS,
        "history_entries": history_len,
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
        assert_eq!(record["history_entries"], 4);
        let diff = diff_versions(65, 66);
        assert_eq!(diff["from"], 65);
        assert_eq!(diff["to"], 66);
        assert_eq!(diff["changed"], true);
        assert_eq!(diff["history_available"], true);
        assert_eq!(diff_versions(66, 66)["changed"], false);
    }

    #[test]
    fn history_contract_matches_current_constants() {
        let history = schema_history();
        assert_eq!(history["schema"], 1);
        assert_eq!(history["kind"], "editor");
        let entries = history["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 4);
        // Last entry must mirror the current source constant: a bump without a
        // history entry fails here (M4 contract test).
        let last = entries.last().unwrap();
        assert_eq!(last["version"], EDITOR_SCHEMA_VERSION);
        assert_eq!(last["action_count"], EDITOR_ACTIONS.len());
        assert_eq!(last["commit"], "fc6734e");
        assert_eq!(last["date"], "2026-11-18");
        // Versions are strictly increasing and dates are real.
        let versions: Vec<i64> = entries.iter().map(|e| e["version"].as_i64().unwrap()).collect();
        assert_eq!(versions, vec![63, 64, 65, 66]);
    }

    #[test]
    fn diff_reproduces_the_four_historical_bumps() {
        let diff = diff_versions(62, 66);
        assert_eq!(diff["bump_count"], 4);
        let bumps = diff["bumps"].as_array().unwrap();
        assert_eq!(bumps[0]["version"], 63);
        assert_eq!(bumps[0]["commit"], "f2bf541");
        assert_eq!(bumps[0]["date"], "2026-11-17");
        assert_eq!(bumps[1]["added_actions"], json!(["load_camera_path"]));
        assert_eq!(bumps[2]["added_actions"],
                   json!(["set_camera_path_key", "remove_camera_path_key"]));
        assert_eq!(bumps[3]["added_actions"],
                   json!(["rename_camera_path", "duplicate_camera_path"]));
        assert_eq!(diff["broken_pins"], json!([62, 63, 64, 65]));

        let narrow = diff_versions(64, 66);
        assert_eq!(narrow["bump_count"], 2);
        assert_eq!(narrow["broken_pins"], json!([64, 65]));
    }
}
