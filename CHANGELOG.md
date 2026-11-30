# Changelog

All notable changes to Keystone. The released version is declared in
`Cargo.toml` and mirrored by `src/version.rs`; Rust tests fail on drift.

## Unreleased

- Marked Rust module paths as secret-scan false positives so gates report real coverage.
- Added subagent-authored AI cover system, damage zones and lightning scheduler.
- Hardened wave 37 from peer review: atomic ballistics steps, overflow-safe speed caps and containment, contiguous projectile ids, and complete engine reports.
- Added subagent-authored projectile ballistics, weather zones and inventory weight accounting.
- Hardened waves 34-35 from peer review: unique station job ids, exact camera serialization, validated blackboard/station/emitter/speed restores, bounded atomic erosion and richer engine reports.
- Added subagent-authored particle emitter shapes, replay speed control and terrain erosion.
- Added subagent-authored AI blackboard, camera target lock and crafting station queue.
- Hardened waves 30-32 from peer review: playlist liveness/bounds and event caps, validated skill/bookmark restores, bounded migration steps, surface gain clamp and ambient schema checks.
- Added subagent-authored skill tree, entity labels and replay bookmarks.
- Added subagent-authored audio playlists, save migration planning and settings registry.
- Added subagent-authored lag compensation, ambient audio zones and footstep surfaces.
- Added subagent-authored patrol paths, resource nodes and visibility budget.
- Added subagent-authored event scheduler, loadout presets and hit feedback.
- Added subagent-authored tween engine, spatial hash and frame budget tracker.
- Added subagent-authored procedural names, hitstop and sidechain ducking.
- Hardened wave 23 modules from peer review: bounded noise frequency, bounded curve keys, mid-run replay tests and validated cooldown snapshots.
- Added subagent-authored procedural noise, cooldown manager and curve evaluator.
- Added subagent-authored faction reputation, shop economy and fog of war.
- Added subagent-authored achievement tracker, quest log and dialogue tree.
- Added subagent-authored loot tables, status effects and XP progression.
- Added subagent-authored path tracing cache, build profiles and animation montage.
- Added subagent-authored perceptual image metrics, quadric mesh simplification and impostor LOD.
- Added subagent-authored motion matching, formation AI and crafting.
- Added subagent-authored waveform synthesis, equipment slots and spawn director.
- Hardened wave 11 subsystems from peer review: functional ragdoll joints/stiffness, fluid dt/state bounds, occlusion gain smoothing and live engine reports.
- Added subagent-authored fluid field, ragdoll joints and audio occlusion.
- Added subagent-authored inventory, biquad audio filter and subtitle scheduler.
- Added subagent-authored temporal upscale, rectangular area lights and screen-space refraction (CPU-first).
- Added subagent-authored audio dynamics, per-entity health and fuzzy command palette.
- Added subagent-authored network link simulation, localization catalogs and asset reference graph.
- Hardened subagent-authored subsystems from peer review: cloth velocity replay, destruction finite-state and area partition, exposure finiteness, GI intensity isolation.
- Added subagent-authored screen-space GI, subsurface scattering and Voronoi destruction.
- Added deterministic auto exposure, Verlet cloth and day/weather cycle from subagent-authored modules.
- Added deterministic planar reflections with compute UV offsets and GPU projection.
- Added deterministic light shafts with compute radial accumulation and GPU presentation.
- Added deterministic subpixel morphological anti-aliasing with compute edge detection and GPU blend.
- Added deterministic color grading with compute LUT generation and GPU application.
- Added deterministic irradiance volumes with compute ambient samples and GPU slice visualization.
- Added deterministic light cookies with compute attenuation and GPU projection.
- Added deterministic volumetric clouds with compute density generation and GPU sky presentation.
- Added deterministic procedural scatter with replayable placement and GPU instanced rendering.
- Added deterministic wind fields with compute vector generation and GPU visualization.
- Added deterministic film grain with compute noise and GPU application.
- Added deterministic chromatic aberration with compute offsets and GPU channel application.
- Added deterministic filmic tone mapping with compute LUT generation and GPU application.
- Added deterministic analytic atmosphere with compute sky luminance and GPU presentation.
- Added deterministic camera motion blur with compute velocity accumulation and GPU presentation.
- Added deterministic screen-space ambient occlusion with compute generation and GPU compositing.
- Added deterministic depth of field with compute circle-of-confusion and GPU bokeh presentation.
- Added deterministic motion-vector generation with compute output and GPU visualization.
- Added deterministic temporal anti-aliasing with compute history resolve and wgpu presentation.
- Added deterministic reflection probe streaming with priority ranking and serialized settings.
- Added GPU-driven particle force fields with serialized attract/repel/vortex acceleration.
- Added GPU-driven mesh cluster LOD with compute selection and hardware-verified rendering.
- Added deterministic texture atlas packing with serialized collision-free layouts.
- Added deterministic quantized animation compression with replayable decompression.
- Added deterministic audio reverb zones with serialized impulse responses and fixed-step convolution.
- Added deterministic screen-space contact shadows with compute occlusion and wgpu compositing.
- Added deterministic screen-space reflections with compute ray tracing and wgpu compositing.
- Added a deterministic gameplay event bus with serialized subscriptions and replayable delivery.
- Added deterministic volumetric fog with compute density integration and wgpu compositing.
- Added hierarchical gameplay tags with serialized queries and parent-aware matching.
- Added deterministic decals with serialized definitions, fixed-step fading and wgpu projection.
- Added versioned save-game slots with checksum verification and legacy schema migration.
- Added a deterministic ocean surface with fixed-step inverse-FFT waves and wgpu PBR rendering.
- Added deterministic terrain material splatting with serialized layers, fixed-step masks, GPU blending and asset-browser editing.
- Added GPU-driven virtual shadow maps with compute light culling, atlas depth rendering and serialized settings.
- Added deterministic gameplay abilities with cooldowns, resources, timed effects and widget-backed editor graphs.
- Added a stateful fixed-step behavior-tree runtime with serialized blackboard and widget-backed editor graph editing.
- Added deterministic animation retargeting with serialized skeleton mappings and fixed-step target pose evaluation.
- Added a deterministic fixed-step character motor with capsule collider, jump timing, serialized tuning and engine wiring.
- Added GPU-driven terrain clipmap streaming with serialized settings, compute tile-LOD selection and wgpu rendering.
- Added GPU-generated indirect draw arguments from HiZ visibility with wgpu draw_indirect rendering.
- Added GPU-driven hierarchical-Z occlusion culling with serializable settings, compute visibility buffers and engine wiring.
- Added GPU compute particle simulation with serialized emitters, fixed-step integration and hardware-rendered particles.
- Added deterministic virtual-texture feedback page tables, serialized page-cache state and wgpu virtual-texture sampling.
- Routed real winit keyboard, pointer and resize events into editor keybinding dispatch and GUI widget picking.
- Added serializable dockable editor layouts with keybinding command dispatch through the retained-mode widget layer.
- Added an authoritative fixed-step networking runtime with prediction reconciliation and serialized replay verification.
- Added serialized reflection probes, deterministic cubemap capture and IBL convolution wired into the WGSL PBR renderer.
- Added variant-aware prefab/scene documents with multi-document undo/redo and asset-browser refresh.
- Integrated the deterministic spatial-grid broadphase into fixed-step physics with pair-equivalence verification, a benchmark and an engine physics report.
- Added deterministic content-hash hot reload with transitive dependency invalidation and asset-browser refresh.
- Added a deterministic animation state-graph runtime with serializable controllers, fixed-step blending/evaluation and editor graph widgets.
- Added a deterministic visual-scripting runtime with serializable graphs, a fixed-step interpreter, reversible editor graph editing and wgpu GUI overlay rendering.
- Replaced the CPU clustered-light composite with a WGSL deferred fragment pass that samples G-buffer textures and compute-culled storage buffers directly on the GPU.
- Replaced CPU clustered culling with a real wgpu compute shader using storage buffers for light lists, verified against the CPU reference on hardware.
- Added deterministic clustered many-light culling, GI probe sampling and clustered deferred compositing over the wgpu G-buffer path.
- Added spatial world partitioning with dependency-aware streaming, per-frame budgets, engine runtime wiring and hardware throughput benchmarks.
- Added deterministic archetype/chunk ECS storage with change detection, parallel chunk scheduling, benchmarks and engine runtime mirroring.
- Added drawn editor GUI widgets: inspector fields, timeline tracks and asset cards in a deterministic wgpu overlay with picking.
- Added cross-compiled linked engine binaries for Windows PE and Linux ELF with per-target digests, manifests and host-appropriate launch checks.
- Added packaging of the fully linked cargo release engine binary with digest manifest and real hardware launch verification.
- Added deterministic native PE/ELF launcher binaries with digest verification and real host execution in platform packages.
- Added interactive node-graph editing in the winit window: pointer hit-testing, node dragging, edge creation and undoable property edits.
- Added a node-graph editor layer with undo/redo, transform/material/light property widgets, asset drag-drop and a wgpu deferred viewport preview.
- Added real deterministic Windows/Linux/Web launcher payloads with digest verification and an actual Windows host launch check.
- Added embedded FBX PNG textures with validated material slots, RGBA decoding and glTF parity.
- Added deterministic Windows/Linux/Web cook targets with byte-stable bundled packages, launchers and digests.
- Extended binary FBX import to mesh geometry with positions, normals, UVs, indices, material slots and blend shapes, verified against OBJ and glTF.
- Added a deterministic binary FBX 7.x subset importer/writer with glTF and ASCII parity, detected by header magic in the production asset pipeline.
- Added real-time priority asset streaming with resident/byte budgets, eviction feedback and an asset-server pump that unloads evicted handles.
- Added a normalised production asset importer for glTF/FBX materials, skins and animations with dependency streaming and hardware parity benchmarks.
- Added a deterministic content cook pipeline: dependency graph, source digests, incremental rebuild reports, cooked output files and bundled export.
- Added deterministic inspector, timeline and asset-browser widgets with editor routes, surface state and wgpu overlay rendering.
- Wired viewport/gizmo state into the winit editor surface and wgpu: projected coloured gizmo quads, mouse-axis picking and a naga-validated gizmo shader.
- Added deterministic visual-editor authoring: orbit viewport camera, projected transform gizmos, inspector status and new viewport/gizmo routes on editor state and the engine.
- Added weighted-blended order-independent transparency with a deferred compositor, opt-in frame-graph stage and wgpu MRT accumulation/resolve.
- Added deterministic GI bake: probe-grid irradiance with ray occlusion, lightmap atlas PNG export and indirect lighting in deferred shading.
- Added a deterministic G-buffer: albedo/normal/depth targets, deferred lighting, opt-in frame-graph stages and a wgpu MRT render path.
- Added deterministic deferred rendering: practical cascade shadow splits, seeded SSAO post-processing, opt-in frame-graph stages and a wgpu deferred entry point.
- Added deterministic texture authoring: premultiplied mip chains, name-sorted atlas packing with UVs, validated material slots and RGBA PNG export, loaded through the asset server.
- Added deterministic polygon navmesh routing with LOS smoothing and sight/hearing perception that feeds named behavior-tree facts.
- Added deterministic two-bone IK: pole-vector bend plane, reach and joint-limit clamping, pose constraints in animation state machines and an engine entry point.
- Consolidated 71 integration-test binaries into one `tests/all.rs` harness
  and unified dev/test build profiles; all 682 tests still pass.
