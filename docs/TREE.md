# Repository Layout

Keystone is a Rust-only Cargo project. This page records the current top-level
layout and the main entry points; `RUST.md` carries the complete ported-module
map. The former Python package and its test tree are not part of this repository.

```text
keystone/
├── .aikit/
├── .cargo/
├── assets/
├── docs/
├── LICENSES/
├── reports/
├── src/
├── tests/
├── .gitattributes
├── .gitignore
├── Cargo.lock
├── Cargo.toml
├── CHANGELOG.md
├── COMMERCIAL.md
├── GPU_PARITY.md
├── LICENSE
├── README.md
├── REUSE.toml
├── RUST.md
├── rust-toolchain.toml
└── verify_baseline.py
```

## Main entry points

| Path | Responsibility |
|---|---|
| `src/lib.rs` | Public module surface and engine version |
| `src/bin/keystone.rs` | CLI dispatch, simulation trace and headless frame output |
| `src/engine.rs` | Game runtime, ECS schedule and authored-scene capture |
| `src/runtime.rs` | Application frame loop and scene/ECS synchronization |
| `src/ecs.rs` | Sparse-set storage, queries, commands and system scheduling |
| `src/render.rs` | Deterministic CPU rasterizer, lighting, bloom and post-processing |
| `src/gpu_device.rs` | Optional wgpu device backend and render-path caches |
| `src/physics_world.rs` | Deterministic rigid-body integration and contact solver |
| `src/scene.rs` | Hierarchy, transforms, materials, lights and scene JSON |
| `src/gltf.rs` | glTF/GLB meshes, materials, textures and scene import |
| `src/web_routes.rs` | Deterministic editor JSON route dispatch |
| `tests/parity.rs` | Python-derived behavior vectors |
| `tests/editor_core_parity.rs` | Pure editor transition and performance contracts |
| `tests/gpu_timestamp_budget.rs` | Optional GPU frame-time verification |
| `reports/subagent_render_gaps.md` | Subagent analysis of missing rendering subsystems |
| `reports/subagent_world_gaps.md` | Subagent analysis of missing world/gameplay subsystems |
| `reports/subagent_verification_audit.md` | Subagent audit of the subsystem landing workflow |
| `assets/scenes/sample_scene.json` | Authored content-pipeline sample scene |

## Generated and local files

`target/`, `.git/`, local frame outputs and AIKit lock/cache files are generated
or local state and are intentionally absent from the tracked tree.
