# Keystone

<!-- aegean:media:start -->
<p align="center"><img src="assets/social-preview.svg" alt="Keystone social preview" width="100%"></p>
<p align="center"><a href="LICENSE"><img src="https://img.shields.io/badge/license-AL--1.1-2f9e44" alt="License"></a> <a href="https://github.com/AegeanWorks/AIKit"><img src="https://img.shields.io/badge/AIKit-integrated-6f42c1" alt="AIKit Integrated"></a></p>
<!-- aegean:media:end -->

Keystone is a game-agnostic 3D engine core rewritten entirely in Rust. The
Python package has been removed; the Rust implementation in `src/` is the only
engine. Python-derived values are pinned as parity vectors in `tests/parity.rs`.

> **Archived**: No further development planned (archived 2026-12-06). This project is read-only; its GitHub repository is archived.

## Prerequisites

- Rust 1.100+ (the pinned `rust-toolchain.toml` selects the GNU toolchain on
  Windows because the MSVC linker is not installed in this environment).
- No display or GPU is required: rendering is deterministic and headless.

## ⚡ 30-Second Cold-Start Quick Reference

- **Runtime Prerequisites**: Rust 1.100+ with the GNU toolchain selected by `rust-toolchain.toml`; no display or GPU is required for the default engine.
- **Canonical Regression Shield Gate**:
```bash
cargo test --quiet
```

## Build and test

```bash
cargo test
cargo build --release
cargo run -- --describe
cargo run -- --simulate 120 --seed 7
cargo run -- --headless --size 320x240 --out rust_frame.png --frames 1
```

`cargo test` runs unit tests for every module plus cross-language parity tests
covering RNG streams, hashes, routes, scenes, animation, navigation, audio and
renderer statistics.

## Quick reference

| Task | Command |
|---|---|
| Describe engine capabilities | `cargo run -- --describe` |
| Deterministic trace hash | `cargo run -- --simulate 120 --seed 7` |
| Render a headless frame | `cargo run -- --headless --size 320x240 --out rust_frame.png` |
| Full gate | `cargo test && cargo build --release` |
| Measured software FPS | `cargo run -- bench --frames 120 --size 320x240 --meshes 16` |

## Verification semantics

- **Frame-report hash includes the artifact path.** `analysis::report_hash`
  hashes the entire `image` block, whose fields are `path`, `width`, `height`,
  `rgba_sha256` and `png_sha256`. Two reports for byte-identical pixels stored
  at different paths therefore have **different** report hashes. To compare
  pixels only, compare `image.png_sha256` (or `image.rgba_sha256`) directly —
  do not compare the top-level report hash across machines or folders.
- **Determinism has two scopes.** `testing::verify_determinism` runs two passes
  in one process (fast, CI default); `testing::verify_determinism_across_processes`
  spawns separate processes with a seed in `KEYSTONE_HASH_SEED` (or a custom env
  name via `..._with_env`) and compares their stdout. Only the latter detects
  hash-order dependence between processes.
- **Hidden replay state is opt-in.** `testing::state_hash` / `full_state_hash`
  cover `rng`, `spawn_queue`, `velocity` and `cooldowns` from a game's
  `full_state()` hook without changing the public `snapshot()` progress record.

## Architecture

- `math3d`, `geometry`, `scene`, `physics`, `input`, `clock` — deterministic core.
- `animation`, `animation_blend`, `animation_state`, `root_motion*`, `particles`,
  `character`, `navigation`, `nav_agent`, `pathfinding`, `steering` — gameplay
  primitives. Tracks support linear, step and eased (in/out/in-out)
  interpolation; `ik` solves two-bone limbs from a target with a pole vector,
  reach clamping and joint limits. `navmesh` routes convex polygons with
  line-of-sight smoothing, and `perception` turns sight cones and hearing into
  named facts for behavior-tree selectors. `texture_authoring` builds
  deterministic mip chains, sorted atlases, validated material slots and RGBA
  PNGs through the typed asset server.