- Added `ease-in`, `ease-out` and `ease-in-out` animation keyframe modes
  with exact endpoints and deterministic Vec3/Quat sampling.
- Restored the AIKit project gate to the Rust-only engine: Cargo tests, CLI
  mechanics, deterministic trace pin, headless frame, release build, hygiene,
  secrets and documentation freshness.
- Replaced whole-scene editor clones with bounded persistent deltas; the
  2,000-transition debug regression now completes in about 0.25 seconds.
- Added validated `Material.opacity`, backward-compatible scene/library JSON,
  material graphs, content digests and glTF `BLEND`/`MASK` import.
- Added deterministic software alpha blending: opaque draws first, transparent
  draws far-to-near, depth testing without transparent depth writes. The
  optional wgpu tier does not yet forward opacity.
- Added closed-stdin CLI dogfooding for describe/simulate/headless golden paths,
  cross-process trace equality and actionable hostile-input failures.
- Corrected wgpu frame timing: both timestamps now belong to the render pass
  around its draws, excluding host preparation, polling and pixel conversion;
  uninstrumented closures fail instead of returning misleading timings.
- Added wgpu opacity for unlit, lit and PBR scene paths with sorted alpha
  blending, no transparent depth writes and aligned per-node dynamic uniforms.
  PBR forwards opacity through the reserved `exposure.w` slot without changing
  its 128-float layout.
