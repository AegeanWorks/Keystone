//! Determinism gates and scene budgets (port of `keystone.testing`).

use crate::error::{KeystoneError, Result};
use crate::headless::run_simulation;
use crate::input::ActionState;
use crate::plugin::GameModule;
use crate::rng::sha256;
use crate::scene::Scene;
use serde_json::{json, Value};

pub const STATE_SECTIONS: &[&str] = &["rng", "spawn_queue", "velocity", "cooldowns"];

fn r(value: f64) -> f64 { (value * 1e6).round() / 1e6 }

/// Run one scenario from an action script.
pub fn run_script<G: GameModule>(
    game: &mut G, actions: &[ActionState], frames: Option<usize>, step: f64, trace: bool,
) -> Result<Value> {
    let count = frames.unwrap_or(actions.len()).max(1);
    run_simulation(game, count, actions, step, trace)
}

/// Run one scenario twice from a factory and compare final hashes.
///
/// Single-process only: two fresh games are built in the same interpreter, so
/// this cannot observe hash-order dependence that only appears across processes
/// (e.g. `PYTHONHASHSEED`-driven set/dict iteration). For that, use
/// [`verify_determinism_across_processes`]. This fast path stays the CI default.
pub fn verify_determinism<G: GameModule, F: FnMut() -> G>(
    mut factory: F, actions: &[ActionState], frames: Option<usize>, step: f64,
) -> Result<Value> {
    let first = run_script(&mut factory(), actions, frames, step, false)?;
    let second = run_script(&mut factory(), actions, frames, step, false)?;
    Ok(json!({
        "ok": first["hash"] == second["hash"],
        "hash": first["hash"],
        "first": first["final"],
        "second": second["final"],
    }))
}

/// Result of a cross-process determinism check.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessCheck {
    pub ok: bool,
    pub seeds: Vec<String>,
    pub outputs: Vec<String>,
    pub first_hash: String,
}

impl ProcessCheck {
    pub fn to_json(&self) -> Value {
        json!({
            "ok": self.ok,
            "seeds": self.seeds,
            "outputs": self.outputs,
            "first_hash": self.first_hash,
        })
    }
}

/// Run a hash-producing command under several seeds in separate processes.
///
/// Each child receives the seed in `KEYSTONE_HASH_SEED` (the default). Use
/// [`verify_determinism_across_processes_with_env`] to pass `PYTHONHASHSEED`
/// when the target is a Python entry point, mirroring the historical gate.
/// The command's stdout is compared verbatim after trimming trailing whitespace.
pub fn verify_determinism_across_processes(
    program: impl AsRef<std::path::Path>,
    args: &[String],
    seeds: &[String],
    cwd: Option<&std::path::Path>,
) -> Result<ProcessCheck> {
    verify_determinism_across_processes_with_env(program, args, seeds, cwd, "KEYSTONE_HASH_SEED")
}

/// Same as [`verify_determinism_across_processes`] with an explicit seed env name.
///
/// `env_name` exists because interpreters differ: Python reads `PYTHONHASHSEED`
/// (only at startup, so setting `os.environ` after launch has no effect), while
/// native entry points use `KEYSTONE_HASH_SEED`. Spawning a fresh child is what
/// makes hash-order dependence visible; comparing stdout hashes is the verdict.
pub fn verify_determinism_across_processes_with_env(
    program: impl AsRef<std::path::Path>,
    args: &[String],
    seeds: &[String],
    cwd: Option<&std::path::Path>,
    env_name: &str,
) -> Result<ProcessCheck> {
    if seeds.is_empty() { return Err(KeystoneError::invalid("at least one seed is required")); }
    if env_name.trim().is_empty() { return Err(KeystoneError::invalid("seed env name must be non-blank")); }
    let mut outputs = Vec::with_capacity(seeds.len());
    for seed in seeds {
        let mut command = std::process::Command::new(program.as_ref());
        command.args(args).env(env_name, seed)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        if let Some(directory) = cwd { command.current_dir(directory); }
        let output = command.output()?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr);
            return Err(KeystoneError::invalid(format!(
                "cross-process run failed with seed {seed:?}: {}", message.trim()
            )));
        }
        outputs.push(String::from_utf8_lossy(&output.stdout).trim_end().to_string());
    }
    let first_hash = sha256(outputs[0].as_bytes())
        .iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    Ok(ProcessCheck {
        ok: outputs.iter().all(|value| value == &outputs[0]),
        seeds: seeds.to_vec(), outputs, first_hash,
    })
}