- `persistence`, `project`, `assets`, `asset_io`, `content`, `gltf*`, `export`,
  and the `*_library` modules — projects and file-backed content.
- `gpu`, `gpu_passes`, `render`, `png`, `ui*`, `audio*`, `web*` — rendering,
  interface, audio and console layers. `deferred_render` adds cascade shadow
  splits and seeded SSAO post-processing to both the frame graph and the
  optional wgpu path. `gbuffer` packs albedo/normal/depth targets and shades
  them in a separate deferred lighting pass on both paths. `lightmapping`
  bakes probe-grid irradiance with occlusion into an exported lightmap atlas
  that feeds indirect lighting. `transparent_oit` composites transparent
  geometry with weighted-blended, order-independent accumulation.
  `editor_authoring` adds a deterministic orbit viewport, projected transform
  gizmos and undo/redo inspector status to the editor routes and engine.
  `editor_gizmo_render` draws coloured gizmo quads in the winit surface and
  wgpu viewport and hit-tests pointer positions against projected axes.
  `editor_widgets` adds inspector rows, timeline scrub and sorted asset
  browser cards to the editor surface and JSON routes. `content_build` cooks
  meshes, textures, animation and scenes with dependency tracking and
  incremental rebuild reports. `production_assets` imports glTF/FBX materials,
  skins and animations into one deterministic scene with streaming plans and
  hardware parity benchmarks. `fbx_binary` reads and writes a deterministic
  binary FBX subset with glTF/ASCII parity, including mesh geometry,
  material slots and blend shapes. `priority_stream` admits assets
  by priority within resident/byte budgets and returns eviction feedback.
  `content_build` also packages cooked assets for Windows, Linux and Web with
  deterministic manifests and real launcher payloads with digest verification.
  `embedded_textures` decodes PNG
  payloads and material texture slots embedded in binary FBX with glTF parity.
  `node_graph_editor` adds graph editing with undo/redo, property widgets,
  asset drag-drop and a deferred wgpu viewport preview. `editor_interaction`
  wires winit pointer events to node dragging, edge creation and property edits.
  `native_binary` emits deterministic PE/ELF launcher executables with digest
  verification and real host launch probes. `engine_build` packages the
  fully linked cargo release engine binary with a digest manifest and launch test.
  Cross-target builds produce both Windows PE and Linux ELF engine binaries
  with host-appropriate launch verification. `gui_widgets` draws inspector,
  timeline and asset-browser panels in the editor overlay with picking.
  `archetype_ecs` adds dense chunk storage, component change ticks and
  deterministic parallel system batches to the runtime. `world_streaming`
  partitions scenes into spatial cells and streams dependencies under budget
  with measured throughput. `clustered_lighting` culls many point lights into
  world-space clusters and samples baked GI probes in the deferred renderer.
  Cluster light lists are produced by a wgpu compute shader with storage\n  buffers and are checked against the deterministic CPU reference; a WGSL\n  deferred fragment pass samples the G-buffer textures and those buffers
  directly on the GPU. `visual_script` adds serializable gameplay graphs,
  a deterministic fixed-step interpreter and editor graph widgets.
  `anim_state_graph` wraps animation controllers in serializable state
  graphs with fixed-step evaluation and editor graph widgets.
  `asset_hot_reload` watches content hashes, invalidates dependencies and
  refreshes editor asset-browser cards. The fixed-step physics system now
  uses the deterministic spatial-grid broadphase with a measured benchmark.
  `editor_content_workflow` adds variant-aware prefab/scene documents and a
  multi-document undo/redo workspace wired to the asset browser.
  `reflection_probe` captures serialized cubemaps and convolves IBL for the
  WGSL PBR renderer. `net_runtime` advances authoritative fixed-step
  snapshots with client prediction, reconciliation and serialized replay.
  `editor_workspace` adds serializable dock layouts and keybinding command
  dispatch drawn through the editor widget layer. With the `window` feature,
  winit OS events route into that dispatch and GUI picking.
  `virtual_texture` streams feedback-driven page tables and samples them
  through a wgpu atlas. `gpu_particles` integrates serialized emitters in
  a compute shader and renders the live particles. `hiz_culling` adds
  hierarchical-Z occlusion tests with GPU compute visibility buffers and
  GPU-generated indirect draw commands. `terrain_clipmap` selects tile LODs
  in compute from camera position and renders the height field.
  `character_motor` adds fixed-step capsule movement, jumps and step handling.
  `animation_retarget` maps serialized skeleton bones and evaluates target
  poses on the engine's fixed clock. `behavior_runtime` advances serialized
  behavior trees and blackboards and edits graphs in the widget layer.
  `gameplay_abilities` adds cooldown/resource-driven effects and ability graphs.
  `virtual_shadow` culls shadow lights into a GPU atlas with replayable pages.
  `terrain_splat` blends serialized material layers from fixed-step masks.
  `ocean_surface` synthesizes waves with a fixed-step inverse FFT and shades
  them on the GPU. `save_game` stores checksummed, versioned save slots.
  `decal_system` projects fading decals through a WGSL overlay.
  `gameplay_tags` provides hierarchical tags and serialized matching queries.
  `volumetric_fog` integrates density in compute and composites it on the GPU.
  `event_bus` delivers ordered gameplay events to serialized subscribers.
  `screen_space_reflections` traces replayable reflections on the GPU.
  `screen_space_contact_shadows` adds GPU-computed grounding occlusion.
  `audio_reverb` convolves deterministic zone impulse responses.
  `animation_compression` quantizes keyframes into replayable serialized clips.
  `texture_atlas` packs assets into deterministic serialized layouts.
  `mesh_cluster_lod` selects per-cluster LOD levels on the GPU.
  `particle_force_fields` accelerates particles from serialized force zones.
  `reflection_streaming` admits probes by camera priority into a bounded cache.
  `temporal_aa` resolves replayable frame history in a compute pass.
  `motion_vectors` generates screen-space velocity fields for reprojection.
  `depth_of_field` computes circle-of-confusion and presents defocused frames.
  `ambient_occlusion` computes depth-based occlusion and composites the lit result.
  `motion_blur` accumulates replayable camera velocity into a blurred frame.
  `atmosphere` generates replayable sky luminance from scattering settings.
  `tone_mapping` builds a replayable filmic LUT and applies it on the GPU.
  `chromatic_aberration` generates replayable channel offsets for lens fringing.
  `film_grain` generates replayable seeded noise and applies cinematic grain.
  `wind_field` generates replayable time-evolving wind vectors for vegetation.
  `scatter_field` places deterministic vegetation and prop instances.
  `volumetric_cloud` generates replayable cloud density for sky rendering.
  `light_cookie` projects replayable rotated attenuation patterns.
  `irradiance_volume` stores replayable ambient lighting samples in a grid.
  `color_grading` builds a replayable lift/gamma/gain LUT and applies it on the GPU.
  `smaa` detects subpixel edges in compute and blends an anti-aliased frame.
  `light_shaft` accumulates replayable screen-space god rays from a sun position.
  `planar_reflection` projects replayable reflections from a serialized plane.
  `auto_exposure` adapts EV from a replayable luminance histogram.
  `cloth` simulates deterministic Verlet cloth with pinned vertices.
  `day_cycle` directs time-of-day sun and weather weights.
  `screen_space_gi` accumulates replayable indirect diffuse bounce.
  `subsurface_scattering` holds replayable translucent diffusion.
  `destruction` partitions and simulates deterministic Voronoi shards.
  `net_sim` injects deterministic latency, loss and reorder into network links.
  `localization` resolves locale catalogs with fallback, plurals and pseudo-locale.
  `asset_references` tracks reverse dependencies, orphans and safe deletes.
  `audio_dynamics` applies replayable soft-knee compression and limiting.
  `health` tracks replayable per-entity damage, shields and death.
  `command_palette` ranks replayable fuzzy command searches.
  `temporal_upscale` reconstructs replayable higher-resolution frames.
  `area_light` evaluates replayable rectangular emitter irradiance.
  `screen_space_refraction` traces replayable refraction offsets and absorption.
  `inventory` holds transactional, replayable item stacks.
  `audio_filter` applies replayable biquad low/high/band-pass filtering.
  `subtitle_track` schedules replayable timed captions.
  `fluid_field` simulates replayable SPH-like density and viscosity.
  `ragdoll` resolves replayable bone-joint constraints.
  `audio_occlusion` traces replayable geometry attenuation for sound sources.
  `waveform_synth` generates replayable saw/triangle/wavetable samples.
  `equipment` manages replayable character equip slots.
  `spawn_director` schedules replayable rule-based prefab spawns.
  `motion_matching` ranks animation poses by deterministic feature distance.
  `formation_ai` assigns replayable leader-relative group slots.
  `crafting` processes replayable recipe queues with atomic consumption.
  `visual_regression` gates frames with replayable MAE/PSNR/SSIM metrics.
  `mesh_simplify` reduces triangle counts with deterministic edge collapses.
  `impostor_lod` selects replayable view-binned billboard LOD levels.
  `path_tracing_cache` stores replayable fixed-seed radiance samples.
  `build_profiles` registers replayable build profiles and import presets.
  `animation_montage` composites sections and fires notifies deterministically.
  `loot_tables` rolls replayable weighted drops with pity.
  `status_effects` applies replayable timed buffs and debuffs.
  `progression` levels tracks from deterministic XP thresholds.
  `achievement_tracker` records replayable one-shot counter unlocks.
  `quest_log` runs replayable counter-driven quest state machines.
  `dialogue_tree` navigates replayable branching conversations.
  `faction_reputation` tracks replayable standing and tiers.
  `economy_shop` processes replayable atomic buy/sell transactions.
  `fog_of_war` maintains replayable visible and explored grids.
  `procedural_noise` generates replayable fractal value/gradient fields.
  `cooldown_manager` gates actions with replayable readiness timers.
  `curve_evaluator` samples replayable linear/step/cubic curves.
  `name_generator` produces replayable seeded procedural names.
  `hitstop` freezes time for replayable game-feel frames.
  `audio_ducking` applies replayable sidechain gain reduction.
  `tween_engine` evaluates replayable eased value transitions.
  `spatial_hash` indexes replayable 2D gameplay queries.
  `frame_budget` tracks replayable per-tick frame costs.
  `event_scheduler` fires replayable delayed events in tick order.
  `loadout` stores replayable named item presets.
  `hit_feedback` classifies hits with replayable damage multipliers.
  `patrol_path` advances replayable waypoint patrols with waits.
  `resource_node` tracks replayable harvestable nodes with regeneration.
  `visibility_budget` ranks replayable gameplay visibility candidates.
  `lag_compensation` stores replayable network rewind snapshots.
  `ambient_audio` blends replayable ambient zone volumes.
  `footstep_surfaces` classifies replayable footstep materials.
  `audio_playlist` schedules replayable music with seeded shuffle.
  `save_migration` plans replayable version migrations.
  `settings_registry` stores replayable project settings with history.
  `skill_tree` spends points through replayable prerequisites.
  `entity_labels` indexes replayable entity metadata.
  `replay_bookmarks` marks deterministic replay ticks.
  `ai_blackboard` stores TTL-scoped AI facts with expiry events.
  `camera_target_lock` selects targets by heading with hysteresis.
  `crafting_station` runs timed recipe queues with FIFO outputs.
  `particle_emitter_shapes` samples seeded, replayable emitter shapes.
  `replay_speed` drives a replayable playback-speed timeline.
  `terrain_erosion` applies replayable Jacobi erosion to heightmaps.
  `projectile_ballistics` simulates replayable drag/gravity trajectories.
  `weather_zones` blends replayable localized rain and wind.
  `inventory_weight` tracks replayable inventory capacity.
  `cover_system` selects replayable AI cover points.
  `damage_zones` accumulates replayable volume damage.
  `lightning_system` schedules replayable lightning strikes.
  See `GPU_PARITY.md` for the mapping from
  the former OpenGL backend to the headless renderer.