- Extended wgpu opacity to textured content and hard/soft shadowed paths.
  Content retains its original opaque batch and adds a separate transparent
  material/texture-alpha batch; both paths sort transparent nodes far-to-near
  and disable transparent depth writes.
- Added deterministic Coulomb contact friction and revolute-joint constraints
  with anchor alignment, relative angular-axis limits and joint reporting.
  Existing bodies remain frictionless by default.
- Integrated dynamic-body angular velocity into normalized quaternion
  orientation. Revolute anchors and hinge axes now rotate with their bodies.
- Added shape-derived sphere and solid-box inertia tensors with world-space
  inverse-inertia application. Revolute hinge constraints now solve their
  perpendicular effective-mass matrix instead of assuming isotropic inertia.
- Added orientation-aware narrowphase: sphere/box tests convert into box-local
  space and box/box contacts use deterministic 15-axis SAT with minimum-overlap
  normals. Identity orientation preserves the previous positive-axis tie break.
- Added deterministic contact points and angular normal-impulse response.
  Contact effective mass includes world inverse inertia at each lever arm, so
  off-center impacts spin dynamic bodies while static bodies stay torque-free;
  existing linear Coulomb friction remains unchanged.
- Added optional revolute-joint velocity motors and signed angular limits.
  Motor impulses respect torque times fixed dt, limits recover from outside the
  authored range and override outward motor motion at the boundary, all through
  the existing world-space axial effective-mass solve.
- Added damped revolute springs with signed targets and bounded torque, plus
  optional break thresholds. Constraint impulses whose per-step torque exceeds
  the threshold detach the joint before that impulse is applied.
- Added the `netcode` multiplayer foundation: versioned CRC32-checked binary
  packets, nonblocking UDP transport and bounded deterministic lockstep input
  assembly with duplicate/conflict/tick validation and loopback integration tests.
- Added authoritative snapshot replication over the existing snapshot packet:
  finite numeric state, bounded out-of-order client history, deterministic
  interpolation, late-client initial sync, per-client contiguous acknowledgements
  and explicit oldest-first retransmission with eviction-aware expiry.
- Added deterministic client prediction and reconciliation: games supply a pure
  fixed-step Predictor, clients emit ordered Input packets, replay bounded
  unacknowledged inputs over newer authority and expose pending packets for
  redundant resend. Invalid transitions and replay failures are transactional.
- Added optional render-only prediction correction smoothing with deterministic
  exponential decay. Simulation, confirmation and input history stay unchanged.
- Added protocol-v2 reconnect sessions: deterministic tokens, bounded tick-based
  leases, heartbeat extension, acknowledged-tick Resume/Resumed packets and
  loopback reconnection tests. Tokens are identifiers, not authentication.
- Added transactional reconnect snapshot resync: servers rebuild bounded
  inclusive retained ranges and track delivery, while clients detect missing
  ticks before accepting resumed state.
- Added protocol-v3 sparse snapshot deltas with exact f64 values, sorted unique
  indices, full-state fallback when compression is not smaller, strict malformed
  input rejection and loopback client reconstruction.
- Integrated opt-in per-client compression into ReplicationServer. Late joiners
  establish independent baselines, reconnect resync sends full packets to reset
  them, and default delivery/retransmission remains unchanged.
- Added optional HMAC-SHA256 packet authentication with key IDs, monotonic
  sequences, bounded replay protection and an authenticated nonblocking UDP
  transport. Existing checksummed unauthenticated packets remain unchanged.
- Added opt-in angular contact friction. Bodies can damp contact-point tangential
  slip using world inverse inertia; default linear friction and static bodies
  remain unchanged.
- Added a bounded persistent contact cache. Sorted entity pairs accumulate normal
  impulses, warm-start subsequent steps, and expire when pairs separate.
- Added deterministic editor transform snapping with JSON-configurable grid,
  rotation and scale steps plus wrapped Euler output.
- Added reproducible content bundle manifests with sorted paths, project-root
  validation, bounded reads and per-file content digests for export checks.
- Added deterministic per-session HMAC key derivation bound to identity, seed,
  token and ticks, derivable from Welcome/Resumed packets and usable by PacketAuth.
- Added four-point clipped manifolds for tangentially aligned box face contacts
  with symmetric Jacobi impulses and aggregate warm-start state. Off-center
  contacts retain the original single-point solver.
- Added atomic deterministic manifest write/read for content bundles using temp
  files, fsync and final rename.
- Integrated optional transform snapping into `editor_state` node add/update
  requests, including quaternion angle snapping and undo compatibility.
