//! Deterministic bot transcripts and playtest reports (port of `keystone.playtest`).

use crate::error::{KeystoneError, Result};
use crate::input::ActionState;
use crate::py_random::PyRandom;
use crate::replay::{stable_hash, CommandLog, FIXED_STEP};
use serde_json::{json, Value};

pub const TRANSCRIPT_SCHEMA: i32 = 1;
pub const PLAYTEST_REPORT_SCHEMA: i32 = 1;
pub const OUTCOMES: &[&str] = &["ongoing", "win", "lose", "unknown", "timeout"];
pub const TERMINAL_OUTCOMES: &[&str] = &["win", "lose"];
pub const KNOWN_AXES: &[&str] = &["forward", "right", "up", "look_yaw", "look_pitch"];

fn canon_value(value: &Value) -> Value {
    match value {
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() { value.clone() }
            else {
                match n.as_f64() {
                    Some(number) => json!((number * 1000.0).round() / 1000.0),
                    None => value.clone(),
                }
            }
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = serde_json::Map::new();
            for key in keys { out.insert(key.clone(), canon_value(&map[key])); }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canon_value).collect()),
        other => other.clone(),
    }
}

/// Project a snapshot to its canonical search form (drops `time`, rounds floats).
pub fn canon(snapshot: &Value) -> Result<Value> {
    let obj = snapshot.as_object().ok_or_else(|| KeystoneError::invalid("snapshot must be a mapping"))?;
    let mut keys: Vec<&String> = obj.keys().filter(|key| key.as_str() != "time").collect();
    keys.sort();
    let mut out = serde_json::Map::new();
    for key in keys { out.insert(key.clone(), canon_value(&obj[key])); }
    Ok(Value::Object(out))
}

pub fn canon_hash(snapshot: &Value) -> Result<String> { stable_hash(&canon(snapshot)?) }

/// Read the opportunistic outcome signal; `unknown` when absent or invalid.
pub fn read_outcome(snapshot: &Value) -> &'static str {
    match snapshot.get("outcome").and_then(Value::as_str) {
        Some(value) if OUTCOMES.contains(&value) => {
            // Return a static lifetime by matching the known set.
            match value {
                "ongoing" => "ongoing", "win" => "win", "lose" => "lose",
                "timeout" => "timeout", _ => "unknown",
            }
        }
        _ => "unknown",
    }
}

/// Read the opportunistic numeric score signal, if present.
pub fn read_score(snapshot: &Value) -> Option<f64> {
    match snapshot.get("score") {
        Some(Value::Number(n)) => n.as_f64(),
        _ => None,
    }
}

/// Convert a transcript back to a replayable `CommandLog`.
pub fn to_command_log(transcript: &Value) -> Result<CommandLog> {
    let envelope = transcript.get("command_log").and_then(Value::as_object)
        .ok_or_else(|| KeystoneError::invalid("transcript holds no command_log envelope"))?;
    let seed = envelope.get("seed").and_then(Value::as_u64).unwrap_or(0);
    let step = envelope.get("step").and_then(Value::as_f64).unwrap_or(FIXED_STEP);
    let frames = match envelope.get("frames") {
        Some(Value::Array(items)) => items.clone(),
        _ => return Err(KeystoneError::invalid("command_log frames must be a list")),
    };
    let mut log = CommandLog::new(seed, step)?;
    log.frames = frames;
    Ok(log)
}

/// Compare two transcripts by hash, then first divergent traced frame.
pub fn diff_transcripts(before: &Value, after: &Value) -> Result<Value> {
    for (label, value) in [("before", before), ("after", after)] {
        if value.get("schema").and_then(Value::as_i64) != Some(TRANSCRIPT_SCHEMA as i64) {
            return Err(KeystoneError::invalid(format!("{label} transcript must use schema 1")));
        }
        if value.get("final").is_none() || value.get("hash").is_none() {
            return Err(KeystoneError::invalid(format!("{label} transcript must hold final and hash")));
        }
    }
    let same_hash = before["hash"] == after["hash"];
    let before_actions = before.get("actions").and_then(Value::as_array).cloned().unwrap_or_default();
    let after_actions = after.get("actions").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut first_divergent = None;
    if let (Some(Value::Array(a)), Some(Value::Array(b))) = (before.get("snapshots"), after.get("snapshots")) {
        for (index, (first, second)) in a.iter().zip(b.iter()).enumerate() {
            if stable_hash(first)? != stable_hash(second)? { first_divergent = Some(index); break; }
        }
        if first_divergent.is_none() && a.len() != b.len() { first_divergent = Some(a.len().min(b.len())); }
    } else if let (Some(first), Some(second)) = (before.get("final"), after.get("final")) {
        if stable_hash(first)? != stable_hash(second)? {
            first_divergent = Some(before_actions.len().min(after_actions.len()));
        }
    }
    Ok(json!({
        "schema": TRANSCRIPT_SCHEMA,
        "same_hash": same_hash,
        "final_equal": before["final"] == after["final"],
        "first_divergent_frame": first_divergent,
        "frames": {"before": before_actions.len(), "after": after_actions.len()},
        "policies": {"before": before.get("policy").cloned().unwrap_or(Value::Null),
                     "after": after.get("policy").cloned().unwrap_or(Value::Null)},
    }))
}