- `audio_voice` adds equal-power mono-to-stereo panning, discrete ADSR
  amplitude envelopes and endpoint-preserving linear resampling for
  deterministic, sample-exact mixdowns across clip sample rates.
  `audio_spatial_stereo` places positional sources by listener-relative pan
  while preserving distance attenuation and bus routing. Positional sources can
  opt into directional inner/outer cones with an outer gain, applied in both
  spatial mixers and reported in their JSON summaries.
- `netcode` — versioned/checksummed binary game packets, nonblocking UDP
  transport and bounded deterministic lockstep input assembly. It rejects
  duplicate conflicts, late/future ticks and unregistered clients.
  `netcode::replication` adds bounded numeric world snapshots, initial sync,
  out-of-order history, deterministic interpolation, per-client cumulative
  acknowledgements and explicit oldest-first retransmission.
  `netcode::prediction` adds game-supplied fixed-step client prediction, Input
  packet generation, bounded authoritative replay, redundant pending-input resend
  and optional deterministic render-only correction smoothing.
  `netcode::session` adds deterministic reconnect tokens, tick-based leases,
  heartbeat extension and acknowledged-tick resume packets. Replication can
  rebuild the missing retained snapshot range transactionally, and clients can
  detect continuity gaps before resuming. `netcode::delta` adds protocol-v3
  sparse exact-f64 snapshot deltas with full-state fallback and strict client
  reconstruction; `ReplicationServer` enables independent per-client compressors
  while retaining full retransmission and resync. `netcode::auth` adds optional
  HMAC-SHA256 packet authentication, bounded replay protection and an
  authenticated UDP transport. `netcode::session` derives deterministic
  per-session HMAC keys from handshake tickets and Welcome/Resumed packets.
  `netcode::interest` adds opt-in per-client area-of-interest filtering:
  entity-major snapshot blocks are selected by viewer distance with hysteresis
  and always-relevant ids, then projected in stable order for initial sync,
  publish, resync and retransmission. Clients drain deterministic entered/left
  entity events for proxy spawn and despawn. Authenticated matchmaking remains
  future work.