- Added `/api/transform` selection-wide translate, rotate and scale operations
  with optional snapping and one undo step per batch.
- Added deterministic node duplication with collision-free subtree ID remapping
  and one undo step per duplicated batch.
- Added batched selection deletion with root protection and one undo step.
- Added deterministic node reparenting with descendant-cycle protection and one
  undo step.
- Added KSAR1 content archive export: deterministic bytes, atomic file writes,
  manifest-aware extraction and path traversal rejection.
- Added pre-extraction archive digest verification; tampered payloads are
  rejected before any files are written.
- Added deterministic equal-power stereo panning, ADSR amplitude envelopes and
  sample-exact stereo mixdowns.
- Added listener-relative stereo placement for positional sources, retaining
  distance attenuation and named-bus routing.
- Added opt-in replication area-of-interest: deterministic per-client entity
  filtering by viewer distance, hysteresis and always-relevant ids, applied to
  initial sync, publish, resync and retransmission. Default delivery is unchanged.
- Added drainable, hysteresis-aware interest enter/leave events for deterministic
  client-side proxy spawn and despawn.
- Added deterministic rigid-body raycasts: sphere and oriented-box hits with
  surface point and world normal, nearest-hit and distance-sorted all-hit queries
  with an entity ignore set.
- Added deterministic point and sphere overlap queries over oriented rigid-body
  colliders, returning entity ids in stable order for trigger-style checks.
- Added deterministic linear audio resampling and cross-rate mixdown; resampled
  clips keep their first and last samples at the new rate.
- Added opt-in KSAR2 archive export with deterministic run-length compression,
  raw fallback and automatic KSAR1/KSAR2 verification and extraction.
- Added opt-in KSAR3 signed archives with a trailing HMAC-SHA256 tag verified
  before manifest decode or file extraction.
- Added optional directional spatial-audio cones with inner/outer angles, outer
  gain and deterministic mixing/reporting in both spatial mixers.

## 0.46.0

Rust-only engine. The Python package was removed after a 1:1 replacement; the
headless software renderer is the final backend (`GPU_PARITY.md`). The
remediation plan's six milestones are closed:

- G1: a single manifest-registration policy; `validate_project` reuses a fresh
  registry so asset-bearing projects export without a duplicate error;
  `BUILD.json` now lists nested files recursively.
- G2: `verify_determinism_across_processes` sweeps seeds in fresh processes,
  with `..._with_env` for `PYTHONHASHSEED`; the in-process gate's single-process
  limit is documented. G3 bool deltas and G8 path-sensitive report hashes are
  correct and documented.
- G4/G6: `GameModule::ui_actions` and `Engine::apply_ui_action` let games extend
  the menu; `ActionableError::from_data_load` names the offending file, and the
  CLI renders `Why:`/`Fix:` once. `keystone project validate <path>` exercises
  the data-load path.
- G5: `schema --diff FROM TO` emits a machine-diffable impact table with the
  checked-in `(version, commit, date, added_actions)` history; `schema --history`
  prints it. A contract test fails when the current version lacks a history entry.
- G7: the web layer is 28 thin resource-route modules.
- New architecture: `ecs` (components, queries, systems, commands, hierarchy,
  render queue) and `runtime` (`Application`, plugins, fixed-step loop), with a
  scene-to-ECS bridge.
- `testing::state_hash` / `full_state_hash` cover hidden replay state without
  changing the public snapshot.

### Engine parity (phases 0–4)
- One frame: `Engine` owns a mirrored ECS world and runs hierarchy, movement,
  physics and render systems each tick; `TimeScale` now affects ECS movement.
- `Engine::capture` renders the authored scene through the software rasterizer
  with scene lighting (directional/ambient/point) and post-processing
  (exposure, Reinhard/ACES, vignette); `capture_with_size` allows proof frames.
- ECS storage is a real dense sparse set with `query3`, change detection
  (`inserted_since`/`modified_since`) and deferred typed commands.
- New `physics_world`: deterministic rigid bodies, sphere/box contacts and a
  sequential-impulse solver, installed in both runtimes.
- New `asset_server`: typed handles with queued loads resolved at frame
  boundaries and a `MeshServer` for `.obj` assets.
- Deterministic chunk-parallel system execution with declared access and
  independent-batch planning; serial and parallel state hashes are identical.
- New `frame_graph`: ordered CPU passes with a real bright-pass bloom effect
  applied to captured frames.
- New `behavior_tree`: JSON behavior trees (selector/sequence/condition/action)
  ticked as an ECS system, emitting actions in stable entity order.
- Hierarchy updates now recompute only dirty subtrees using component ticks.
- `Scene::from_json` round-trips `to_json` losslessly, including full mesh
  and material data.
- New `shadow_map`: light-space depth rasterization with a configurable ground
  receiver (`Scene::shadow_ground_y`), exposed as a `shadow` frame-graph pass.
- `math3d::Mat3` and `WorldNormal` apply inverse-transpose normal transforms
  under non-uniform scale.
- New `editor_state`: stateful scene/selection/node/history API handlers with
  undo/redo, complementing the deterministic `web_routes::dispatch` contract.
- Independent systems now run concurrently over disjoint component views;
  serial and concurrent frame state is byte-identical.
- New `debug_draw`: deterministic wireframe lines and AABB edges in the
  frame-graph overlay pass.
- Opt-in device tier (`--features gpu`, `audio`, `full`): pluggable
  `GpuDevice`/`AudioDevice` traits with deterministic software/in-memory
  defaults and `gpu-devices`/`audio-devices` CLI reports. The headless default
  build is unchanged.
- The `gpu` feature now compiles a real wgpu 30 backend: `WgpuDevice` renders
  authored scene meshes (world transforms, material colors, depth-tested WGSL
  pipeline) offscreen and reads back RGBA pixels. Verified on a native
  AMD Radeon RX 9060 XT adapter; `cargo test --features full` passes.
