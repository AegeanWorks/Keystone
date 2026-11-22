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
use std::collections::BTreeMap;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn describe() -> String {
    let mut lines = vec![
        format!("keystone {}", keystone::VERSION),
        "engine: rust".to_string(),
        "modules: math3d, clock, rng, input, scene, physics, broadphase, pathfinding, persistence, hash, replay, geometry, primitives, mesh_builder, png, render, camera, camera_rig, camera_shake, triggers, steering, schema, scene_diff, history, component_codec, animation, texture, obj_loader, py_random, animation_blend, animation_state, particles, character, navigation, nav_agent, content, culling, picking, batch, scene_snapshot, prefab, asset_io, assets, library_trash, prefab_library, project, gltf, gltf_import, scene_library, animation_library, material_library, camera_path, camera_path_library, root_motion, root_motion_body, root_motion_presenter, plugin, analysis, evidence, headless, engine, lifecycle, camera_shaker, agents, export, samples, testing, gpu, ui, audio, web, material_graph, tilemap, nav_authoring, audio_spatial, playtest, gpu_passes, errors, serialization, shader, skin, mesh_buffer, skinned_buffer, texture_buffer, bloom_fbo, schema_diff, state_machine_library, web_routes, ui_renderer, cli, version, gl_backend".to_string(),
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Keystone (Rust) {}", keystone::VERSION);
        println!("usage: keystone [OPTIONS]");
        println!("  --version            print version");
        println!("  --describe           describe engine capabilities");
        println!("  --simulate N [--seed S]  run N deterministic frames and print a trace hash");
        println!("  --headless --size WxH --out FILE.png  render the cube demo with the software rasterizer");
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{}", keystone::VERSION);
        return;
    }
    if args.iter().any(|a| a == "--describe") {
        println!("{}", describe());
        return;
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
        frame.save_png(&out).expect("screenshot write must succeed");
        println!("rendered {width}x{height} frames={frames} -> {out}");
        return;
    }
    if let Some(index) = args.iter().position(|a| a == "--simulate") {
        let frames = args.get(index + 1).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let seed = args.iter().position(|a| a == "--seed")
            .and_then(|i| args.get(i + 1))
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        println!("{}", simulate(frames, seed));
        return;
    }
    eprintln!("unknown arguments: {}", args.join(" "));
    std::process::exit(2);
}