- `ecs`, `runtime`, `plugin`, `engine`, `headless` — engine architecture:
  entities/components with sparse-set storage and change detection, ordered
  systems with deferred commands, plugins, a fixed-step application loop,
  transform hierarchy and render queue. `engine::Engine::capture` rasterizes
  the authored scene with scene lighting and post-processing.
- `physics_world`, `asset_server` — deterministic rigid-body integration and
  handle-based asset loading resolved at frame boundaries. `physics_world`
  resolves sphere/sphere, sphere/oriented-box and oriented-box contacts (15-axis
  SAT with deterministic minimum-overlap normals) with a sequential-impulse
  solver, Coulomb friction and deterministic revolute joints with optional
  velocity motors, signed angular limits, damped springs and break thresholds.
  Dynamic bodies integrate angular velocity into normalized quaternion
  orientation; joint anchors and hinge axes rotate with their bodies.
  Sphere and solid-box local inertia tensors rotate into world space for angular
  impulses, and hinge constraints solve their perpendicular effective-mass
  matrix. Normal contact impulses use deterministic contact points and rotational
  effective mass. Coulomb friction remains linear by default; bodies can opt into
  angular contact friction that damps tangential slip with world inverse inertia.
  A bounded deterministic contact cache warm-starts accumulated normal impulses
  and expires pairs that separate. Tangentially aligned box face contacts use a
  deterministic four-point manifold solved with Jacobi impulses; off-center
  contacts keep the single-point solver. Its broadphase indexes positions once
  per step. Deterministic ray queries hit sphere and oriented-box colliders,
  returning nearest or distance-sorted all-hits with surface point and world
  normal; an ignore set filters entities without mutating the world. Point and
  sphere overlap queries use the same oriented colliders and return sorted
  entity ids for trigger-style checks.