- The GPU path adds lighting (normal-based Lambert + ambient) and a real
  shadow-map pass; the light projection uses WebGPU `[0,1]` depth convention.
- The `audio` feature adds `CpalAudioDevice`, playing PCM buffers on the
  system default output device with rate validation.
- The `shader` feature adds WGSL asset loading, naga validation and
  `keystone shader --list | validate <dir>`.
- The `window` feature adds `window_surface` with an editor state mirror and a
  real winit window for the native editor surface.
- New `pbr` module is the pure-Rust Cook-Torrance spec mirrored by a WGSL PBR
  shader: metallic/roughness/emissive and directional light now reach the GPU,
  with ACES/Reinhard tone mapping. Five offline tests pin the BRDF terms.
- New `gpu_skinning` packs a 64-bone palette and drives a WGSL skinning vertex
  stage over the existing 19-float stream; five offline tests pin the layout
  and a hardware test verifies moving a bone changes the rendered frame.
- New `lod` module selects detail by distance/screen error with hysteresis and
  caps resident entries with a farthest-first budget; five offline tests pin
  the streaming decisions.
- New `content_pipeline` loads the authored sample scene (textured PBR, skinned
  character, LOD meshes) and the wgpu tier renders it with a textured PBR
  shader; a hardware test verifies texture and animation change pixels.
- Shadowed surfaces now use 3x3 PCF soft shadows (hardware test verifies the
  penumbra changes). New `instance_stream` packs 100k instances with LOD
  selection and renders them in one instanced draw.
- Measured 1080p throughput is 10.51 FPS (15 nodes) and 100k instanced cubes
  run at 2.92 FPS at 320x240 — both far below the 60+ FPS Unreal/Unity target.

## 0.45.0

Shipped features at this release, grouped by capability. Later sections record
changes that do not bump the release number yet.

### Rendering
- OpenGL 3.3 core forward renderer: GLSL 330, indexed meshes, depth/culling,
  Blinn-Phong and PBR shading, sRGB pipeline, directional shadows, post
  color-grade, bloom diffusion and point-sprite particles.
- Deterministic CPU frustum culling, GPU hardware instancing, static batch
  planning and world-space merge, plus skin-aware merge.

### Scene and assets
- Scene graph with stable node IDs, tags, layers, typed components and
  cached GPU meshes.
- Asset registry with content digests, dependency ordering, hot reload and
  recoverable library deletes.
- glTF/GLB import with PBR materials, textures, skins and TRS hierarchies.
- Versioned scene snapshots (schema 6), structured scene diffs and bounded
  undo/redo.

### Simulation
- Fixed-step clock with a bounded catch-up budget.
- Rays, AABB and sphere queries, sphere pushout, spatial-grid broadphase,
  AABB character movement, trigger tracking and filtered raycasts.
- Seeded CPU particle emitters with swept collision, bounce, friction and
  contact-kill.

### Animation
- Keyframe clips, looping controller, crossfade blending, timed events and
  pose application.
- 1D blend spaces, blend states, parameter-driven state machines and
  file-backed `.kanim` / `.kstate` libraries.
- Blend states loop, wrap and crossfade at the blend space's own duration.

### Tooling and AI
- Headless simulation and rendering with machine-readable frame reports
  (report schema 11) and visual pixel diffs.
- Deterministic discovery (`--describe`), `--verify-determinism`,
  `--expect-hash` and pinned baselines.
- Seeded bot playtester with transcripts and fairness validation.
- Local web console, scene editor (editor schema 59) and WebGL2 viewer.

### Adoption fixes
- `GameModule.bind_input(mapping)` lets a game bind its own live controls;
  the engine merges them over its defaults and reports the hook in
  `--describe` under `capabilities.input_bind_hook`.
- `InputMap.unbound_buttons()` reports declared buttons that no binding can
  produce, so a misleading `actions()` contract is visible.
- The real key table includes the number row, `InputMap.unknown_keys()` and
  `Engine.unbound_buttons`/`unknown_keys` expose dead bindings after the game
  hook, and `--describe` reports `capabilities.input_keys`.
- `AssetRegistry.reload(scene)` refreshes sources and rebinds live scene
  nodes, registered materials and inline textures, reporting `rebound` and
  `registry_rebound`. The web editor now calls the same core rule.
- `python -m keystone --version` prints the release version; the version is
  single-sourced through `keystone/_version.py`.
- `--frames` rejects 0 instead of silently running 1 or 120 frames.
- Component documents reject unknown keys and unknown dataclass fields.
- `apply_pose(scene, pose, mask={...})` writes only the named channels, so a
  game can animate rotation/scale while its simulation owns position.
- `PerspectiveCamera.up()` and `basis()` expose the camera frame for viewmodel
  and billboard work instead of hand-derived cross products.
- `plan_batches` reports `node_draws` and `instanced_calls` beside the
  compatibility `draw_calls`, so a plan metric states what it counts.
- `Canvas` measures and aligns text: `text_width`, `line_height`, `fit_text`,
  `text_right` and `text_center`, matching the shared font metrics.
- `TextureData.pattern("cell"|"grid"|"panel"|"rivets"|"noise")` builds
  deterministic procedural textures with a seed. The margin presets are linear
  in pixel count (panel 180ms -> 2ms, rivets 288ms -> 6.5ms at 512x512) and
  `MAX_PATTERN_SIZE` caps a single allocation at 16 MB.
- `keystone.testing.scene_fingerprint` and `assert_scene_budget` let a testbed
  pin content and coarse budgets instead of exact node counts.
- `run_bot(..., on_frame=, on_event=, events=)` reports read-only per-frame
  telemetry and named frame events without altering the transcript or hash.
- `--policy package.module:factory` registers a game's own bot policy;
  `keystone.playtest.load_policy` resolves built-ins and module factories.
