//! Keystone command line entry point.
//!
//! Mirrors the most useful flags of `python -m keystone` while the Rust port is
//! built out: `--version`, `--describe`, and a deterministic `--simulate`
//! trace whose SHA-256 can be pinned in tests.

use keystone::clock::FixedStepClock;
use keystone::primitives;
use keystone::render::{render_mesh, Framebuffer};
use keystone::rng::{sha256, RandomStream};
use keystone::scene::{Camera, Transform};
use keystone::errors::ActionableError;
use std::collections::BTreeMap;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn describe() -> String {
    let mut lines = vec![
        format!("keystone {}", keystone::VERSION),
        "engine: rust".to_string(),
        "modules: math3d, clock, rng, input, scene, physics, broadphase, pathfinding, persistence, hash, replay, geometry, primitives, mesh_builder, png, render, camera, camera_rig, camera_shake, triggers, steering, schema, scene_diff, history, component_codec, animation, texture, obj_loader, py_random, animation_blend, animation_state, particles, character, navigation, nav_agent, content, culling, picking, batch, scene_snapshot, prefab, asset_io, assets, library_trash, prefab_library, project, gltf, gltf_import, scene_library, animation_library, material_library, camera_path, camera_path_library, root_motion, root_motion_body, root_motion_presenter, plugin, analysis, evidence, headless, engine, lifecycle, camera_shaker, agents, export, samples, testing, gpu, ui, audio, web, material_graph, tilemap, nav_authoring, audio_spatial, playtest, gpu_passes, errors, serialization, shader, skin, mesh_buffer, skinned_buffer, texture_buffer, bloom_fbo, schema_diff, state_machine_library, web_routes, ui_renderer, cli, version, gl_backend, ecs, runtime".to_string(),
    ];
    let mut seeds = BTreeMap::new();
    seeds.insert("seed0", RandomStream::new(0).next_u64());
    seeds.insert("seed1", RandomStream::new(1).next_u64());
    lines.push(format!("reference draws: {seeds:?}"));
    lines.join("\n")
}

fn simulate(frames: u64, seed: u64) -> String {
    let mut clock = FixedStepClock::with_defaults();
    let mut rng = RandomStream::new(seed);
    let mut acc = 0.0;
    let mut steps = 0u64;
    let mut trace = Vec::new();
    for frame in 0..frames {
        let now = frame as f64 / 60.0;
        for _ in clock.advance(now).unwrap_or_default() {
            steps += 1;
            let x = rng.uniform(-1.0, 1.0).unwrap_or(0.0);
            let y = rng.randint(i32::MIN as i64, i32::MAX as i64).unwrap_or(0);
            trace.extend_from_slice(&x.to_bits().to_le_bytes());
            trace.extend_from_slice(&y.to_le_bytes());
        }
        acc = clock.accumulator();
    }
    let digest = hex(&sha256(&trace));
    format!(
        "frames={frames} seed={seed} steps={steps} accumulator={acc:.12} trace_sha256={digest}"
    )
}