- `frame_graph`, `behavior_tree`, `profiler` — ordered render passes (with a
  real bloom and shadow-map stages), JSON behavior trees as ECS systems, and
  opt-in per-system frame timings. The ECS supports change-detection-driven
  hierarchy updates and deterministic concurrent system execution.
- `editor_snapping` provides deterministic, JSON-configurable translation,
  rotation and scale snapping for visual authoring tools; `editor_state` accepts
  an optional `snap` payload on node add/update requests. `/api/transform`
  applies batched translate, rotate and scale edits to selections with one undo
  step and optional snapping. Node duplication remaps subtree IDs collision-free,
  and batched deletion removes a whole selection with one undo step. Node
  reparenting moves subtrees with cycle protection and one undo step.
- `content_bundle` builds reproducible project asset manifests with sorted
  paths, bounded reads and FNV-1a content digests for export verification, with
  atomic deterministic manifest persistence. `content_archive` exports those
  bundles as byte-stable KSAR1 archives with atomic writes, pre-extraction
  digest verification and path-safe extraction. An opt-in KSAR2 variant adds
  deterministic run-length compression with a raw fallback; verify and extract
  auto-detect both formats. An opt-in KSAR3 variant appends an HMAC-SHA256 tag
  that is checked before any archive is decoded or extracted.