/// Run one scenario twice and raise when the hashes differ.
pub fn assert_deterministic<G: GameModule, F: FnMut() -> G>(
    factory: F, actions: &[ActionState], frames: Option<usize>, step: f64,
) -> Result<Value> {
    let result = verify_determinism(factory, actions, frames, step)?;
    if result["ok"] != true { return Err(KeystoneError::invalid("the scenario produced different hashes on two runs")); }
    Ok(result)
}

/// Hash the four hidden state sections, ignoring presentation-only fields.
pub fn state_hash(state: &Value) -> Result<String> {
    let obj = state.as_object().ok_or_else(|| KeystoneError::invalid("state_hash needs a mapping"))?;
    let missing: Vec<&str> = STATE_SECTIONS.iter().copied()
        .filter(|section| !obj.contains_key(*section)).collect();
    if !missing.is_empty() {
        return Err(KeystoneError::invalid(format!(
            "full state is missing {}. Why: a replay proof must cover every hidden simulation field.",
            missing.join(", ")
        )));
    }
    let payload: serde_json::Map<String, Value> = STATE_SECTIONS.iter()
        .map(|section| (section.to_string(), obj[*section].clone())).collect();
    let text = serde_json::to_string(&Value::Object(payload))?;
    Ok(sha256(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect())
}

/// Hash a game's `full_state()` hook without touching `snapshot()`.
pub fn full_state_hash<G: GameModule>(game: &G) -> Result<String> {
    state_hash(&game.full_state())
}

/// Run a scenario twice and compare the games' full-state hashes.
pub fn assert_full_state_deterministic<G: GameModule, F: FnMut() -> G>(
    mut factory: F, actions: &[ActionState], frames: Option<usize>, step: f64,
) -> Result<Value> {
    let mut games = (factory(), factory());
    let hashes = [
        { run_script(&mut games.0, actions, frames, step, false)?; full_state_hash(&games.0)? },
        { run_script(&mut games.1, actions, frames, step, false)?; full_state_hash(&games.1)? },
    ];
    let ok = hashes[0] == hashes[1];
    let result = json!({
        "ok": ok, "hashes": hashes,
        "first": games.0.snapshot(), "second": games.1.snapshot(),
    });
    if !ok { return Err(KeystoneError::invalid(format!("full state diverged: {} != {}", hashes[0], hashes[1]))); }
    Ok(result)
}

/// Stable digest of a scene's structure for snapshot assertions.
pub fn scene_fingerprint(scene: &Scene) -> Result<String> {
    let mut entries = Vec::new();
    for node in scene.nodes() {
        if node.id == "root" && node.name.is_empty() { continue; }
        let position = node.transform.position.as_array().map(r);
        let rotation = node.transform.rotation;
        let scale = node.transform.scale.as_array().map(r);
        let mut tags: Vec<&str> = node.tags.iter().map(String::as_str).collect();
        tags.sort();
        entries.push(format!(
            "{:?}", (
                &node.id, &node.name, &node.layer, tags, node.visible,
                position, [r(rotation.w), r(rotation.x), r(rotation.y), r(rotation.z)],
                scale,
                node.mesh.as_ref().map(|m| m.triangle_count() as i64).unwrap_or(-1),
                node.material.is_some(),
            )
        ));
    }
    entries.sort();
    let mut data = Vec::new();
    for entry in entries { data.extend_from_slice(entry.as_bytes()); data.push(b'\n'); }
    Ok(sha256(&data).iter().map(|b| format!("{b:02x}")).collect())
}

/// Assert a scene stays within coarse budgets and return what was measured.
pub fn assert_scene_budget(
    scene: &Scene, max_nodes: Option<usize>, max_triangles: Option<usize>, max_draw_calls: Option<usize>,
) -> Result<Value> {
    let mut nodes = 0usize;
    let mut triangles = 0usize;
    for node in scene.nodes() {
        if node.id == "root" && node.name.is_empty() { continue; }
        if !node.visible { continue; }
        nodes += 1;
        if let Some(mesh) = &node.mesh { triangles += mesh.triangle_count(); }
    }
    let measured = json!({"nodes": nodes, "triangles": triangles, "draw_calls": nodes});
    for (label, key, limit) in [
        ("max_nodes", "nodes", max_nodes),
        ("max_triangles", "triangles", max_triangles),
        ("max_draw_calls", "draw_calls", max_draw_calls),
    ] {
        if let Some(limit) = limit {
            let actual = measured[key].as_u64().unwrap_or(0) as usize;
            if actual > limit {
                return Err(KeystoneError::invalid(format!("scene {key} budget exceeded: {actual} > {limit}")));
            }
            let _ = label;
        }
    }
    Ok(measured)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;
    use crate::replay::FIXED_STEP;
    use crate::scene::Node;

    #[derive(Clone)]
    struct Counter { time: f64 }
    impl GameModule for Counter {
        fn name(&self) -> &str { "counter" }
        fn build_scene(&self) -> Result<Scene> { Ok(Scene::new("counter")) }
        fn update(&mut self, dt: f64, _actions: &ActionState) -> Result<()> { self.time += dt; Ok(()) }
        fn snapshot(&self) -> Value { json!({"time": r(self.time)}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "counter".to_string() }
        fn full_state(&self) -> Value { json!({
            "rng": 0, "spawn_queue": [], "velocity": [0.0, 0.0, 0.0], "cooldowns": {},
        }) }
    }

    #[test]
    fn cross_process_gate_detects_divergence() {
        let (program, args) = if cfg!(windows) {
            ("cmd".to_string(), vec!["/C".to_string(), "echo %KEYSTONE_HASH_SEED%".to_string()])
        } else {
            ("sh".to_string(), vec!["-c".to_string(), "echo $KEYSTONE_HASH_SEED".to_string()])
        };
        let seeds = vec!["0".to_string(), "1".to_string(), "424242".to_string()];
        let divergent = verify_determinism_across_processes(&program, &args, &seeds, None).unwrap();
        assert_eq!(divergent.ok, false);
        assert_eq!(divergent.outputs.len(), 3);
        assert_eq!(divergent.first_hash.len(), 64);

        let stable_args = if cfg!(windows) {
            vec!["/C".to_string(), "echo stable".to_string()]
        } else { vec!["-c".to_string(), "echo stable".to_string()] };
        let stable = verify_determinism_across_processes(&program, &stable_args, &seeds, None).unwrap();
        assert_eq!(stable.ok, true);
        assert_eq!(stable.to_json()["ok"], true);
        assert!(verify_determinism_across_processes(&program, &args, &[], None).is_err());

        // A Python entry point is swept with PYTHONHASHSEED via the explicit-env
        // variant; a blank env name is rejected.
        let py_args = if cfg!(windows) {
            vec!["/C".to_string(), "echo %PYTHONHASHSEED%".to_string()]
        } else { vec!["-c".to_string(), "echo $PYTHONHASHSEED".to_string()] };
        let py = verify_determinism_across_processes_with_env(
            &program, &py_args, &seeds, None, "PYTHONHASHSEED").unwrap();
        assert_eq!(py.ok, false);
        assert_eq!(py.outputs[0], "0");
        assert!(verify_determinism_across_processes_with_env(
            &program, &py_args, &seeds, None, "").is_err());
    }

    #[test]
    fn verifies_determinism_and_full_state() {
        let factory = || Counter { time: 0.0 };
        let result = verify_determinism(factory, &[], Some(2), FIXED_STEP).unwrap();
        assert_eq!(result["ok"], true);
        assert!(assert_deterministic(factory, &[], Some(2), FIXED_STEP).is_ok());
        let full = assert_full_state_deterministic(factory, &[], Some(2), FIXED_STEP).unwrap();
        assert_eq!(full["ok"], true);
        let hash = state_hash(&json!({"rng": 0, "spawn_queue": [], "velocity": [0,0,0], "cooldowns": {}})).unwrap();
        assert_eq!(hash.len(), 64);
        assert!(state_hash(&json!({"rng": 0})).is_err());
    }

    #[test]
    fn fingerprints_and_budgets() {
        let mut scene = Scene::new("demo");
        let mut node = Node::new("cube").with_id("cube-1").unwrap();
        node.mesh = Some(primitives::cube_default());
        scene.add(node).unwrap();
        let first = scene_fingerprint(&scene).unwrap();
        assert_eq!(first.len(), 64);
        assert_eq!(scene_fingerprint(&scene).unwrap(), first);
        let measured = assert_scene_budget(&scene, Some(1), Some(12), Some(1)).unwrap();
        assert_eq!(measured["nodes"], 1);
        assert_eq!(measured["triangles"], 12);
        assert!(assert_scene_budget(&scene, Some(0), None, None).is_err());
    }
}