- Locked editor nodes now also reject `set_node` and `set_selection_properties`;
  previously a lock could be bypassed by renaming, re-layering, re-tagging,
  hiding or bulk-editing the node.
- Scene snapshots and animation clips serialize every vector component as a
  float, so a document no longer changes textually across one save/load cycle
  when a consumer built a `Vec3`/`Quat` from ints.
- WAV decoding scales both signs by 32767 and clamps to [-1, 1], so a round
  trip is symmetric; negatives no longer drift toward zero while positives do
  not, and full-scale +/-1.0 now round-trips exactly.
- A failure after the game loads now reports "could not finish" with advice
  naming the failing step; previously every failure claimed the game factory
  was invalid, and a corrupt `--compare-baseline` report leaked a raw JSON
  decoder message.
- A frame report's node `bbox` is now the on-screen silhouette clipped at the
  near plane, so a ground plane under the camera spans the frame instead of
  collapsing to the zero-height line of its far edge.
- A `--project` load failure now points at the `game` field in `keystone.json`;
  previously it advised passing `--game`, which the project already supplies.
- An editor action that returns 400 now carries a `fix` matched to its cause
  (such as `--scene-dir` for a missing scene library) instead of the same
  transform-values hint for every failure.
- A scene can now hold multiple point lights (`Scene.point_lights`, up to
  eight lit at once). `scene.point_light` still reads and writes the first
  light, so existing code is unchanged.
- `Node.sprite` places a camera-facing billboard (`Sprite(size, color, alpha)`)
  as scene content; sprites no longer require a particle emitter, and the
  frame report gives a sprite-only node the bbox and description it draws.
- A sprite now survives prefab capture and instantiation, editor undo, and the
  web `set_node` action (which accepts a partial mapping or `null` to clear).
- `--describe` advertises `sprite_nodes` and `point_lights`, both engine
  schemas list `sprite`, and the scene export emits it, so an agent can find
  the features from the discovery payload.
- Static batch and instancing groups now key on `keystone.content` mesh and
  material digests instead of Python object identity, so two separately
  loaded copies of one asset share a group. Digest results are cached per
  immutable payload, and the asset registry uses the same digest stream.
- `CameraRig(camera)` syncs a scene root to the camera pose and `attach()`
  places ordinary nodes at camera-space offsets on the reserved `overlay`
  layer. The renderer draws that layer after a depth clear, so level
  geometry cannot occlude a viewmodel or reticle, and world culling, batch
  plans, merges and shadows skip it. The renderer reports `overlay_calls`,
  `overlay_triangles` and `overlay_nodes`, and `--describe` advertises
  `camera_rig` and `overlay_layer`.
- `AnimationClip.bind({"subject": "enemy-07"})` returns a copy of a clip
  retargeted onto other node ids, with an optional `name` so one authored
  motion can be registered per pooled slot. Unknown source ids are rejected
  with the ids the clip does animate, and `--describe` reports
  `capabilities.animation_binding`.
- HUD layout widgets `label_row`, `table`, `progress_bar` and `badge` measure
  text with the shared font metric and clamp every draw to the canvas, so a
  right-anchored row stays inside the frame at narrow viewports. The engine
  overlay truncates its own right panel at the same edge.
- `keystone.evidence` adds deterministic capture routes: `Route` runs a
  per-frame `stage` callback over an engine, `capture_route` writes one PNG
  and frame report per named checkpoint plus a route hash, and
  `diff_evidence` compares two runs per label. `--describe` reports
  `capabilities.evidence`.
- The README now keeps a condensed orientation tree and links to
  `docs/TREE.md`, which carries the full annotated module and test map. The
  split restores room under the README size limit for feature documentation.
- `keystone.pathfinding` adds immutable `NavGrid` and deterministic A*:
  `find_path()` searches 4 or 8 neighbours, refuses to cut wall corners,
  returns path/cost/expansion evidence, and `path_report()` emits a JSON-safe
  route summary. `--describe` reports `capabilities.pathfinding`.
- `keystone.navigation` adds `PathFollower`, `grid_path_points` and
  `navigation_report`: a follower turns a route into wish velocity for
  `CharacterController`, advances from the reported position (so collisions
  cannot make it skip waypoints), and reports JSON-safe progress.
  `--describe` reports `capabilities.navigation`.
- `keystone.audio_spatial` adds `SoundSource`, `distance_gain`, `spatial_mix`
  and `spatial_report`: linear distance attenuation inside a near/far range,
  deterministic mixdown through the existing buses, and JSON-safe per-source
  audibility. `--describe` reports `capabilities.spatial_audio`.
- `keystone.nav_authoring` derives a `NavGrid` from the same AABBs a character
  collides with (`scene_boxes` collects visible world meshes and skips the
  camera-relative overlay; `grid_from_boxes` inflates by a clearance radius
  on X/Z) and persists grids as schema-1 documents (`NavGrid.to_dict`/
  `from_dict`, `write_navgrid`, `read_navgrid`). `--describe` reports
  `capabilities.nav_authoring`.
- `line_of_sight()` and `smooth_path()` test grid segments cell by cell with
  the same corner rule as movement and greedily drop redundant waypoints, so
  a smoothed A* route stays legal while using fewer points. `--describe`
  reports `capabilities.path_smoothing`.
- `keystone.picking` adds `raycast_scene`, `SceneHit` and `hit_report`: a ray
  returns the nearest visible mesh node with world distance and contact
  point, skipping hidden, overlay, layer-filtered and ignored nodes.
  `--describe` reports `capabilities.scene_raycast`.
- `ray_aabb` and `ray_sphere` now return world-unit distances for non-unit
  ray directions; they normalized the direction and scaled the result again.