fn run(args: &[String]) -> Result<(), ActionableError> {
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Keystone (Rust) {}", keystone::VERSION);
        println!("usage: keystone [OPTIONS]");
        println!("  --version            print version");
        println!("  --describe           describe engine capabilities");
        println!("  --simulate N [--seed S]  run N deterministic frames and print a trace hash");
        println!("  --headless --size WxH --out FILE.png  render the cube demo with the software rasterizer");
        println!("  schema [--diff FROM TO | --history]  print versions, a diff impact table, or full history");
        println!("  project validate <path>  load and validate a project directory");
        println!("  bench [--frames N] [--size WxH] [--meshes N]  measured software FPS");
        #[cfg(feature = "gpu")]
        println!("  gpu-devices              enumerate the opt-in GPU device tier");
        #[cfg(feature = "audio")]
        println!("  audio-devices            report the opt-in audio device tier");
        #[cfg(feature = "shader")]
        println!("  shader --list | validate <dir>  inspect and validate WGSL modules");
        return Ok(());
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{}", keystone::VERSION);
        return Ok(());
    }
    if args.iter().any(|a| a == "--describe") {
        println!("{}", describe());
        return Ok(());
    }
    #[cfg(feature = "gpu")]
    if args.first().map(String::as_str) == Some("gpu-devices") {
        println!("{}", serde_json::to_string_pretty(&keystone::gpu_device::report())
            .map_err(|error| ActionableError::from_keystone(keystone::KeystoneError::from(error)))?);
        return Ok(());
    }
    #[cfg(feature = "audio")]
    if args.first().map(String::as_str) == Some("audio-devices") {
        println!("{}", serde_json::to_string_pretty(&keystone::audio_device::report())
            .map_err(|error| ActionableError::from_keystone(keystone::KeystoneError::from(error)))?);
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("bench") {
        let value_after = |flag: &str, default: u32| -> u32 {
            args.iter().position(|a| a == flag)
                .and_then(|index| args.get(index + 1))
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(default)
        };
        let size = args.iter().position(|a| a == "--size")
            .and_then(|index| args.get(index + 1))
            .map(String::as_str).unwrap_or("320x240");
        let mut parts = size.split('x');
        let width = parts.next().and_then(|value| value.parse::<u32>().ok()).unwrap_or(320);
        let height = parts.next().and_then(|value| value.parse::<u32>().ok()).unwrap_or(240);
        let config = keystone::benchmark::FrameBenchmark::new(
            value_after("--frames", 120), width, height, value_after("--meshes", 16),
        ).map_err(ActionableError::from_keystone)?;
        let result = config.run_software().map_err(ActionableError::from_keystone)?;
        println!("{}", serde_json::to_string_pretty(&result.to_json())
            .map_err(|error| ActionableError::from_keystone(keystone::KeystoneError::from(error)))?);
        return Ok(());
    }
    #[cfg(feature = "shader")]
    if args.first().map(String::as_str) == Some("shader") {
        let mut library = keystone::shader_asset::ShaderLibrary::new();
        let document = match args.get(1).map(String::as_str) {
            Some("validate") => {
                let directory = args.get(2).ok_or_else(|| ActionableError::new(
                    "shader validate needs a directory",
                    "Example: keystone shader validate assets/shaders",
                ).unwrap())?;
                library.load_dir(directory)
                    .map_err(ActionableError::from_keystone)?;
                let reports = library.validate_all()
                    .map_err(ActionableError::from_keystone)?;
                serde_json::json!({
                    "schema": 1,
                    "valid": true,
                    "shaders": reports.iter().map(|report| report.to_json()).collect::<Vec<_>>(),
                })
            }
            _ => {
                let builtins = keystone::shader_asset::builtin_library();
                let reports = builtins.validate_all()
                    .map_err(ActionableError::from_keystone)?;
                serde_json::json!({
                    "schema": 1,
                    "builtins": builtins.report(),
                    "validation": reports.iter().map(|report| report.to_json()).collect::<Vec<_>>(),
                })
            }
        };
        println!("{}", serde_json::to_string_pretty(&document)
            .map_err(|error| ActionableError::from_keystone(keystone::KeystoneError::from(error)))?);
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("schema") {
        let document = match args.get(1).map(String::as_str) {
            Some("--diff") => {
                let from = args.get(2).and_then(|value| value.parse::<i64>().ok())
                    .ok_or_else(|| ActionableError::new("schema --diff needs numeric FROM and TO", "Example: keystone schema --diff 65 66").unwrap())?;
                let to = args.get(3).and_then(|value| value.parse::<i64>().ok())
                    .ok_or_else(|| ActionableError::new("schema --diff needs numeric FROM and TO", "Example: keystone schema --diff 65 66").unwrap())?;
                keystone::schema_diff::diff_versions(from, to)
            }
            Some("--history") => keystone::schema_diff::schema_history(),
            _ => keystone::schema_diff::current_versions(),
        };
        println!("{}", serde_json::to_string_pretty(&document)
            .map_err(|error| ActionableError::from_keystone(keystone::KeystoneError::from(error)))?);
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("project") {
        let path = args.get(2).map(String::as_str).ok_or_else(|| ActionableError::new(
            "project validate needs a path",
            "Example: keystone project validate ./my-game",
        ).unwrap())?;
        if args.get(1).map(String::as_str) != Some("validate") {
            return Err(ActionableError::new(
                "unknown project subcommand",
                "Only 'project validate <path>' is available.",
            ).unwrap());
        }
        let path = std::path::PathBuf::from(path);
        let manifest = keystone::project::manifest_path(&path);
        let context = keystone::project::load_project(&path)
            .map_err(|error| ActionableError::from_data_load(error, &manifest))?;
        let report = keystone::project::validate_project(&context)
            .map_err(|error| ActionableError::from_data_load(error, &path))?;
        println!("{}", serde_json::to_string_pretty(&report)
            .map_err(|error| ActionableError::from_keystone(keystone::KeystoneError::from(error)))?);
        return Ok(());
    }
    if args.iter().any(|a| a == "--headless") {
        let value_after = |flag: &str| -> Option<String> {
            args.iter().position(|a| a == flag)
                .and_then(|i| args.get(i + 1))
                .cloned()
        };
        let size = value_after("--size").unwrap_or_else(|| "640x480".to_string());
        let mut parts = size.split('x');
        let width: usize = parts.next().and_then(|s| s.parse().ok()).unwrap_or(640);
        let height: usize = parts.next().and_then(|s| s.parse().ok()).unwrap_or(480);
        let out = value_after("--out").unwrap_or_else(|| "frame.png".to_string());
        let frames: usize = value_after("--frames").and_then(|s| s.parse().ok()).unwrap_or(1);
        let mut frame = Framebuffer::new(width, height);
        frame.clear([16, 18, 24]);
        let mesh = primitives::cube_default();
        for _ in 0..frames.max(1) {
            frame.clear([16, 18, 24]);
            render_mesh(&mut frame, &mesh, &Transform::default(), &Camera::default(), [230, 190, 90])
                .expect("cube render must succeed");
        }
        frame.save_png(&out)
            .map_err(ActionableError::from_keystone)?;
        println!("rendered {width}x{height} frames={frames} -> {out}");
        return Ok(());
    }
    if let Some(index) = args.iter().position(|a| a == "--simulate") {
        let frames = args.get(index + 1).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let seed = args.iter().position(|a| a == "--seed")
            .and_then(|i| args.get(i + 1))
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        println!("{}", simulate(frames, seed));
        return Ok(());
    }
    Err(ActionableError::new(
        &format!("unknown arguments: {}", args.join(" ")),
        "Run keystone --help to list the supported flags.",
    ).unwrap())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(error) = run(&args) {
        eprintln!("Why: {}", error.why);
        eprintln!("Fix: {}", error.fix);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulate_trace_hash_is_pinned() {
        assert_eq!(
            simulate(120, 7),
            "frames=120 seed=7 steps=119 accumulator=0.000000000000 trace_sha256=7cf39e2554556841cfa4e2ebb2fcd17682bf3224bb6b929d1f3496c4e9aaaba4"
        );
    }

    #[test]
    fn schema_command_and_actionable_errors() {
        assert!(run(&["schema".to_string()]).is_ok());
        assert!(run(&[
            "schema".to_string(), "--diff".to_string(),
            "65".to_string(), "66".to_string(),
        ]).is_ok());
        assert!(run(&["schema".to_string(), "--history".to_string()]).is_ok());
        let missing = run(&["schema".to_string(), "--diff".to_string()]).unwrap_err();
        assert!(missing.why.contains("FROM and TO"));
        assert!(missing.fix.contains("keystone schema"));
        let unknown = run(&["bogus".to_string()]).unwrap_err();
        assert!(unknown.fix.contains("--help"));
        assert!(run(&["--version".to_string()]).is_ok());
    }

    #[test]
    fn corrupt_project_diagnostics_name_the_file() {
        let base = std::env::temp_dir().join(format!("keystone_bad_project_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let manifest = base.join("keystone.json");
        std::fs::write(&manifest, "{ not valid json").unwrap();

        let error = run(&[
            "project".to_string(), "validate".to_string(),
            base.to_string_lossy().to_string(),
        ]).unwrap_err();
        assert!(error.why.contains("keystone.json"), "{}", error.why);
        assert!(error.fix.contains("keystone.json"), "{}", error.fix);
        assert!(!error.fix.contains("factory"), "must not guess a factory cause");

        let missing = run(&[
            "project".to_string(), "validate".to_string(),
            base.join("absent").to_string_lossy().to_string(),
        ]).unwrap_err();
        assert!(missing.why.contains("absent"), "{}", missing.why);
        assert!(missing.fix.contains("--new"), "loader's precise fix is preserved: {}", missing.fix);

        std::fs::remove_dir_all(&base).unwrap();
    }
}
