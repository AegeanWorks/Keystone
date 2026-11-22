//! Simulation without a window: JSON action scripts and deterministic traces.
//! Port of `keystone.headless`.

use crate::error::{KeystoneError, Result};
use crate::input::ActionState;
use crate::persistence::read_json;
use crate::plugin::GameModule;
use crate::replay::{stable_hash, FIXED_STEP};
use serde_json::{json, Value};
use std::path::Path;

/// Load an action script from disk, rejecting command logs.
pub fn load_actions(path: impl AsRef<Path>) -> Result<Vec<ActionState>> {
    let payload = read_json(path.as_ref())?;
    if let Value::Object(map) = &payload {
        if map.contains_key("seed") || map.contains_key("step") {
            return Err(KeystoneError::invalid("actions file looks like a command log; replay it with --replay"));
        }
        let value = map.get("actions").or_else(|| map.get("frames"));
        return match value {
            Some(Value::Array(items)) => items.iter().map(ActionState::from_json).collect(),
            _ => Err(KeystoneError::invalid("actions file must hold a list or an object with an 'actions' list")),
        };
    }
    match &payload {
        Value::Array(items) => items.iter().map(ActionState::from_json).collect(),
        _ => Err(KeystoneError::invalid("actions file must hold a list or an object with an 'actions' list")),
    }
}

/// Advance a game without creating a window or GPU context.
pub fn run_simulation<G: GameModule>(
    game: &mut G, frames: usize, actions: &[ActionState], step: f64, trace: bool,
) -> Result<Value> {
    if !step.is_finite() || step <= 0.0 { return Err(KeystoneError::invalid("step must be positive and finite")); }
    let script = actions.to_vec();
    let mut snapshots = Vec::new();
    let mut used = Vec::new();
    for index in 0..frames {
        let action = if !script.is_empty() {
            if index < script.len() { script[index].clone() } else { script.last().unwrap().without_pressed() }
        } else { ActionState::default() };
        used.push(action.to_json());
        game.update(step, &action)?;
        if trace { snapshots.push(game.snapshot()); }
    }
    let final_snapshot = game.snapshot();
    let mut report = json!({
        "ok": true,
        "game": game.name(),
        "frames": frames,
        "step": step,
        "actions": used,
        "final": final_snapshot,
        "hash": stable_hash(&final_snapshot)?,
    });
    if trace {
        report.as_object_mut().unwrap().insert("trace".to_string(), json!(snapshots));
    }
    Ok(report)
}

/// Run one frame with the default fixed step.
pub fn run_default<G: GameModule>(game: &mut G, frames: usize) -> Result<Value> {
    run_simulation(game, frames, &[], FIXED_STEP, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Scene;
    use serde_json::json;

    struct Counter {
        time: f64,
        name: &'static str,
    }
    impl GameModule for Counter {
        fn name(&self) -> &str { self.name }
        fn build_scene(&self) -> Result<Scene> { Ok(Scene::new("counter")) }
        fn update(&mut self, dt: f64, _actions: &ActionState) -> Result<()> { self.time += dt; Ok(()) }
        fn snapshot(&self) -> Value { json!({"time": (self.time * 1e6).round() / 1e6}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "counter".to_string() }
    }

    #[test]
    fn runs_a_deterministic_simulation() {
        let mut game = Counter { time: 0.0, name: "counter" };
        let report = run_simulation(&mut game, 3, &[], 0.5, true).unwrap();
        assert_eq!(report["frames"], 3);
        assert_eq!(report["final"]["time"], 1.5);
        assert_eq!(report["trace"].as_array().unwrap().len(), 3);
        assert_eq!(report["hash"].as_str().unwrap().len(), 32);
        assert_eq!(run_default(&mut game, 1).unwrap()["step"], FIXED_STEP);
        assert!(run_simulation(&mut game, 1, &[], 0.0, false).is_err());
    }
}
