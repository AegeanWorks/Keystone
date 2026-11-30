# Keystone — Rust port

This is a **Rust-only Cargo project**. The original Python package was removed
after 1:1 replacement; its observable values remain pinned as parity vectors in
`tests/parity.rs`.

## Build and test

```bash
cargo test
cargo run -- --describe
cargo run -- --simulate 120 --seed 7
cargo run -- --headless --size 320x240 --out rust_frame.png --frames 1
```

The pinned `rust-toolchain.toml` selects the GNU toolchain because `link.exe`
(MSVC) is not installed on this machine. The default build uses `serde_json`,
`png` and `base64`; optional features add `wgpu`/`pollster`, `cpal`, `naga` and
`winit`. Core algorithms (SHA-256, BLAKE2b-128, the SplitMix64 stream,
fixed-step clock, A*, broadphase and the software rasterizer) are implemented
in-tree.

## Ported modules

| Rust module | Python origin | Status |
|---|---|---|
| `math3d` | `keystone/math3d.py` | Vec3, Mat4, Quat; column-major transforms, inverse, slerp |
| `clock` | `keystone/clock.py` | FixedStepClock with catch-up budget |
| `rng` | `keystone/rng.py` | SplitMix64, snapshots, SHA-256 labelled forks |
| `input` | `keystone/input.py` | ActionState, InputMap, contexts, sampling via `InputSource` |
| `scene` | `keystone/scene.py` | Transform, Node tree, tagged components, Camera, Scene |
| `physics` | `keystone/physics.py` | Ray, AABB, Sphere, overlap and resolution |
| `broadphase` | `keystone/broadphase.py` | Deterministic spatial grid |
| `pathfinding` | `keystone/pathfinding.py` | NavGrid, A*, DDA line of sight, smoothing, reports |
| `persistence` | `keystone/serialization.py` | Atomic JSON writes with fsync, backup, retries |
| `hash` | `keystone/replay.py` | BLAKE2b-128 for stable state hashes |
| `replay` | `keystone/replay.py` | CommandLog, canonical hashing, replay runner |
| `geometry` | `keystone/geometry.py` | Material, validated MeshData and GPU vertex streams |
| `primitives` | `keystone/primitives.py` | Cube, plane, cone, cylinder, UV sphere |
| `mesh_builder` | `keystone/mesh_builder.py` | Quad/box/mesh merging, optional skinning fields |
| `png` | (new) | Minimal RGB8 PNG encoder with CRC32 and stored deflate |
| `render` | `keystone/gpu/renderer.py`, `keystone/headless.py` | Software triangle rasterizer with depth, alpha blending and deterministic transparent sorting |
| `camera` | `keystone/camera.py` | PerspectiveCamera basis, view/projection, fly movement |
| `camera_rig` | `keystone/camera_rig.py` | Overlay-layer rig that follows the camera pose |
| `camera_shake` | `keystone/camera_shake.py` | Trauma decay and seeded sine-noise offsets |
| `triggers` | `keystone/triggers.py` | Named AABB volumes with enter/exit tracking |
| `steering` | `keystone/steering.py` | Seek, arrive, separation, clamped steering |
| `schema` | `keystone/schema.py` | Version constants and editor action names |
| `scene_diff` | `keystone/scene_diff.py` | Structured versioned snapshot diffs |
| `history` | `keystone/history.py` | Bounded undo/redo of JSON snapshots |
| `component_codec` | `keystone/component_codec.py` | Typed component encode/decode with registry |
| `animation` | `keystone/animation.py` | Tracks with linear/step/eased keyframe sampling, clips, blending, controller |
| `ik` | new engine architecture | Deterministic two-bone IK with pole vector, reach/joint-limit clamping and pose constraints |
| `texture` | `keystone/texture.py` | RGBA textures, checker and procedural patterns |
| `obj_loader` | `keystone/obj_loader.py` | Streaming OBJ parser with flat normals |
| `py_random` | (CPython `random.Random`) | MT19937 stream for Python-compatible spawning |
| `animation_blend` | `keystone/animation_blend.py` | 1D/2D bilinear blend spaces |
| `animation_state` | `keystone/animation_state.py` | Parameter-driven state machines and transitions |
| `particles` | `keystone/particles.py` | Deterministic emitters, integration, AABB contact |
| `character` | `keystone/character.py` | AABB character body, gravity, step-up, collisions |
| `navigation` | `keystone/navigation.py` | Waypoint follower, grid cell conversion and navmesh route followers |
| `navmesh` | new engine architecture | Convex polygon validation, shared-edge adjacency, LOS and string-pulled A* routes |
| `perception` | new engine architecture | Sight cones, hearing radii, navmesh occlusion and named blackboard facts |
| `texture_authoring` | new engine architecture | Premultiplied mip chains, sorted atlases, validated material slots and RGBA PNG export |
| `nav_agent` | `keystone/nav_agent.py` | Route planning, smoothing and steering integration |
| `content` | `keystone/content.py` | Python-identical SHA-256 mesh/material digests |
| `culling` | `keystone/culling.py` | Frustum plane extraction, AABB and scene culling |
| `picking` | `keystone/picking.py` | Scene raycasts and sphere/AABB overlap queries |
| `batch` | `keystone/batch.py` | Static batch planning and world-space mesh merging |
| `scene_snapshot` | `keystone/scene_snapshot.py` | Versioned JSON scene round-trips and in-place restore |
| `prefab` | `keystone/prefab.py` | Capture, persist and instantiate reusable node templates |
| `asset_io` | `keystone/asset_io.py` | Asset kinds, suffixes, fingerprints, reload reports |
| `assets` | `keystone/assets.py` | Stable-id registry, digests, dependencies and refresh |
| `library_trash` | `keystone/library_trash.py` | Soft-delete trash with restore and listings |
| `prefab_library` | `keystone/prefab_library.py` | File-backed prefab library with safe names |
| `project` | `keystone/project.py` | Versioned manifests, safe asset paths, import/forget, scaffolding |
| `gltf` | `keystone/gltf/*` | GLB/JSON readers, buffer/accessor decoding, meshes/materials/scene |
| `gltf_import` | `keystone/gltf_import.py` | glTF prefab import into registry and prefab library |
| `scene_library` | `keystone/scene_library.py` | File-backed `.kscene` library with in-place restore |
| `animation_library` | `keystone/animation_library.py` | File-backed `.kanim` clip library |
| `material_library` | `keystone/material_library.py` | `.kmaterial` documents and library |
| `camera_path` | `keystone/camera_path.py` | Timed Catmull-Rom paths, slerp poses, player |
| `camera_path_library` | `keystone/camera_path_library.py` | File-backed `.kpath` library |
| `root_motion` | `keystone/root_motion.py` | Delta extraction, in-place baking, looping player |
| `root_motion_body` | `keystone/root_motion_body.py` | Controller body driven by root motion |
| `root_motion_presenter` | `keystone/root_motion_presenter.py` | Scene container/pose synchronization |
| `plugin` | `keystone/plugin.py` | GameModule trait, spec validation, capability description |
| `analysis` | `keystone/analysis.py` | Report schema v11, frame statistics, report hashes |
| `evidence` | `keystone/evidence.py` | Capture routes, PNG/report checkpoints, evidence diffs |
| `headless` | `keystone/headless.py` | Action scripts and deterministic simulation reports |
| `engine` | `keystone/app.py` | Headless `Engine` loop: fixed step, input, capture, describe |
| `lifecycle` | `keystone/lifecycle.py` | Component start/update/stop runtime |
| `camera_shaker` | `keystone/camera_shaker.py` | World/local shake composition over a base camera |
| `agents` | `keystone/agents.py` | Action parsing, AI observations, hash-chained audit trail |
| `export` | `keystone/export.py` | Hashed project bundles with `BUILD.json` manifest |
| `samples` | `keystone/samples.py` | Rotating cube demo implementing `GameModule` |
| `testing` | `keystone/testing.py` | Determinism gates, hidden-state hashes, scene budgets |
| `gpu` | `keystone/gpu/*` | Key names, context state, mesh/texture/shader resources, renderer stats |
| `ui` | `keystone/ui/*` | Canvas, text/button/shape elements, menu, overlay reports |
| `audio` | `keystone/audio.py` | PCM clips, synthesis, bus mixer and audio reports |
| `web` | `keystone/web/*` | JSON API routes and minimal HTTP server |
| `netcode` | new engine architecture | Checksummed binary packets, nonblocking UDP and deterministic lockstep scheduling |
| `netcode::replication` | new engine architecture | Bounded numeric snapshots, initial sync, interpolation, acknowledgements, retransmission and reconnect resync |
| `netcode::prediction` | new engine architecture | Fixed-step client prediction, authoritative replay, redundant resend and correction smoothing |
| `netcode::session` | new engine architecture | Deterministic reconnect tokens, tick leases, heartbeat, acknowledged-tick resume and per-session HMAC keys |
| `netcode::delta` | new engine architecture | Sparse exact-f64 snapshot deltas, full fallback, strict reconstruction and per-client server compression |
| `netcode::auth` | new engine architecture | HMAC-SHA256 packet authentication, bounded replay protection and authenticated UDP |
| `netcode::interest` | new engine architecture | Deterministic per-client area-of-interest filtering, hysteresis, stable order and drainable enter/leave events |
| `material_graph` | `keystone/material_graph.py` | Serializable node graphs evaluating to materials |
| `tilemap` | `keystone/tilemap.py` | Grid maps, exact AABB colliders, merged level mesh |
| `nav_authoring` | `keystone/nav_authoring.py` | Rasterize boxes/scene meshes into nav grids |
| `audio_spatial` | `keystone/audio_spatial.py` | Positional sources with distance attenuation and optional directional cones |
| `audio_voice` | new engine architecture | Equal-power stereo panning, ADSR envelopes, deterministic resampling and cross-rate mixdown |
| `audio_spatial_stereo` | new engine architecture | Listener-relative stereo placement for positional sources |
| `playtest` | `keystone/playtest.py` | Bot transcripts, canonical hashes, report diffs |
| `gpu_passes` | `keystone/gpu/{post,bloom,shadow,sprites,instancing}.py` | Post/bloom/shadow/sprite/instanced passes |
| `errors` | `keystone/errors.py` | Actionable why/fix errors; `from_data_load` names the offending file |
| `serialization` | `keystone/serialization.py` | Python-facing atomic JSON names |
| `shader` | `keystone/gpu/shader.py` | Shader sources and uniform declarations |
| `skin` | `keystone/skin.py` | Bone palettes and CPU linear-blend skinning |
| `mesh_buffer` | `keystone/gpu/mesh_buffer.py` | Interleaved layout constants and GPU mesh |
| `skinned_buffer` | `keystone/gpu/skinned_buffer.py` | Skinned vertex stream uploads |
| `texture_buffer` | `keystone/gpu/texture_buffer.py` | GPU texture payload wrapper |
| `bloom_fbo` | `keystone/gpu/bloom_fbo.py` | Bloom target dimensions and bright pass |
| `schema_diff` | `keystone/schema_diff.py` | Current versions, checked-in bump history (commit/date/added actions) and `diff_versions` impact table |
| `state_machine_library` | `keystone/state_machine_library.py` | `.kstate` library with trash/restore |
| `web_routes` | `keystone/web/*_routes.py` | All 28 JSON route families and editor schema |
| `ui_renderer` | `keystone/gpu/ui_renderer.py` | Screen-space canvas rendering |
| `cli` | `keystone/__main__.py` | CLI flag surface |
| `version` | `keystone/_version.py` | Engine version constant |
| `gl_backend` | `keystone/gpu/context.py` parity | Version gate and window-state snapshots |
| `ecs` | new engine architecture | Entities, typed component storage, queries, commands, systems, hierarchy, render queue |
| `runtime` | new engine architecture | `Application`, plugins, fixed-step loop, time scale |
| `physics_world` | new engine architecture | Deterministic rigid bodies, quaternion orientation, shape-derived world inertia tensors, oriented-box SAT narrowphase, four-point Jacobi face manifolds, angular contact impulses, opt-in angular friction, persistent warm-started contact cache, broadphase, sequential impulses, Coulomb friction, revolute motors/limits/springs/break thresholds, deterministic sphere/oriented-box raycasts and point/sphere overlap queries |
| `asset_server` | new engine architecture | Typed asset handles, queued loads resolved at frame boundaries |
| `frame_graph` | new engine architecture | Ordered CPU render passes with bloom, shadow, opt-in cascade and SSAO stages |
| `deferred_render` | new engine architecture | Practical cascade splits, light-space matrices and seeded SSAO post-processing |
| `gbuffer` | new engine architecture | Albedo/normal/depth targets, mesh rasterization and deferred lighting with wgpu MRT |
| `lightmapping` | new engine architecture | Probe-grid irradiance bake with ray occlusion and trilinear lightmap atlas sampling |
| `transparent_oit` | new engine architecture | Weighted-blended OIT accumulation, revealage resolve and wgpu MRT transparency |
| `editor_authoring` | new engine architecture | Orbit viewport camera, projected gizmo handles and inspector status routes |
| `editor_gizmo_render` | new engine architecture | Coloured gizmo quad meshes, nearest-axis pointer picking and winit/wgpu rendering |
| `editor_widgets` | new engine architecture | Inspector rows, timeline scrub, asset cards and editor widget overlay mesh |
| `content_build` | new engine architecture | Dependency graph, incremental cooks, deterministic bundles and Windows/Linux/Web packages |
| `production_assets` | new engine architecture | glTF/FBX material, skin and animation import with dependency streaming and benchmarks |
| `priority_stream` | new engine architecture | Priority admission, byte/resident budgets, eviction feedback and asset-server pump |
| `fbx_binary` | new engine architecture | Binary FBX 7.x node subset writer/parser with mesh geometry, embedded textures and glTF/ASCII parity |
| `embedded_textures` | new engine architecture | Embedded PNG validation, data URIs, RGBA decoding and material texture slots |
| `platform_launch` | new engine architecture | Deterministic cmd/shell/HTML launcher payloads with digest and on-disk launch verification |
| `node_graph_editor` | new engine architecture | Node graph with undo/redo, property widgets, drag-drop and deferred viewport preview |
| `editor_interaction` | new engine architecture | Pointer hit-testing, node dragging, edge creation and undoable property edits |
| `native_binary` | new engine architecture | Deterministic PE32+/ELF64 launcher emission, digest verification and execution probes |
| `engine_build` | new engine architecture | Cross-compiled Windows/Linux linked engine builds with digests and host launch verification |
| `gui_widgets` | new engine architecture | Retained-mode inspector/timeline/asset widget layout, picking and wgpu overlay rendering |
| `archetype_ecs` | new engine architecture | Dense chunk archetypes, component change ticks, parallel partitions and benchmarks |
| `world_streaming` | new engine architecture | Spatial cell partitioning, dependency-aware streaming and throughput benchmarks |
| `clustered_lighting` | rendering | World-space point-light cluster culling, GI probe sampling and wgpu deferred compositing |
| `gpu_cluster_culling` | rendering | WGSL compute dispatch with storage buffers for per-cluster light lists |
| `assets/shaders/clustered_lighting.wgsl` | rendering | Fullscreen deferred fragment pass over G-buffer textures and cluster storage buffers |
| `visual_script` | editor/runtime | Serializable graphs, fixed-step interpreter and reversible widget-backed graph editing |
| `anim_state_graph` | editor/runtime | Serializable animation controllers, fixed-step state evaluation and widget-backed graph editing |
| `asset_hot_reload` | editor/content | Content-hash change detection, transitive dependency invalidation and asset-browser refresh |
| `physics_runtime` | physics | Grid-broadphase pair equivalence, fixed-step replay verification and throughput benchmark |
| `editor_content_workflow` | editor | Variant-aware prefab/scene documents, multi-document undo/redo and asset-browser integration |
| `reflection_probe` | rendering | Serialized cubemap probes, deterministic capture/convolution and WGSL PBR IBL |
| `net_runtime` | networking | Authoritative fixed-step snapshots, client prediction/reconciliation and serialized replay |
| `editor_workspace` | editor | Serializable dock layouts, keybinding command dispatch and widget-layer rendering |
| `winit_event_router` | window | winit KeyCode/modifier/mouse mapping into editor dispatch and widget picking |
| `virtual_texture` | rendering/streaming | Feedback page tables, deterministic LRU cache and wgpu virtual sampling |
| `gpu_particles` | rendering | Serialized emitters, fixed-step compute integration and GPU particle rendering |
| `hiz_culling` | rendering | Serializable HiZ settings, hierarchy build and GPU compute occlusion culling |
| `indirect_draw` | rendering | GPU-compacted draw args, indirect storage buffers and wgpu draw_indirect |
| `terrain_clipmap` | rendering/streaming | Serialized clipmap settings, compute tile LODs and height-field rendering |
| `character_motor` | physics/runtime | Capsule ground detection, jump timing, step handling and serialized fixed-step state |
| `animation_retarget` | animation | Serialized skeleton bone mappings and fixed-step target pose evaluation |
| `behavior_runtime` | AI/editor | Stateful fixed-step behavior evaluation and widget-backed graph editing |
| `gameplay_abilities` | gameplay/editor | Serialized abilities, cooldown/resource state, timed effects and graph editing |
| `virtual_shadow` | rendering | Serialized virtual shadow settings, compute light culling and atlas depth rendering |
| `terrain_splat` | rendering/editor | Serialized splat layers, fixed-step mask evaluation and GPU material blending |
| `ocean_surface` | rendering | Serialized wave spectrum, fixed-step inverse FFT and wgpu PBR ocean shading |
| `save_game` | persistence | Versioned save slots, checksum verification and schema migration |
| `decal_system` | rendering | Serialized decal definitions, fixed-step fading and GPU projection |
| `gameplay_tags` | gameplay | Hierarchical tag registry and serialized parent-aware queries |
| `volumetric_fog` | rendering | Serialized fog settings, compute density integration and GPU compositing |
| `event_bus` | gameplay | Deterministic subscriptions, ordered delivery and replayable event logs |
| `screen_space_reflections` | rendering | Serialized SSR settings, compute ray results and GPU compositing |
| `screen_space_contact_shadows` | rendering | Serialized contact settings, compute occlusion and GPU compositing |
| `audio_reverb` | audio | Serialized reverb zones, deterministic impulse response and convolution |
| `animation_compression` | animation | Quantized keyframes with deterministic decompression and serialization |
| `texture_atlas` | content | Deterministic shelf packing with serialized collision-free layouts |
| `mesh_cluster_lod` | rendering | Serialized mesh clusters, GPU compute LOD selection and rendering |
| `particle_force_fields` | rendering | Serialized attract/repel/vortex fields with GPU particle acceleration |
| `reflection_streaming` | rendering | Priority-ranked bounded probe cache with serialized settings |
| `temporal_aa` | rendering | Deterministic temporal history with compute resolve and GPU presentation |
| `motion_vectors` | rendering | Serialized screen-space velocity fields with compute generation |
| `depth_of_field` | rendering | Replayable CoC field with compute blur and GPU bokeh |
| `ambient_occlusion` | rendering | Replayable depth-based occlusion with compute generation and composite |
| `motion_blur` | rendering | Serialized shutter settings with compute velocity accumulation |
| `atmosphere` | rendering | Replayable analytic sky luminance with compute generation |
| `tone_mapping` | rendering | Replayable filmic LUT with compute generation and GPU application |
| `chromatic_aberration` | rendering | Replayable radial channel offsets with GPU application |
| `film_grain` | rendering | Replayable seeded noise with compute generation and GPU application |
| `wind_field` | rendering | Replayable time-evolving wind vectors with compute generation |
| `scatter_field` | world | Replayable jittered placement with GPU instanced rendering |
| `volumetric_cloud` | rendering | Replayable cloud density with compute generation and sky presentation |
| `light_cookie` | rendering | Replayable rotated attenuation with compute generation and GPU projection |
| `irradiance_volume` | rendering | Replayable ambient sample grid with compute generation and slice view |
| `color_grading` | rendering | Replayable three-channel grading LUT with GPU application |
| `smaa` | rendering | Replayable subpixel edge field with compute detection and GPU blend |
| `light_shaft` | rendering | Replayable radial shaft accumulation with GPU presentation |
| `planar_reflection` | rendering | Replayable UV offsets with compute generation and GPU projection |
| `auto_exposure` | rendering | Replayable luminance histogram with temporal EV adaptation |
| `cloth` | physics | Deterministic Verlet cloth with constraint passes and GPU visualization |
| `day_cycle` | world | Replayable time-of-day sun and weather director |
| `screen_space_gi` | rendering | Replayable indirect diffuse field with GPU visualization |
| `subsurface_scattering` | rendering | Replayable translucent diffusion with GPU visualization |
| `destruction` | physics | Replayable Voronoi fracture with GPU shard visualization |
| `net_sim` | network | Replayable link latency, loss and reorder simulation |
| `localization` | content | Replayable locale catalogs with fallback, plurals and pseudo-locale |
| `asset_references` | editor | Replayable reverse dependency graph with orphan and safe-delete plans |
| `audio_dynamics` | audio | Replayable soft-knee compressor and limiter |
| `health` | gameplay | Replayable per-entity damage, shield and death state |
| `command_palette` | editor | Replayable fuzzy command search with bounded MRU |
| `temporal_upscale` | rendering | Replayable Halton-jittered resolution reconstruction |
| `area_light` | rendering | Replayable rectangular emitter irradiance |
| `screen_space_refraction` | rendering | Replayable Snell ray-march offsets and absorption |
| `inventory` | gameplay | Transactional item stacks with weight and capacity rules |
| `audio_filter` | audio | Replayable biquad frequency-selective filtering |
| `subtitle_track` | ui | Replayable timed caption scheduling |
| `fluid_field` | physics | Replayable SPH-like density, pressure and viscosity |
| `ragdoll` | physics | Replayable bone-joint constraint solving |
| `audio_occlusion` | audio | Replayable geometry occlusion rays with gain clamping |
| `waveform_synth` | audio | Replayable multi-waveform sample synthesis |
| `equipment` | gameplay | Replayable equipment slots with transactional swaps |
| `spawn_director` | gameplay | Replayable rule-driven prefab spawning |
| `motion_matching` | animation | Replayable feature-vector pose ranking |
| `formation_ai` | gameplay | Replayable leader-relative slot assignment |
| `crafting` | gameplay | Replayable recipe queues with atomic consumption |
| `visual_regression` | testing | Replayable MAE/PSNR/SSIM golden-image gates |
| `mesh_simplify` | geometry | Replayable QEM edge collapses with canonical tie-breaks |
| `impostor_lod` | rendering | Replayable azimuth-binned billboard LOD selection |
| `path_tracing_cache` | rendering | Replayable fixed-seed radiance cache |
| `build_profiles` | tooling | Replayable build profile and import preset registry |
| `animation_montage` | animation | Replayable composite sections with notify firing |
| `loot_tables` | gameplay | Replayable weighted drops with pity |
| `status_effects` | gameplay | Replayable timed buffs/debuffs with stack policies |
| `progression` | gameplay | Replayable XP thresholds and level points |
| `achievement_tracker` | gameplay | Replayable one-shot achievement unlocks |
| `quest_log` | gameplay | Replayable quest state machine with counter objectives |
| `dialogue_tree` | narrative | Replayable branching dialogue with bounded history |
| `faction_reputation` | gameplay | Replayable faction standing with tiers |
| `economy_shop` | gameplay | Replayable atomic buy/sell transactions |
| `fog_of_war` | gameplay | Replayable visibility and explored grids |
| `procedural_noise` | utility | Replayable fractal value/gradient noise |
| `cooldown_manager` | gameplay | Replayable readiness timers with events |
| `curve_evaluator` | animation | Replayable curve sampling with interpolation policies |
| `name_generator` | utility | Replayable seeded procedural name generation |
| `hitstop` | gameplay | Replayable fixed-tick time freeze |
| `audio_ducking` | audio | Replayable sidechain gain reduction |
| `tween_engine` | animation | Replayable eased value transitions |
| `spatial_hash` | utility | Replayable 2D spatial index with radius queries |
| `frame_budget` | profiling | Replayable per-tick frame budget accounting |
| `event_scheduler` | gameplay | Replayable delayed event clock with cancellation |
| `loadout` | gameplay | Replayable named item presets |
| `hit_feedback` | gameplay | Replayable hit classification with multipliers |
| `patrol_path` | AI | Replayable waypoint patrol with waits |
| `resource_node` | gameplay | Replayable harvest nodes with regeneration |
| `visibility_budget` | rendering | Replayable candidate budget with hysteresis |
| `lag_compensation` | network | Replayable rewind snapshot history |
| `ambient_audio` | audio | Replayable ambient zone blending |
| `footstep_surfaces` | audio | Replayable footstep material classification |
| `audio_playlist` | audio | Replayable music scheduling with seeded shuffle |
| `save_migration` | persistence | Replayable save version migration plans |
| `settings_registry` | tooling | Replayable settings with bounded change history |
| `skill_tree` | gameplay | Replayable skill prerequisites and refunds |
| `entity_labels` | gameplay | Replayable entity metadata with sorted queries |
| `replay_bookmarks` | replay | Replayable tick-stamped bookmarks |
| `ai_blackboard` | AI | Replayable TTL-scoped fact store |
| `camera_target_lock` | camera | Replayable heading-based target selection |
| `crafting_station` | gameplay | Replayable timed crafting queues |
| `particle_emitter_shapes` | particles | Replayable seeded shape sampling |
| `replay_speed` | replay | Replayable playback-speed timeline |
| `terrain_erosion` | terrain | Replayable Jacobi erosion field |
| `projectile_ballistics` | gameplay | Replayable drag/gravity trajectories |
| `weather_zones` | world | Replayable localized weather blending |
| `inventory_weight` | gameplay | Replayable inventory weight accounting |
| `cover_system` | AI | Replayable cover-point selection |
| `damage_zones` | gameplay | Replayable volume damage accumulation |
| `lightning_system` | world | Replayable seeded strike scheduler |
| `shadow_map` | new engine architecture | Light-space depth rasterization with a ground-plane receiver |
| `behavior_tree` | new engine architecture | JSON behavior trees ticked as an ECS system or from perception facts |
| `profiler` | new engine architecture | Opt-in per-system timings recorded by the schedule |
| `editor_state` | new engine architecture | Stateful editor API with undo/redo, selection transforms, duplication, deletion and reparenting |
| `editor_snapping` | new engine architecture | Deterministic JSON-configurable transform snapping integrated into editor_state node events |
| `math3d::Mat3` | new engine architecture | Inverse-transpose normal matrices for non-uniform scale |
| `debug_draw` | new engine architecture | Wireframe line/AABB overlay projected after post-processing |
| `gpu_device` (feature `gpu`) | opt-in device tier | `GpuDevice` trait, software device, real wgpu offscreen renderer with readback |
| `audio_device` (feature `audio`) | opt-in device tier | `AudioDevice` trait, PCM buffers, in-memory mixer, real cpal output device |
| `shader_asset` (feature `shader`) | opt-in tooling | WGSL asset loading and naga validation |
| `window_surface` (feature `window`) | opt-in tooling | Editor surface state and a winit native window |
| `pbr` | new engine architecture | Pure-Rust GGX/Smith/Schlick BRDF, lights, tone mapping, GPU uniform packing |
| `gpu_skinning` | new engine architecture | Bone palette packing + WGSL skinning vertex stage over the 19-float stream |
| `lod` | new engine architecture | Distance/screen-error LOD with hysteresis and farthest-first streaming budget |
| `content_pipeline` | new engine architecture | Authored sample-scene DTOs and textured PBR GPU rendering |
| `content_bundle` | new engine architecture | Deterministic sorted asset manifests, content digests and atomic manifest I/O |
| `content_archive` | new engine architecture | Byte-stable KSAR1/KSAR2/KSAR3 export, deterministic RLE compression, optional HMAC signing, digest verification and path-safe extraction |
| `instance_stream` | new engine architecture | 100k-instance field, deterministic LOD plan, instanced GPU draw |
| `benchmark` | new engine architecture | Measured wall-clock FPS for the software renderer |
| `project_lifecycle` | new engine architecture | Pure load/export state machine and traced I/O-at-edge shell |
| `frame_core` | new engine architecture | Pure fixed-step frame decisions and I/O-at-edge runtime shell |
| `stream_state` | new engine architecture | Pure streaming state machine and I/O-at-edge shell |

GPU rendering is headless; see `GPU_PARITY.md` for the call-by-call mapping from
the Python OpenGL backend to the Rust deterministic renderer.

A strict filename comparison (no alias map) confirmed all 139 former Python
source modules had a same-named Rust module in `src/` (150 Rust modules total).
Consolidated implementations live in `gpu`, `ui`, `web_routes`, `gltf` and
`render`; the same-named modules delegate to them and each carries
behavior-level tests. The 14 Rust-only modules are implementation layers
(`error`, `py_random`, `gpu`, etc.). The Python sources were then deleted.

`TextureData::from_png` now decodes 8-bit RGB/RGBA PNGs through the `png` crate,
so `asset_io` has a working texture loader.

`tests/parity.rs` preserves outputs produced by the former Python implementation
(RNG streams, BLAKE2b hashes, A* routes, input bindings, digests, schema versions
and renderer statistics) so the Rust behavior cannot silently drift.

## Remaining work

No source modules remain unported. The auxiliary `foundry/` Python tooling was
removed; its packs, schemas and target manifests were preserved under
`assets/foundry/` with source paths updated to Rust modules. The renderer is the
documented headless software backend in `GPU_PARITY.md`, explicitly approved as
the final renderer (no display/GPU is available here).