- `keystone.persistence` adds `VersionedStore` and `LoadResult`: schema
  migrations, unsupported-schema refusal without touching the file,
  quarantine with `.bak` fallback, default factories, validation and an
  advisory lock with stale reclamation. `--describe` reports
  `capabilities.persistence`.
- `CameraShaker` composes a `CameraShake` offset onto an immutable base
  camera pose, in world or camera-local space, and reports base, pose and
  shake state. `--describe` reports `capabilities.camera_shaker`.
- `keystone.camera_path` adds `CameraKey`, `CameraPose`, `CameraPath` and
  `CameraPathPlayer` plus two reports: timed keys sampled through a
  non-uniform Catmull-Rom position spline with slerped orientation and linear
  lens keys, a loop duration that closes the return leg with continuous seam
  position and velocity, and one-shot clamping or looping playback with
  speed, seek, reset and done state. `CameraPose.to_camera()` builds a new
  camera from the pose without mutating a base. `--describe` reports
  `capabilities.camera_path` and `camera_path_player`.
- `keystone.camera_path` gains a schema-1 document
  (`camera_path_to_dict`/`camera_path_from_dict`) that stores quaternions in
  engine order `[x, y, z, w]`, defaults an omitted rotation and lens, writes a
  loop duration only for looping paths, and refuses schema drift, unknown
  keys, malformed numbers and a duration that disagrees with the loop flag.
  `CameraPathLibrary` stores `.kpath` files with safe names, atomic writes,
  rename, duplicate, per-entry error reporting and recoverable trash deletes.
  `--describe` reports `capabilities.camera_path_library`.
- The editor gains `save_camera_path`, `delete_camera_path`,
  `restore_camera_path` and `preview_camera_path` (editor schema 63) backed by
  a `--camera-path-dir` library directory (default for `--project`:
  `DIR/paths`). The editor document lists `camera_paths`,
  `trash.camera_paths`, `camera_path_preview` and `workspace.camera_path_dir`;
  preview accepts a library name or an inline document, samples a pose and
  never touches the scene or undo history.
- Editor schema 64 adds `load_camera_path`, which returns
  `camera_path_document` (`name`, normalized path document) for editing, and
  the console gains a camera path panel that loads, previews (moving the
  scene view camera to the sampled pose), saves, deletes and restores
  `.kpath` entries.
- Camera path keys are authorable from a live view: `CameraKey.from_camera`
  and `from_view` capture an engine camera's heading and lens, `camera_key_from_dict`
  parses one key, and `insert_camera_key`/`remove_camera_key` edit a path
  immutably while preserving its loop shape and the anchoring key at time 0.
  Editor schema 65 adds `set_camera_path_key` (scene camera or explicit
  pose, replacing within 1e-6s) and `remove_camera_path_key`, both reporting
  `camera_path_key` and refreshing `camera_path_document`; the console gains
  Set key from view and Remove key. `preview_camera_path` no longer marks the
  scene dirty.
- Camera paths rename and duplicate through the editor: `rename_camera_path`
  and `duplicate_camera_path` (editor schema 66) take `name` plus `new_name`,
  answer 400 on a live target, 404 on a missing source, and refresh
  `camera_path_document` under the new name. The console adds a New name
  input with Rename and Duplicate buttons.
- The console plays camera paths: a Play path/Pause path toggle samples
  preview_camera_path on the animation preview loop, wraps a looping path,
  stops a one-shot path at its duration with the final pose applied, halts
  on any editor action, and refreshes the path readout without re-rendering
  the hierarchy or the JSON editor.
- The console timeline scrubs camera paths: a range input follows the
  preview time, takes its maximum from the previewed path duration, stops
  playback while dragging and previews the chosen time on release. Playback
  moves the slider with the clock.
- The 120-frame CubeDemo canonical hash is pinned in `tests/test_headless.py`
  (`772cac5232a0947b8f6d1914a5cf0cde`), so accidental simulation drift fails
  the ordinary test gate instead of only a manual check. The architecture
  table drops its duplicate basic Replay row, and the README roadmap stops
  listing the shipped post chain as remaining work.
- `.aikit/project.json` now gates the documented canonical commands:
  `describe`, `determinism` (`--verify-determinism --frames 120`),
  `golden_hash` (`--simulate --frames 120 --expect-hash 772cac...`) and
  `headless` (`--headless --frames 1 --size 64x48 --no-ui`, writing only
  under `.git/`). `aikit check keystone` runs 10 gates and reports no
  documented-command advisories.
- `camera_path_route(path, frames=..., step=..., checkpoints=...)` builds a
  deterministic evidence capture route from an authored camera path: frame 1
  samples time 0, each later frame advances one step, looping paths wrap and
  one-shot paths hold their final pose, the scene camera near/far range is
  preserved, and the default checkpoint is the final frame.
- `CameraPose.blend(other, factor)` adds camera transitions: position and
  lens lerp while heading slerps on the shortest arc, including mirrored
  target quaternions, and the blended pose keeps composing with `to_camera`,
  `CameraShaker` and camera paths. `--describe` reports
  `capabilities.camera_pose_blend` and now also names the camera-path
  evidence route as `capabilities.camera_path_route`.
- `keystone.camera_shake` adds `CameraShake`, `ShakeOffset` and
  `shake_report`: trauma accumulation, linear decay, seeded sine noise and a
  deterministic position/yaw/pitch offset for game feel.
  `--describe` reports `capabilities.camera_shake`.
- `Canvas.line()` and `Canvas.frame()` add clipped pixel lines with a square
  brush and rectangular outlines, useful for minimaps, pointers and debug
  HUDs. `--describe` reports `capabilities.ui_shapes`.
- `Canvas.image()` adds textured HUD quads with UV subrects, tint, alpha
  and clipping; `UiRenderer` draws them with a cached clamp-to-edge texture
  pass after color primitives. `--describe` reports
  `capabilities.ui_images`.