- `project_lifecycle` is the pure load/export state machine: typed states and
  events with a total transition function; `export_project_traced` is the
  I/O-at-edge shell that performs each filesystem step only when asked.
- `frame_core` is the pure frame-decision core: typed `FrameState` / `FrameEvent`
  and a total `decide` function; `Application::step` is the imperative shell
  that performs the ECS/game side effects. Pause/resume are explicit events.
- `stream_state` is the pure functional core for asset streaming (typed
  states/events, total transition function) with an imperative `AssetStream`
  shell that performs all I/O at the edge.
- `instance_stream` generates a 100k-instance field with deterministic LOD
  selection; the wgpu tier draws it in one instanced call. Shadowed surfaces use
  3x3 PCF soft shadows.
- `content_pipeline` loads the authored `assets/scenes/sample_scene.json` with
  five real OBJ meshes and a PNG texture through `AssetServer`; the wgpu tier
  renders every node with textured PBR via `render_content_scene`. See
  `reports/keystone-parity-benchmark-2026-11-22.md` for measurable targets.
- `lod` provides deterministic distance/screen-error level selection with
  hysteresis and a resident budget that evicts the farthest high-detail entries
  first; `tests/lod_parity.rs` pins the streaming policy offline.
- `gpu_skinning` packs up to 64 bone matrices and drives a WGSL skinning
  vertex stage over the existing 19-float skinned stream;
  `tests/skinning_parity.rs` pins palette packing and CPU/GPU layout agreement.
- `pbr` is the pure-Rust Cook-Torrance reference (GGX/Smith/Schlick,
  multi-light, emissive, ACES/Reinhard) that the GPU PBR shader mirrors;
  `tests/pbr_parity.rs` verifies it offline without a GPU.