/// Sample one random action from an axes/buttons specification.
pub fn sample_action(rng: &mut PyRandom, axes: &[String], buttons: &[String]) -> Result<ActionState> {
    for axis in axes {
        if !KNOWN_AXES.contains(&axis.as_str()) { return Err(KeystoneError::invalid(format!("unknown axis {axis:?}"))); }
    }
    let number = |rng: &mut PyRandom| -> Result<f64> { rng.uniform(-1.0, 1.0) };
    let mut values = [0.0f64; 5];
    for (index, axis) in axes.iter().enumerate() {
        if let Some(slot) = KNOWN_AXES.iter().position(|name| name == axis) {
            values[slot] = number(rng)?;
        }
        let _ = index;
    }
    let pressed: std::collections::BTreeSet<String> = buttons.iter()
        .filter(|_| rng.random() < 0.5).cloned().collect();
    ActionState::new(
        values[0], values[1], values[2], values[3], values[4],
        pressed.clone(), pressed, (0.0, 0.0), false,
    )
}

/// Build a playtest report from a transcript and its outcome.
pub fn make_report(transcript: &Value) -> Result<Value> {
    let final_snapshot = transcript.get("final").cloned().unwrap_or(Value::Null);
    let outcome = read_outcome(&final_snapshot);
    let score = read_score(&final_snapshot);
    let frames = transcript.get("actions").and_then(Value::as_array).map(|v| v.len()).unwrap_or(0);
    Ok(json!({
        "schema": PLAYTEST_REPORT_SCHEMA,
        "hash": transcript.get("hash").cloned().unwrap_or(Value::Null),
        "policy": transcript.get("policy").cloned().unwrap_or(Value::Null),
        "frames": frames,
        "outcome": outcome,
        "terminal": TERMINAL_OUTCOMES.contains(&outcome),
        "score": score,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canon_drops_time_and_rounds_floats() {
        let snapshot = json!({"time": 1.234567, "score": 1.23456, "nested": {"b": 0.0004, "a": 2}});
        let canonical = canon(&snapshot).unwrap();
        assert!(canonical.get("time").is_none());
        assert_eq!(canonical["score"], 1.235);
        assert_eq!(canon_hash(&snapshot).unwrap().len(), 32);
        assert_eq!(read_outcome(&json!({"outcome": "win"})), "win");
        assert_eq!(read_outcome(&json!({})), "unknown");
        assert_eq!(read_score(&json!({"score": 3.5})), Some(3.5));
    }

    #[test]
    fn transcripts_diff_and_report() {
        let transcript = json!({
            "schema": 1, "policy": "random", "hash": "abc",
            "final": {"outcome": "win", "score": 5.0},
            "actions": [{"forward": 1.0}],
        });
        let diff = diff_transcripts(&transcript, &transcript).unwrap();
        assert_eq!(diff["same_hash"], true);
        assert_eq!(diff["final_equal"], true);
        let report = make_report(&transcript).unwrap();
        assert_eq!(report["outcome"], "win");
        assert_eq!(report["terminal"], true);
        assert_eq!(report["score"], 5.0);
        assert!(diff_transcripts(&json!({"schema": 9}), &transcript).is_err());
    }

    #[test]
    fn converts_transcript_to_command_log() {
        let transcript = json!({"command_log": {
            "seed": 7, "step": 0.5, "frames": [{"forward": 1.0}, {"right": -1.0}],
        }});
        let log = to_command_log(&transcript).unwrap();
        assert_eq!(log.seed, 7);
        assert_eq!(log.frames.len(), 2);
    }
}