- `Canvas.paragraph()` and `keystone.ui.font.wrap_text()` wrap HUD text at
  word boundaries, preserve explicit newlines and blank lines, truncate an
  overlong single word and return the height used. `--describe` reports
  `capabilities.ui_text_wrap`.
- `PostSettings.anti_alias` accepts `none` or `fxaa`: an opt-in
  full-screen FXAA pass renders through the color FBOs and blends luma
  edges, leaving uniform frames and the default path byte-identical.
  Snapshots, scene export (schema 5), editor `set_scene` (schema 62) and
  renderer stats (`post_aa`) carry it; `--describe` reports
  `capabilities.post_fxaa`.
- `PostSettings` gains `exposure` (default 1.12) and `vignette` (default
  0.28): the shaders read both, snapshots persist them, `set_scene` accepts
  `environment.exposure`/`vignette`, and renderer stats report them.
  Defaults preserve every existing frame; scene export schema is 4 and
  editor schema 61.
- `PostSettings` gains `tone` (`none`, `reinhard`, `aces`): the post grade
  optionally tonemaps linear colour before exposure/vignette, persists the
  choice in snapshots, exposes it through `set_scene` and scene export, and
  reports it in renderer stats. `--describe` reports
  `capabilities.post_tonemap`. Scene export schema is 3, editor schema 60.
- The editor gains `trace_navgrid`: it walks a fresh `NavAgent` from a
  start cell toward a goal under a frame budget and reports `found`,
  `reached`, `steps` and the final body state, so an AI can prove a level is
  walkable through the same JSON API.
- The editor gains `route_navgrid`: it runs A* on a schema-1 nav-grid
  document between two cells with optional diagonals and line-of-sight
  smoothing, returning the path report, the raw route and the smoothed
  route under `navgrid_route`.
- The editor gains `inspect_navgrid` and `bake_navgrid`: the first validates
  a schema-1 nav-grid document and reports counts, the second derives a grid
  from the scene's visible meshes with optional layer, origin, cell size and
  clearance and returns the document for persistence. The editor document
  exposes `navgrid` and `navgrid_bake`.
- The editor gains `inspect_tilemap` and `build_tilemap`: the first reports
  a tile-map document's counts and bounds, the second applies the merged
  mesh to a scene node through undo history, with schema examples and
  document fields. The editor document exposes `tilemap` and
  `tilemap_build`.
- `keystone.tilemap` adds an immutable `TileMap` with exact `AABB`
  colliders per solid cell, a merged floor-and-wall `MeshData` in one draw,
  `with_cell()` copies, schema-1 documents and a JSON-safe
  `tilemap_report()`. `--describe` reports `capabilities.tilemap`.
- `keystone.nav_agent` adds `NavAgent` and `nav_agent_report`: one object
  composes A*, smoothing, waypoint following, separation steering and
  `CharacterController`; `set_goal` plans once, `replan` re-runs, and `step`
  moves the body against colliders with optional neighbour avoidance while
  returning JSON-safe progress. `--describe` reports `capabilities.nav_agent`.
- `keystone.steering` adds deterministic `Agent`, `seek`, `arrive`,
  `separation`, `steer` and `steering_report`: pure wish-velocity shaping
  with quadratic contact repulsion and a max-speed clamp, no time step or
  hidden state. `--describe` reports `capabilities.steering`.
- The editor gains `preview_blend_space2d`: it samples a 2D blend space at
  `x`, `y` and `time`, applies the pose through undo history (or
  `record: false`), and reports the axes and parameters. `--describe`
  reports `capabilities.animation_preview_blend_2d`.
- Animation states can drive a `BlendSpace2D`: a state takes
  `blend_space2d` plus two parameter names, samples the bilinear grid from
  live machine parameters, round-trips through `.kstate` documents and
  reports axes and parameters. A state may use one space kind only.
  `--describe` reports `capabilities.animation_state_blend_2d`.
- The itemised feature list moved from the README into
  `docs/FEATURES.md`; the README keeps a one-paragraph summary and a link,
  restoring room under its size gate for future feature notes.
- `RootMotionPresenter` places a container node at a `RootMotionBody`'s
  position and yaw (keeping scale) and applies the in-place pose to its
  children, keeping movement, collision and presentation in sync.
  `--describe` reports `capabilities.root_motion_presenter`.
- `RootMotionBody` drives a `CharacterController` body from a root-motion
  clip: each step converts horizontal motion into wish velocity, accumulates
  the turn, moves against colliders and returns an in-place pose plus the
  consumed delta. `--describe` reports `capabilities.root_motion_body`.
- `RootMotionPlayer` advances one clip and returns its pose plus the root
  delta consumed, composing loop wraps and full cycles, clamping non-loop
  playback and reporting clip, node, time, looped and done.
  `--describe` reports `capabilities.root_motion_player`.
- `keystone.root_motion` adds `RootMotion`, `extract_root_motion`,
  `in_place_pose` and `root_motion_report`: a clip's root delta between two
  times (planar or full), its yaw, and a copy of a pose with the root reset
  to a reference transform. `--describe` reports `capabilities.root_motion`.
- `keystone.rng` adds deterministic SplitMix64 `RandomStream` and
  `RandomStreamState`: uniform/random/randint/choice/shuffled, labelled
  forks and snapshot/restore, with the published reference vector pinned by
  tests. `--describe` reports `capabilities.deterministic_random`.
- `BlendSpace2D` and `BlendSample2D` add bilinear two-parameter blend
  spaces over complete rectangular grids, with canonical sample order,
  schema-1 documents, strict validation and JSON-safe reports.
  `--describe` reports `capabilities.animation_blend_2d`.
- `overlap_scene()` and `overlap_report()` add sphere and AABB area queries
  over visible mesh bounds, sorted by distance then node id with the picking
  filters. `--describe` reports `capabilities.scene_overlap`.