- `Material::with_opacity` validates authored transparency in `[0, 1]`.
  Transparent values survive scene/library JSON, material graphs, content
  digests and glTF `BLEND`/`MASK` import; omitted opacity remains opaque so
  existing schema-1 documents and default content ids stay compatible. The
  software `Engine` and `gpu::Renderer` draw opaque meshes first, then blend
  transparent meshes far-to-near with depth testing and no transparent depth
  writes. The optional wgpu unlit, lit, PBR, textured-content and shadowed scene
  paths now do the same with blended no-depth-write transparent passes. Content
  keeps its legacy opaque batch intact and uses a separate per-vertex-alpha
  transparent batch; transparent nodes are sorted far-to-near.
- `Scene::from_json` restores a scene (including full mesh/material data)
  losslessly from `to_json`; `shadow_ground_y` sets the shadow receiver plane.
- `editor_state` provides stateful `/api/scene`, `/api/selection`, `/api/node`
  and `/api/history` handlers with undo/redo, while `web_routes::dispatch`
  stays the deterministic echo surface used by contract tests.
- `math3d::Mat3` supplies inverse-transpose normal matrices so shading is
  correct under non-uniform scale. `debug_draw` paints wireframe lines/AABBs
  in the overlay pass.
- `testing`, `evidence`, `analysis`, `agents`, `playtest` — verification and AI
  adapters.

## Optional device tier

The default build stays headless and deterministic. Cargo features add a
pluggable device boundary with software/in-memory implementations:

- `--features gpu` — `gpu_device` with a real wgpu offscreen renderer (tested
  on an AMD Radeon RX 9060 XT), device enumeration, pipeline descriptors, and
  `keystone gpu-devices`. `WgpuDevice::gpu_time_ms` writes both timestamps
  inside the render pass around its draw commands, before synchronous readback,
  so frame-budget checks measure GPU draw execution rather than host culling,
  polling or pixel conversion;
  uninstrumented closures are rejected. The 16.67 ms median/p90
  target is gated on GPU time in **both debug and release**, for all eight render
  paths at 1080p (`render_paths_speed_target`) and 320x240
  (`gpu_timestamp_budget`, `render_paths_speed_320`). Wall-clock numbers are
  reported for context but are not the verdict. The software rasterizer stays
  as a fallback.
- `--features audio` — `audio_device` with a real cpal output device (verified
  on this machine) plus the deterministic in-memory mixer, and
  `keystone audio-devices`.
- `--features shader` — `shader_asset` loads `.wgsl` modules from a directory
  and validates them with naga; `keystone shader --list | validate <dir>`.
- `--features window` — `window_surface` with an `EditorSurface` state mirror
  and `NativeWindow` (winit) for a real OS editor window.
- `--features full` — all four. The wgpu backend renders authored scene meshes with
  directional/ambient lighting and a shadow-map pass (WebGPU depth convention),
  reading pixels back; the cpal backend plays PCM buffers on the default output
  device. Neither changes the deterministic default build or replay logic.

Every former Python module name has a same-named Rust module in `src/`.
Consolidated implementations live in `gpu`, `ui`, `web_routes` and `gltf`; the
same-named modules delegate to them and each has behavior-level tests.

## Game contract

A game implements the `GameModule` trait (five operations: `name`,
`build_scene`, `update`, `snapshot`, `actions`, `status` plus optional
`bind_input`/`full_state`). `samples::CubeDemo` is a complete example with no
genre rules. Games can be driven headlessly through `engine::Engine` or
`headless::run_simulation`.

## What's Inside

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
└── rust-toolchain.toml
```

The former Foundry Python tooling was removed after the Rust port; its authored
packs, schemas and target manifests are preserved under `assets/foundry/`.

## Legacy Python engine (archived games)

This repository is Python-free: the engine here is Rust (`src/`). The former
Python engine lives on only as frozen compatibility snapshots vendored into
the archived games that need it — `vendor/keystone/` inside Shooter,
Neon-Dash, Beaconfall, and Vaultbreak, plus Foundry's vendored copy — so those
games stay runnable without this checkout. New work goes in Rust here.

## License

AL-1.1 — see `LICENSE`.
