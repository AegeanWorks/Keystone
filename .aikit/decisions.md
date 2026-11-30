# Decisions

Why this project is built the way it is, oldest first. One entry per decision that changes a
contract, a dependency, a data format or the architecture; IDs are consecutive and never reused.

<!-- Entry format:
## ADR-NNN: <decision in one line>
- **Date**: YYYY-MM-DD
- **Status**: Accepted
- **Context**: <what forced the decision>
- **Decision**: <what was decided>
- **Consequences**: <what follows, including what it costs>
-->

### ADR-001: Render on the GPU with OpenGL 3.3 core

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The request was a performance-first 3D engine. This machine has a working OpenGL 3.3 core driver but no Rust or C/C++ toolchain, and a CPU Python rasterizer would not meet the performance goal.
- **Decision**: Use GLFW for the window/context and PyOpenGL for a GLSL 330 pipeline. Keep the renderer behind `keystone/gpu/` so a different graphics API can be added without changing scene or geometry code.
- **Consequences**: Real GPU rasterization and interactive frame rates without a native build step. The project requires an OpenGL 3.3 driver; machines without one fail at startup with a `Why:`/`Fix:` message. GLFW and PyOpenGL are declared dependencies.

### ADR-002: Keep the engine core Python-only and column-major

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The engine must be readable, testable and fast enough for the demo without a compiler. The renderer needs matrix data in the layout OpenGL consumes.
- **Decision**: Implement math, scene, geometry and asset loading in pure Python, with `numpy` only at the GPU buffer boundary. Store `Mat4` column-major and expose `flat()` for direct uniform upload; keep vectors and transforms immutable.
- **Consequences**: No C extension or native build, and tests run with the standard Python toolchain. Per-object Python work remains the scaling limit for very large scenes; batching and instancing are future work.

### ADR-003: Verify rendering headlessly and cache GPU buffers by mesh identity

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: Agents and CI cannot rely on a visible window or a human looking at the screen, yet renderer regressions must be caught. Re-uploading static meshes every frame would waste bandwidth.
- **Decision**: Create a hidden GLFW window for integration tests, read pixels with `glReadPixels`, and write PNG frames with a stdlib writer. Upload each immutable `MeshData` once into a VAO/VBO/EBO and cache it by identity in `Renderer`.
- **Consequences**: Renderer behaviour is observable in automated tests and screenshots, and static geometry has no per-frame upload cost. Tests require a machine with an OpenGL 3.3 context; the dependency is documented in the README.

### ADR-004: Make a deterministic seeded expedition the engine core

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: Rendering alone did not make Keystone a game engine. Sibling projects already prove procedural worlds, seeded replay and AI-addressable simulation; the engine needed one loop that binds them and runs without a GPU.
- **Decision**: `keystone.sim.World` owns seed, time, player, terrain, dungeon, movement, mode transitions and `state_hash()`. It imports no OpenGL. `keystone.expedition.Expedition` is the view/adapter that rebuilds a `Scene` on mode changes; `keystone.harness` drives the same world from JSON actions.
- **Consequences**: The same run can be rendered, replayed headlessly or hashed in tests. Terrain, dungeon, collision and atmosphere become reusable systems rather than demo code. The simulation contract must stay stable; changing generation or movement changes replay hashes and needs an ADR.

### ADR-005: Add vertex colors, static batching and a local point light

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: Procedural terrain needs per-vertex biome colors; a forest of individual nodes would cost one draw call per tree; the enclosed crypt needs a local light source.
- **Decision**: `MeshData` gains optional per-vertex RGB (11 floats per interleaved vertex). `MeshBuilder.add_mesh` merges primitives into a single indexed mesh. `Scene.point_light` adds one optional warm point light with quadratic falloff, used as the player torch in the dungeon.
- **Consequences**: The GPU layout and shader gain a color attribute and point-light uniforms; all existing meshes default to white vertex colors. The expedition renders in about ten draw calls. Only one point light is supported per scene; multiple lights need a future lighting pass.

### ADR-006: Extract algorithms, not AGL source, into the AL-1.1 engine

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: Several sibling games contributed proven algorithms, but they are AGL-1.1 projects while Keystone is AL-1.1 software.
- **Decision**: Reimplement the useful algorithms as new modular Python (FBM/heightfield/atmosphere from Aldervale, room/corridor/FOV/BFS and harness shape from Crypt-Crawler, collision ideas from Dustline). Do not copy AGL source files or assets. Credit the sources in the README and record any future direct reuse in a new ADR after a license review.
- **Consequences**: Provenance is explicit and the engine stays under AL-1.1. Direct code or asset reuse remains a deliberate, reviewed action rather than an accident of porting.

### ADR-007: Combat is a deterministic core mechanic, not a separate mode

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The seeded expedition had exploration and collision but no threat, fail state or reason to move. Dustline already proves an archetype/wave/boss model that suits the existing auto-render loop.
- **Decision**: Add `keystone.combat.Combat` to `World`: seeded enemy spawns, six archetypes, contact damage, split-on-death, bomber detonation, auto-fire hitscan, escalating waves, a Warlord every fifth wave, player death and safe-point respawn. Combat is GL-free and included in `World.snapshot()` and `state_hash()`. Enemies are rendered as primitive nodes; HP/wave/kills appear in the window title.
- **Consequences**: The core loop gains a fail state and combat state becomes part of replay hashes. Balance edits that change spawns or damage change hashes and need the harness selftest updated. No HUD yet, and only one weapon; weapons, upgrades, affixes and loot remain future work.

### ADR-008: Gate the crypt with a deterministic light lock

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The portal opened unconditionally, so the new world had no spatial puzzle and Iris's beam mechanic was unused. A full 3D light simulation would be larger than the core loop needs.
- **Decision**: Add `keystone.beams.LightLock`: a seeded 2D circuit at the portal with a red emitter, green dye, two `/` or `\` mirrors, a yellow (red+green) receiver, additive color masks, cycle-safe tracing and a solved state. `World` gates portal entry on it, rotates the nearest mirror with `E`, and includes its snapshot in the replay hash. `Expedition` renders the circuit and rebuilds it when the mirror version changes.
- **Consequences**: The crypt is now locked by a solvable puzzle; the harness gains a `rotate` action and `light_lock` state. The puzzle is local to the portal and not yet a full chamber system; lenses, movable emitters and in-dungeon locks are future work. Changing the layout or initial orientations changes replay hashes.

### ADR-009: Add a Weft-style Hamiltonian room-chain layout

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The crypt's rooms-and-corridors layout was the only dungeon topology. Weft's Hamiltonian route generator guarantees full coverage and offers a visibly different, deterministic layout that fits the existing `Dungeon` interface.
- **Decision**: Add `keystone.procedural.weave.WeaveLayout`: a 4×3 Hamiltonian room path with Warnsdorff ordering and connectivity checks, cut into three colored thread segments, expanded into 7×7 rooms joined by corridors. `World(layout=auto)` chooses weave for even seeds and crypt for odd seeds; `crypt`/`weave` force one. Room floors carry the thread color and `World.snapshot()` includes the weave path/segments.
- **Consequences**: The engine now has two deterministic dungeon topologies and the CLI/harness expose `--layout`. Changing the grid, room size or path changes hashes and screenshots. The weave is a chain, not a loop or branch graph; those remain future work.

### ADR-010: Make the cyber network the dungeon objective

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The dungeon exit opened unconditionally once the light lock was solved, so the crypt had no infiltration objective and Cyberpulse's network/living-alert model was unused.
- **Decision**: Add `keystone.procedural.network.Network`: a seeded graph of four terminal rooms selected from reachable non-spawn/non-exit rooms, a deterministic link tree plus one extra link, four-step hacks, alert gain/decay and a hunter response at 50+ alert. The exit is sealed until every terminal is hacked. Terminals and links render in the dungeon; network state is included in `World.snapshot()` and `state_hash()`.
- **Consequences**: A dungeon run now has an objective beyond survival and navigation; hacking creates risk and combat pressure. Terminal count/link topology changes hashes and screenshots. The current hack is a progress counter, not Cyberpulse's frequency/buffer/hash puzzle variants; those remain future work.

### ADR-011: Add a free-flight space survey as the second playable mode

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: Keystone only had the ground expedition. VoidFarer already proves procedural systems, orbiting bodies, hyperlane connectivity and a scan/survey loop; a self-contained mode would prove the engine is not tied to one game.
- **Decision**: Add `keystone.procedural.space` for deterministic six-system galaxies, `keystone.space.SpaceWorld` for free flight, body scans, survey completion and gate jumps, and `keystone.space_expedition.SpaceExpedition` for the starfield/planet/gate scene and controls. `--space` selects the mode; `keystone.space_harness` exposes catalog/run/selftest without a GPU.
- **Consequences**: Keystone has two independent playable modes and two headless harnesses. Space has no combat, trade or multi-ship systems yet; those are future work. Orbit phases, scan state, ship position and system links are part of the space replay hash.

### ADR-012: Separate the engine core from game modules and freeze genre work

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: Combat, light locks, weave layouts, cyber networks and the space survey were built beside the renderer and math but treated as engine mechanics. They are games built on the engine, and the core still lacks a game-agnostic module contract, generic input/replay, physics, assets, audio and serialization.
- **Decision**: Freeze genre feature work. Define `keystone/` as core only and `games/` as optional examples/modules. Introduce a five-operation `GameModule` protocol, `ActionState`, a game registry and a game-agnostic `Engine`; core must never import `games.*`. Preserve the current features by moving them to `games/expedition`, `games/space` and `games/showcase` after this document is reviewed. The full boundary, inventory, dependency rules, module roadmap and staged refactor sequence are in `docs/ARCHITECTURE.md`.
- **Consequences**: No new genre modules until the core split is accepted. The current v0.7.0 tree keeps running during review; the next work is the boundary refactor, then real core systems (physics, assets/serialization, scene/ECS, renderer, input/audio, tooling). Existing replay hashes and screenshots may change when modules move.

### ADR-013: Remove the genre prototypes and ship a core-only engine

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The user rejected the game mechanics as engine core and directed a game-agnostic engine with the prototypes removed. ADR-012 described the split; this ADR executes it.
- **Decision**: Delete the expedition, combat, light-lock, weave, network, space and showcase modules, their tests and screenshots. Keep a game-agnostic core with a five-operation `GameModule` protocol, a generic `Engine`, `ActionState`/`InputMap`, `FixedStepClock`, collision primitives, `CommandLog`/`stable_hash`, atomic JSON persistence and the `CubeDemo` smoke test. External games load through `--game package.module:Factory`.
- **Consequences**: v0.8.0 is much smaller and contains no genre rules. The deleted prototypes remain in git history but are not part of the package. The engine now has a real core API to extend; physics, assets, audio, ECS and tooling remain roadmap items.

### ADR-014: Add a no-OpenGL simulation path and machine-readable frame reports

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: AIKit, CI and AI model tooling need to drive and inspect the engine without a desktop window or GPU. A PNG alone is not enough for a model to reason about scene layout, and creating an OpenGL context on every test host is fragile.
- **Decision**: Add `keystone.headless.run_simulation()` and `load_actions()` to apply JSON action scripts directly to a `GameModule` with no GL context. Add `keystone.analysis.analyze_frame()` and `Engine.capture()` to emit a schema-1 JSON report beside a PNG: image hashes, mean/luminance statistics, content bounding box, dominant colors, an 8×8 luminance grid, projected screen positions and mesh bounding boxes for every scene node. CLI gains `--simulate`, `--actions`, `--trace`, and `--report`.
- **Consequences**: CI and AI tests can run game logic on GPU-less hosts through `--simulate`; rendered reports still require OpenGL. The report schema is versioned (`schema: 1`) and stable action/snapshot hashes make model-driven regressions reproducible. Pixel statistics are descriptive, not a visual-quality metric.

### ADR-015: Add discovery, deterministic test helpers and report comparison

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: A headless command and a single frame report are not enough for an AI client: it must discover the action/snapshot contract, assert a scenario is deterministic, and compare a baseline against a new frame. Without a stable contract those steps become ad-hoc scripts.
- **Decision**: Add `describe_game()` and `--describe` for capability/action/snapshot discovery; `keystone.testing.run_script()`, `verify_determinism()` and `assert_deterministic()` for deterministic scenarios; and `analysis.compare_reports()` for image/report/stat/node diffs. All are core, GL-free where possible, and versioned separately from a game's own actions.
- **Consequences**: AI clients have a discovery → simulate → verify → render → compare loop with JSON evidence. Reports remain descriptive rather than aesthetic judgments, and games still own their action semantics.

### ADR-016: Make verification and baseline comparison first-class CLI workflows

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: `keystone.testing` and `compare_reports()` were library-only, forcing an AI client to write Python wrappers for the two most common checks: repeat a scenario deterministically and gate a frame against a baseline.
- **Decision**: Add `--verify-determinism` (no GL, two runs, exit 0 only on matching hashes) and `--compare-baseline` (requires `--headless` and `--report`, prints image/stat/node diff, exits non-zero on image change). Publish `REPORT_SCHEMA` through `describe_game()`/`--describe`.
- **Consequences**: AI/CI clients get direct exit-code gates and schema discovery. Visual comparison is image-hash first; descriptive statistics and node changes are evidence, not aesthetic judgment.

### ADR-017: Support explicit expected-hash gates and an AI workflow guide

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: Determinism was checkable by running twice, but an AI client also needs to pin a known-good result and fail on drift in one command. The workflow was spread across README sections.
- **Decision**: Add `--expect-hash <32-hex>` to `--simulate` and `--verify-determinism`; mismatches return 1 and include `expected_hash`. Add `docs/AI_GUIDE.md` covering discovery, simulation, hash pinning, rendering, reports and baseline comparison.
- **Consequences**: A model can gate a known outcome directly. Expected hashes are explicit operator input, never silently refreshed; changing game behavior requires updating the pin deliberately.

### ADR-018: Add a dependency-free PNG reader and visual pixel diff

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The report comparison could say that an image changed, but an AI or human reviewer had no pixel-level artifact or changed-region evidence.
- **Decision**: Add `png.read_png()` for 8-bit RGBA non-interlaced PNGs (all PNG filters), and `analysis.diff_images()` to compare two PNGs, write a visual diff, and report changed pixels/ratio, bbox, mean/max channel delta. Wire `--diff-out` into `--compare-baseline`.
- **Consequences**: Baseline checks now produce both JSON and a diff image without third-party imaging libraries. The reader intentionally supports only RGBA 8-bit non-interlaced files; other PNG variants fail with a clear error.

### ADR-019: Give the human runtime a first-class, game-agnostic HUD

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The engine had become excellent for AI clients but a person launching the window had no in-engine HUD, control reference or pause feedback; the title bar was the only status surface.
- **Decision**: Add `keystone.ui` (embedded 5×7 bitmap font, clipped `Canvas`, `HumanOverlay`/`HudState`) and `gpu.ui_renderer.UiRenderer` for one alpha-blended screen-space draw. The Engine draws the overlay after the 3D scene, toggles it with `H`, pauses gameplay with `P` without stopping rendering, and exposes `--ui`/`--no-ui`. Windowed runs default to UI on; headless captures default to off so existing report hashes and baselines stay stable.
- **Consequences**: People get a readable HUD, controls help and pause banner with no font/asset dependency. The overlay is presentation-only and never mutates game state. UI pixels are included in `--ui` reports, so UI screenshots can be reviewed by the same report/diff workflow; `--no-ui` preserves clean scene captures.

### ADR-020: Make the pause menu interactive with mouse and keyboard

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The human overlay displayed a pause banner but offered no actions; a person still had to remember `P` to resume and `Esc` to quit, and there was no clickable UI or reusable menu state for games.
- **Decision**: Add a pure `PauseMenu` (Resume / Hide HUD / Quit), draw hit-testable buttons with selected and hover states, add a one-frame `ActionState.mouse_clicked` edge, bind `Enter` to `confirm`, release the cursor while paused, and expose `Engine.apply_ui_action()` for scripted use. `W`/`S` or arrows move the selection.
- **Consequences**: Pausing now opens a real menu that works by mouse or keyboard; resuming recaptures the cursor. `mouse_clicked` defaults to false so existing action scripts stay valid. Menu selection and hitboxes are presentation state only; games remain unaware of the overlay.

### ADR-021: Let games contribute HUD pixels through an optional hook

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The human overlay showed engine/runtime information, but an external game had no supported way to draw its own health, score or panels; it would have needed to fork the engine or draw 3D proxies.
- **Decision**: If a game exposes a callable `draw_ui(canvas, state)`, the Engine passes it to the overlay builder, which calls it before drawing the engine HUD and pause menu. The hook receives the same `Canvas` and `HudState` used by the HUD and is skipped when the overlay is hidden or UI is disabled. `describe_game()` reports `capabilities.game_ui`.
- **Consequences**: Games can add HUD pixels with the dependency-free font/canvas toolkit while the required five-operation contract stays unchanged. The hook is presentation-only and receives no input dispatch; game UI participates in `--ui` captures and report/diff workflows like any other pixel.

### ADR-022: Capture structured UI metadata in schema-2 frame reports

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: The human UI was visible in PNGs, but an AI reading a frame report could not tell which labels and buttons were on screen, which menu item was selected, or whether the game was paused; UI regressions were only pixel diffs.
- **Decision**: Record `TextElement`/`ButtonElement` metadata on the `Canvas`, add `ui.report.describe_canvas()`, and include an optional `ui` object in the frame report: visibility, pause state, labels with text/position/scale/color and buttons with label/action/rect/selected/hovered. Bump the report schema to 2; include `ui` in the report hash only when present; diff UI labels/buttons in `compare_reports()`; accept schema-1 reports as baselines. Add `--start-paused` so the pause menu can be captured headlessly.
- **Consequences**: AI and human reviewers get structural UI evidence alongside pixels. `--no-ui` reports keep `ui: null` and their old hash behavior; schema-1 baselines remain comparable. UI metadata is presentation-only, and volatile labels (FPS/time) make deterministic headless captures the reliable baseline.

### ADR-023: Add immutable RGBA textures and material texture metadata

- **Date**: 2026-10-30
- **Status**: Accepted
- **Context**: `MeshData` carried UVs and primitives filled them, but the renderer ignored them; materials had only a flat color and a world-space checker. Textured surfaces are a basic 3D engine capability, and AI graphics reports could not identify which texture a node used.
- **Decision**: Add immutable `TextureData` (RGBA8, PNG and procedural checker sources), `Material.texture`, a renderer-owned `GpuTexture` cache with repeat wrapping and mipmaps, and GLSL texture sampling multiplied into the base color. Use a checker texture on the sample floor. Report material color/specular/shininess/checker and texture name/dimensions/SHA-256; bump the report schema to 3 and accept schema 1/2 baselines.
- **Consequences**: Games get textured materials with no new dependency beyond the existing PNG reader and PyOpenGL. Textures are opaque (alpha is not blended), one sampler per material, and color management stays linear/untagged. The renderer releases cached textures with meshes; `compare_reports()` flags material changes on a node.

### ADR-024: Give scene nodes stable IDs, tags, layers and typed components

- **Date**: 2026-10-31
- **Status**: Accepted
- **Context**: Nodes were addressable only by name, so two nodes with the same name could not be distinguished, and the engine had no game-agnostic way to attach behaviour or query entities. AI frame reports keyed nodes by that colliding name.
- **Decision**: Add optional `Node.id`, `tags`, `layer` and typed `components` with add/get/require/remove helpers. `Scene` allocates deterministic per-scene IDs (`node-1`, `node-2`, ...) on attach or first traversal, preserves explicit IDs, rejects duplicates, and keeps an ID across reparenting. Add `Scene.query()`, `Scene.find()` and `Scene.find_by_id()`. Bump the frame report schema to 4 with `id`, `parent_id`, `tags`, `layer` and component names; `compare_reports()` keys nodes by ID only when both reports are schema 4, and keeps name keying for older baselines. The sample uses explicit IDs.
- **Consequences**: Games can address, tag and query nodes without a name collision, and AI diffs can distinguish duplicate names. Auto IDs depend on attach/traversal order and are scene-local, not a cross-process save format; a future serialized scene must persist assigned IDs. Queries are linear scans, and the report hash changes for schema 4.

### ADR-025: Add a local web console, JSON API and WebGL2 scene viewer

- **Date**: 2026-10-31
- **Status**: Accepted
- **Context**: The AI surface was CLI-only and the human surface was a desktop window. AI clients and browser users could not inspect the same game contract, scene state or deterministic simulation over a local interface.
- **Decision**: Add `keystone.web` with a versioned scene document (schema 1), a stdlib `ThreadingHTTPServer` and a vanilla web console. Endpoints are `GET /api`, `GET /api/health`, `GET /api/describe`, `GET /api/scene` and `POST /api/simulate`; responses reuse `describe_game()`, `run_simulation()` and the scene export. Add `--serve`, `--host` and `--port`. The console has a WebGL2 viewer for shared meshes, RGBA textures, camera, lights and fog, and CORS headers for local clients.
- **Consequences**: AI clients and the bundled browser UI share one JSON contract without a new runtime dependency or a server GPU requirement. The server binds to loopback by default and is not an internet service; simulation mutates one in-memory game behind a lock. The WebGL preview is approximate, while the OpenGL renderer remains the pixel authority. The static assets are package data, so a source checkout and an installed wheel both serve the console.

### ADR-026: Add broadphase, character movement, triggers and filtered raycasts

- **Date**: 2026-10-31
- **Status**: Accepted
- **Context**: Physics stopped at individual ray and overlap queries. Games had to scan every collider, reimplement character movement, and hand-roll trigger state; none of those are genre rules, so they belong in the core.
- **Decision**: Add `keystone.broadphase.SpatialGrid` (uniform grid, exact overlap filtering, insertion-order results), `keystone.character.CharacterBody`/`CharacterController` (AABB body, horizontal wish velocity, gravity, swept axis resolution, ground state), `keystone.triggers.TriggerVolume`/`TriggerTracker` (sorted enter/exit/active events), and `AABB.low/high/contains/overlaps` plus `RayHit`/`raycast()` with an optional key/box predicate. Keep all state caller-owned and GL-free.
- **Consequences**: Games get deterministic nearby-body queries, reusable character movement and trigger reactions without a genre contract. The controller covers axis-aligned static colliders only; slopes, step-up, moving platforms, capsules and a physics solver remain future work. Cell size controls broadphase performance, never correctness, and trigger tracker state is mutable by design.

### ADR-027: Add the asset registry and hot reload

- **Date**: 2026-10-31
- **Status**: Accepted
- **Context**: Meshes, materials and textures were anonymous objects passed straight to nodes, so games could not address, deduplicate, inspect or refresh them. The roadmap's asset step needed a game-agnostic registry and a deterministic hot-reload path before material graphs and glTF import.
- **Decision**:
  1. Add `keystone.assets` with `AssetRegistry`, `AssetRecord` and `ASSET_KINDS`. Kinds are inferred from `MeshData`, `Material` and `TextureData`, with explicit kind validation, id and dependency validation, stable content digests, duplicate groups, missing-dependency reports and a JSON-safe `describe()`.
  2. Add `keystone.asset_io` with `AssetSource`, `Fingerprint`, `ReloadReport`, default PNG and OBJ loaders, suffix-based kind inference, `load_asset` and `fingerprint`. `register_file` loads a source and binds it; `refresh()` re-reads changed files, keeps the last good payload on a loader failure or a missing file, reports persistent errors, and preserves dependencies.
  3. Export `AssetRegistry` from the package and wire `CubeDemo` through the registry so the smoke test proves asset identity.
- **Consequences**: Games get stable asset ids, content hashes, dependency tracking and synchronous hot reload with no new dependencies or background thread. Broken or missing files surface in `ReloadReport` instead of crashing the render loop. Material graphs and glTF import remain future work.

### ADR-028: Add declarative material graphs

- **Date**: 2026-10-31
- **Status**: Accepted
- **Context**: Materials were literal `Material` values, so reusable procedural surfaces, texture references and mixes had to be rebuilt by hand in every game and could not be serialized or inspected by AI clients.
- **Decision**:
  1. Add `keystone.material_graph` with `MaterialGraphNode` and `MaterialGraph`. Node kinds are `color`, `float`, `checker`, `texture`, `mix` and `material`; inputs form a directed graph evaluated in topological order with cycle detection.
  2. Parameters are frozen `(name, value)` pairs and graphs serialize to schema-1 JSON with `to_dict()`/`from_dict()`, keeping `Vec3` as channel arrays and parameters as JSON values.
  3. `evaluate(textures=..., registry=...)` resolves color, checker and texture nodes, including asset ids through an `AssetRegistry`, and returns one `Material`.
- **Consequences**: Games and AI clients can build, serialize, inspect and evaluate materials without OpenGL. Graphs are immutable and deterministic; texture payloads are referenced by asset id or name rather than embedded. Material graphs do not change the report schema or the renderer contract.

### ADR-029: Add dependency-free glTF 2.0 import

- **Date**: 2026-10-31
- **Status**: Accepted
- **Context**: Keystone could load OBJ and PNG assets but had no path for modern glTF scenes, so AI and game authors had to convert assets or hand-build meshes. A glTF importer must not add a runtime dependency or require OpenGL.
- **Decision**:
  1. Add `keystone.gltf` as a package with `io`, `textures`, `materials`, `meshes`, `scene` and `loader` modules. `load_gltf(source, registry=None)` accepts a path, JSON text, bytes or an already-parsed mapping and returns a `GltfImport`.
  2. Decode external and embedded base64 buffers, typed accessors (SCALAR/VEC2/VEC3/VEC4/MAT4), meshes with optional normals/UVs/colors/indices, PBR materials (base color, roughness to specular/shininess, base color texture), PNG images and node/scene hierarchies with TRS or matrix transforms.
  3. Reuse `TextureData.from_png_bytes`, `MeshData`, `Material` and `Scene`, and optionally register imported assets in an `AssetRegistry`.
- **Consequences**: Games and AI clients can import glTF 2.0 scenes without new dependencies or a GPU. JPEG images, animations, skins, morph targets and multi-primitive mesh splitting beyond the first primitive remain future work. Matrix decomposition assumes affine transforms with non-zero scale.

### ADR-030: Add versioned scene snapshots and undo/redo history

- **Date**: 2026-10-31
- **Status**: Accepted
- **Context**: The engine had no way to save, restore or roll back a scene graph without OpenGL or a game-specific serializer, and replay/inspection workflows need deterministic state checkpoints.
- **Decision**:
  1. Add `keystone.history.History`, a bounded undo/redo stack that deep-copies snapshots and reports `can_undo`/`can_redo`.
  2. Add `keystone.scene_snapshot` with `SCENE_SNAPSHOT_VERSION = 1`, `scene_to_dict` and `scene_from_dict`. Snapshots store node identity, hierarchy, tags, layer, visibility, transforms and camera state, plus mesh/material asset ids when an `AssetRegistry` is supplied.
  3. Rebuild parents through `Node.add_child`, validate the snapshot version and reattach assets from the registry on load.
- **Consequences**: Games and AI clients can save, restore and roll back scene graphs without OpenGL or a GPU. Mesh and material payloads are referenced by asset id rather than embedded, so a snapshot is small and a missing asset leaves the node without that payload. Undo/redo state is caller-owned and in memory.

### ADR-031: Harden glTF import and scene snapshot correctness

- **Date**: 2026-11-01
- **Status**: Accepted
- **Context**: Review of the v0.23-v0.25 additions found silent correctness failures. Generated glTF normals followed vertex order instead of triangle indices, non-triangle primitive modes were treated as triangles, cyclic node hierarchies recursed until `RecursionError`, normalized integer accessors returned raw byte values, sparse accessors decoded as zeros, snapshots dropped lighting and atmosphere, and snapshot loaders accepted duplicate ids and dangling parents.
- **Decision**:
  1. Decode indices before normals and generate normals from the actual triangle list; reject primitive modes other than TRIANGLES and reject unknown material indices.
  2. Apply glTF normalization rules to signed and unsigned integer accessors and refuse sparse accessors with a clear error instead of returning base or zero data.
  3. Track visiting nodes during hierarchy construction so a cycle raises `ValueError`.
  4. Extend scene snapshot schema 1 with optional camera lens and environment fields (ambient, background, sky, fog, directional and point lights) and reject duplicate ids, unknown parents and self-parenting. Older schema-1 documents still load with engine defaults.
  5. Make a material graph's `texture_name` fail when it cannot resolve, matching texture nodes.
- **Consequences**: Malformed or unsupported glTF and snapshot documents fail early with actionable errors instead of producing wrong geometry or state. Snapshots round-trip the visible environment, and schema 1 stays backwards compatible because every new field is optional.

### ADR-032: Add GLB containers and tighten glTF and snapshot validation

- **Date**: 2026-11-01
- **Status**: Accepted
- **Context**: A second review of the v0.25.1 format work found that binary `.glb` files failed as invalid UTF-8 JSON, out-of-range material texture indices were silently ignored, accessor offsets and bufferView bounds were not checked, snapshots could attach a material asset as a node mesh, non-string ids were coerced, and asset lookup scanned the whole registry once per distinct payload.
- **Decision**:
  1. Parse GLB version 2 headers and chunks in `keystone.gltf.io`, feed the first buffer without a uri from the BIN chunk, and reject truncated containers, wrong versions, duplicate JSON chunks and invalid buffer lengths.
  2. Validate accessor and bufferView offsets against the declared bufferView byteLength and reject material texture indices that do not resolve.
  3. Require string snapshot node ids, reject non-mapping camera and transform fields, validate asset kinds on reattachment, and build one payload-to-id index per snapshot instead of scanning the registry per node.
- **Consequences**: Standard GLB bundles import through the same path as JSON glTF. Malformed glTF and snapshot documents fail with precise errors instead of silently losing textures or attaching the wrong payload. Snapshot schema 1 is unchanged; only validation is stricter and serialization is linear in registry size.

### ADR-033: Add GPU hardware instancing for repeated static geometry

- **Date**: 2026-11-02
- **Status**: Accepted
- **Context**: Static batch merging baked still geometry into one mesh, but repeated rigid nodes (including moving ones sharing a mesh/material) still cost one GL draw call each. Draw-call count limited scene scale while pixels stayed identical.
- **Decision**: Add `keystone/gpu/instancing.py` with deterministic `group_instances()`/`plan_instanced()` grouping by identical mesh/material payloads, an instanced vertex shader with per-instance model/normal divisor attributes, and a renderer path issuing one `glDrawElementsInstanced` per multi-node group. Single-node groups keep the uniform path. Expose counts via `last_stats`, `/api/inspector` and `capabilities.instancing`. Frame report schema stays at 5.
- **Consequences**: Repeated meshes render with fewer draw calls and identical pixels; CubeDemo keeps 5 plain draws while a 200-cube test scene collapses to 1 call. Single-instance fallback avoids divisor state leaks. Report hashes and simulation hashes are unchanged. Shadows, post-processing, skinning and editor work remain future.

### ADR-034: Add the seeded bot playtester as first-class engine tooling

- **Date**: 2026-11-02
- **Status**: Accepted
- **Context**: `--simulate` replayed fixed action scripts, so an AI client could not bot-play a game end to end, diff a bot run against a pinned baseline, or ask the engine whether a configuration is winnable at all. Each check was an ad-hoc script with its own hash semantics.
- **Decision**:
  1. Add `keystone.playtest` with a `BotPolicy` protocol (`reset`/`select` over snapshots, action specs and a private `random.Random`) plus `RandomPolicy`, lookahead-free bandit `GreedyPolicy` and `ScriptedPolicy`. `run_bot()` records a schema-1 transcript wrapping the exact `CommandLog` shape, so `--expect-hash` pins it and `--replay`/`run_log` replay it with the same `stable_hash(final)`.
  2. Add `diff_transcripts()` (hash fast-path, first-divergent-frame walk on traced runs), frozen schema-1 `make_report()` shared byte-identically with thin web adapters (`POST /api/simulate` plus the same policy/seed envelope; no browser driving), and canonical `canon()` projection (drops `time`, rounds floats) for visited-sets.
  3. Add `validate_fairness()` with a defined rejection predicate: `unfair` only for spawn-terminal, nondeterministic, no-witnessed-win-with-reference, or reference-longer-than-time-limit runs; `fair` requires a deterministic witnessed win; anything else (no outcome signal, no reference, exhausted state budget) is `unknown`, never a false `fair`. Games opt in via `outcome`/`score` snapshot keys; the five-operation contract is unchanged and `describe_game()` gains only the additive `capabilities.playtest` flag.
  4. Add `--playtest --policy {random,greedy,scripted} --seed --script --transcript-out` to the CLI (standalone no-GL command, wall-clock capped, unfair verdict exits 1). The proving stub is `tests/support_maze_game.py`, a deterministic grid fixture outside `keystone/` so the boundary test stays green; maze-exact BFS ground truth lives fixture-side, the core stays sampling-based.
- **Consequences**: Bot runs are deterministic first-class artifacts next to `--simulate`; unfair configurations are rejected with machine-readable reasons. Cost ceilings (`frames`, `max_wall_seconds`, `max_states`) bound every search; greedy lookahead and exhaustive game-tree search are explicitly deferred. Bumps version to 0.33.0.

### ADR-035: First screenshot keepers are the scripted HUD render and the live web console
- **Date**: 2026-11-03
- **Status**: Accepted
- **Context**: Keystone had approved cube/KE brand (6/6) but `assets/screenshots/` did not exist and `media.json screenshots: []`; the legacy `assets/engine.png` sample predates the bitmap-font HUD/profiler and carries no commit record.
- **Decision**: Keep `engine.png` as legacy art; register `2026-11-03-hud.png` (scripted `python -m keystone --headless --frames 1 --size 960x540 --ui --out`, commit `e6c6318`, deterministic) and `2026-11-03-console.png` (`python -m keystone --serve`, WebGL viewer, viewport 1440x900) in `.aikit/media.json` and the README `aegean:screenshots` block.
- **Consequences**: README proves both the headless and the served workflows against the documented cube-demo smoke test; the HUD render re-renders byte-identical on demand. Reproduce with the two commands above.

### ADR-036: Add deterministic directional shadow mapping to the core renderer
- **Date**: 2026-11-03
- **Status**: Accepted
- **Context**: The renderer roadmap listed shadows as remaining; every game needs depth cueing but no game should implement its own light pass. The change must stay render-only so simulation hashes never move.
- **Decision**: Add frozen `Scene.shadow` (`ShadowSettings.enabled`, default on) plus `keystone/gpu/shadow.py` (fixed 1024 depth FBO, ortho extent 12, near 1, far 40, bias 0.005, deterministic light VP). Render a depth-only pass reusing `group_instances()` ordering (one depth draw per instance; instanced divisor path deferred), then a PCF 3x3 lit pass. Gate with `--shadows/--no-shadows`; `--no-shadows` preserves legacy pixels. Bump frame report schema 5 to 6 with `scene.shadows`, add `capabilities.shadows`, persist optional `environment.shadow` in snapshot schema 1, export `shadows` in the web scene/inspector, and extend `last_stats` with `shadow_calls/shadow_map_size/shadows_enabled` plus a HUD `SHADOW N PASS` line.
- **Consequences**: CubeDemo renders with shadows by default; `--simulate --frames 120` hash `772cac5232a0947b8f6d1914a5cf0cde` is unchanged because shadows never enter `snapshot()`. Frame/image hashes change and were re-pinned explicitly. Perf budget: scene draw calls unchanged, `shadow_calls <= 5` on CubeDemo, wall time `<=1.3x` no-shadow baseline. Post-processing, sRGB, skinning and GPU sprite work remain future.

### ADR-037: Add an sRGB-correct linear lighting pipeline to the core renderer
- **Date**: 2026-11-03
- **Status**: Accepted
- **Context**: The renderer shaded and fogged raw sRGB bytes as if linear, so mid-tones were systematically dark; every game pays that error but no game should implement its own color pipeline. The fix must stay render-only so simulation hashes never move.
- **Decision**: Add frozen `Scene.color` (`ColorSettings.enabled`, default on) plus in-shader `pow 2.2` decode/encode (no driver `GL_SRGB` dependency). Decode the combined `base_color`, ambient, light/point radiances, emissive and fog color, shade linear, fog in linear, encode the final color and the sky gradient; the UI overlay stays display-referred and unencoded. Gate with `--srgb/--no-srgb`; `--no-srgb` preserves legacy pixels. Bump frame report schema 6 to 7 with `scene.color`, add `capabilities.srgb`, persist optional `environment.color` in snapshot schema 1, export `color` in the web scene/inspector, and extend `last_stats` with `srgb_enabled`.
- **Consequences**: CubeDemo renders sRGB-correct by default; `--simulate --frames 120` hash `772cac5232a0947b8f6d1914a5cf0cde` is unchanged because color never enters `snapshot()`. Frame/image hashes change and were re-pinned explicitly. Perf budget: no new draws or triangles, wall time `<=1.05x` no-sRGB baseline. Post-processing, skinning and GPU sprite work remain future.

### ADR-038: Add a deterministic post color-grade to the core renderer
- **Date**: 2026-11-03
- **Status**: Accepted
- **Context**: The renderer stopped at sRGB encode, so every game shipped ungraded linear output with no vignette control; each game would otherwise hand-roll its own grade. The change must stay render-only so simulation hashes never move.
- **Decision**: Add frozen `Scene.post` (`PostSettings.enabled`, default on) plus `keystone/gpu/post.py` (fixed exposure 1.12, vignette 0.28, GL-free `grade_color`/`vignette_factor`). Apply the grade in-shader after the sRGB encode (main pass via `gl_FragCoord`/`u_resolution`, sky via `v_uv`), before the UI overlay; no FBO, no new draws. Gate with `--post/--no-post`; `--no-post` preserves legacy pixels. Bump frame report schema 7 to 8 with `scene.post`, add `capabilities.post`, persist optional `environment.post` in snapshot schema 1, export `post` in the web scene/inspector, and extend `last_stats` with `post_enabled` plus a HUD `POST GRADE` line.
- **Consequences**: CubeDemo renders graded by default; `--simulate --frames 120` hash `772cac5232a0947b8f6d1914a5cf0cde` is unchanged because post never enters `snapshot()`. Frame/image hashes change and were re-pinned explicitly. Perf budget: no new draws or triangles, wall time `<=1.02x` no-post baseline. Bloom, full post chain, skinning and GPU sprite work remain future.

### ADR-039: Add a deterministic bloom glow to the core renderer
- **Date**: 2026-11-03
- **Status**: Accepted
- **Context**: The renderer stopped at exposure/vignette, so bright surfaces and emissive highlights had no glow and every game would hand-roll its own bloom; the change must stay render-only so simulation hashes never move.
- **Decision**: Add frozen `Scene.bloom` (`BloomSettings.enabled`, default on) plus `keystone/gpu/bloom.py` (fixed threshold 0.72, knee 0.12, intensity 0.35, GL-free `bloom_factor`/`bloom_color` on display-referred luma). Apply the glow in-shader after the sRGB encode and before the post grade (main pass and sky via `v_uv`), before the UI overlay; no FBO, no blur pass, no new draws. Gate with `--bloom/--no-bloom`; `--no-bloom` preserves legacy pixels. Bump frame report schema 8 to 9 with `scene.bloom`, add `capabilities.bloom`, persist optional `environment.bloom` in snapshot schema 1, export `bloom` in the web scene/inspector, and extend `last_stats` with `bloom_enabled` plus a HUD `BLOOM GLOW` line.
- **Consequences**: CubeDemo renders with glow by default; `--simulate --frames 120` hash `772cac5232a0947b8f6d1914a5cf0cde` is unchanged because bloom never enters `snapshot()`. Frame/image hashes change and were re-pinned explicitly. Perf budget: no new draws or triangles, wall time `<=1.05x` no-bloom baseline. Full blur/mip-chain bloom, skinning and GPU sprite work remain future.

### ADR-040: Add deterministic bloom diffusion to the core renderer
- **Date**: 2026-11-03
- **Status**: Accepted
- **Context**: The v0.37.0 threshold glow adds sparkle but no diffusion, so bright surfaces still lack Unity-class spread and games would hand-roll blur FBOs with divergent hashes.
- **Decision**: Keep `Scene.bloom.enabled` unchanged and add frozen diffusion in `gpu/bloom.py` (5-tap weights summing to 1.0, half-res `floor(w/2)` min 1, `bloom_composite`) plus `gpu/bloom_fbo.py` (RGBA8, NEAREST, CLAMP_TO_EDGE, completeness `Why:/Fix: --no-bloom`). When bloom is on, render the scene to a full-res FBO, run bright-pass downsample + separable H/V blur + composite to the default framebuffer; when off, keep the exact legacy direct-to-screen path. No CLI, snapshot, report-schema, web, or HUD changes; `last_stats` shape unchanged.
- **Consequences**: CubeDemo diffuses bright orb/cubes with `--no-bloom` byte-identical legacy; `--simulate --frames 120` hash `772cac5232a0947b8f6d1914a5cf0cde` unchanged because diffusion never enters `snapshot()`. Perf budget: no new scene draws, wall `<=1.35x` no-bloom median; miss falls back to threshold-only. Skinning, GPU sprites, editor remain future.

### ADR-041: Add deterministic character slopes, step-up and platform carry
- **Date**: 2026-11-03
- **Status**: Accepted
- **Context**: The controller stopped at axis-aligned walls, so stairs blocked movement and platforms could not carry bodies without per-game teleports that bypass swept pushout and fork determinism.
- **Decision**: Extend frozen `CharacterController` with `slope_rise 0.55`, `slope_run 1.0`, `step_height 0.45` and `step(..., platform_velocity=None→zero)` (defaults preserve all 4-arg call sites). Fixed order: swept platform carry, X, Z, swept step-up probe (headroom, horizontal retry, settle, rise within `slope_rise*(run/slope_run+1)`), gravity Y. No new collider types (stairs, not ramps), no snapshot/report/CLI/web/GPU changes; character stays runtime-only and GL-free.
- **Consequences**: Low stairs climb, tall walls stop, carry respects walls and ledges; `--simulate --frames 120` hash `772cac5232a0947b8f6d1914a5cf0cde` unchanged (CubeDemo never calls `step`). Perf budget: no-hit path unchanged, hit path ≤2 extra sweeps, `<=1.10x` over 10k steps/32 AABBs manual. Capsules, solvers, ladders remain future.

### ADR-042: Add deterministic particle-vs-AABB collision
- **Date**: 2026-11-03
- **Status**: Accepted
- **Context**: Particles fell through floors and tunneled walls, so every game hand-rolled FX collision with divergent results.
- **Decision**: Extend `ParticleSystem.step` with `step(dt, colliders=())` and a swept point-vs-AABB pass (X→Z→Y, caller list order, `POINT_SKIN 1e-9`), response stop-at-surface with hit-axis velocity zeroed and lifetime continuing; zero colliders runs the legacy code verbatim. No `Emitter`/`Particle`/`particles_report` changes (both schema 1 frozen), no snapshot/CLI/web/GPU changes; colliders are per-step args, never state.
- **Consequences**: Sparks rest on floors, fast shots stop at walls without tunneling; `--simulate --frames 120` hash `772cac5232a0947b8f6d1914a5cf0cde` unchanged (CubeDemo uses no particles). Perf budget (measured, steady-state medians): `<=2.0x` stress (1k particles × 8 AABBs, observed ~1.8x) and `<=1.8x` typical (200 × 2, observed ~1.7x); zero-collider path is byte-identical legacy code. Bounce, friction, kill modes, GPU sprites and broadphase acceleration remain future.

### ADR-043: Add deterministic linear-blend skinning
- **Date**: 2026-11-03
- **Status**: Accepted
- **Context**: Every rigged character needs deformation, but the mesh core stopped at rigid bind poses, so games would hand-roll CPU skinning with divergent poses, hashes, and batching.
- **Decision**: Add optional skin data to `MeshData` (per-vertex joints/weights up to 4, joint names, inverse bind matrices; defaults preserve all legacy constructors and `interleaved()` bytes) plus `keystone/skin.py` (`bone_matrices` id-or-name resolution in joint order, `skin_point`/`skin_mesh` CPU oracle mirroring the vertex shader). GPU path: new `SkinnedGpuMesh` (19-float stride, attribs 11/12) + skinned vertex/depth programs (`u_bones[64]`, `vec4` joints) + per-model single draws; unskinned VAO/program/stride untouched. glTF: `JOINTS_0`/`WEIGHTS_0` + `skins` import with normalization and rejection rules. `plan_batches`/`merge_batches` auto-skip skinned meshes (like animated via `exclude`); `describe` gains `capabilities.skin`. No snapshot/report/CLI/web-schema changes: skin rides mesh assets, pose rides node transforms.
- **Consequences**: Rigged meshes deform deterministically on CPU and GPU with identical math; `--simulate --frames 120` hash `772cac5232a0947b8f6d1914a5cf0cde` unchanged (CubeDemo unskinned). Perf budget: unskinned `<=1.02x` baseline, skinned `<=1.15x` equivalent verts. IK, dual quaternions, per-instance palettes, and skin-aware merging remain future. Deviations from Stage 2 mechanics: `batch.py` gained auto-skip (no `app.py` call site exists — `web/server.py` calls `merge_batches` without `exclude`); `set_mat4_array` added to `ShaderProgram` (array base location `u_bones[0]`).


### ADR-044: Add deterministic GPU point-sprite particle rendering
- **Date**: 2026-11-03
- **Status**: Accepted
- **Context**: CPU particles simulated deterministically but had no GPU path, so every game would hand-roll FX quads with divergent blending, depth handling, and report hashes.
- **Decision**: Add frozen `Scene.sprite` (`SpriteSettings.enabled`, default on) plus `keystone/gpu/sprites.py` (fixed atten 180.0, size clamp 1-64px, GL-free `sprite_scale`/`soft_alpha`/`sprite_alpha`/`billboard_corners`) and a renderer instanced-quad path (per-instance offset/scale/fade-alpha, camera-right/up billboards, depth-test on with depth-write off, SRC_ALPHA blending, display-referred sprite tint with shared bloom/post grade). Engine supplies the game-owned `ParticleSystem` via the existing duck-typed `particles|fx|particle_system` channel (five-op contract unchanged). Gate with `--sprites/--no-sprites`; `--no-sprites` preserves legacy pixels. Bump frame report schema 9 to 10 with `scene.sprites` + top-level `fx`, add `capabilities.sprites`, persist optional `environment.sprites` in snapshot schema 1, export `sprites` in the web scene/inspector, and extend `last_stats` with `sprite_calls/sprites/sprites_enabled` plus a HUD `SPRITE N DRAWN` line. CubeDemo gains a seeded 64-particle fountain fixture stepped in `update()` but excluded from `snapshot()`.
- **Consequences**: CubeDemo renders soft FX sprites by default; `--simulate --frames 120` hash `772cac5232a0947b8f6d1914a5cf0cde` unchanged because sprites never enter `snapshot()`. Frame/image hashes change and were re-pinned explicitly. Perf budget: no new scene draws, `sprite_calls <= 1`, CubeDemo wall `<=1.10x` no-sprite baseline, 1k-sprite stress `<=1.25x`; shadow pass skips sprites. Bounce, per-particle color/texture, and skin-aware merging remain future.


### ADR-045: Fix four reproduced swarm defects with minimal contract-preserving patches
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: Parallel analysis swarms (6 modules) returned 40+ claims; main session reproduced 6/6 sampled claims (cone-base scope reduced after sampling: cone-side normals need deeper winding-mode decision, deferred). Four minimal true defects fixed: TextureData missing from public API, CubeDemo time not reset on rebuild, ActionState string/pointer shredding, camera pitch construction/look_at crash.
- **Decision**: Import TextureData in keystone/__init__ (no new dep); reset _time in CubeDemo.build_scene; strict ActionState.from_dict type/length checks (TypeError/ValueError); clamp PerspectiveCamera pitch in __post_init__ and look_at to +-MAX_PITCH. Five regression tests added (plugin export, samples rebuild, input strict x4 asserts in 1 test, 2 camera). Deferred: cone winding, material-graph Vec3 params, PNG CRC/zlib wrap, broadphase huge-box guard, playtest/global-RNG and other unverified S3-S6 static claims (filed, not implemented).
- **Consequences**: from keystone import TextureData works; sequential run_simulation on one instance deterministic; malformed action JSON fails fast with indexable TypeError; pitch +-90deg cameras stay usable; 447 tests green, ruff clean, 6/6 aikit gates; public five-op contract, schemas and hashes unchanged (simulate hash 9993994cc8aac268c007e43d0d33c95e). Cone/material/PNG/GPU items remain future.



### ADR-046: Harden PNG, skin, scene and sample boundaries with failing-first guards
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: Second verified-fix iteration over swarm claims: PNG reader ignored CRC and leaked zlib.error, MeshData accepted NaN/Inf skin weights that later poison skin_point, Node accepted mismatched component values splitting query vs get_component, CubeDemo.update crashed with bare StopIteration when orb is missing.
- **Decision**: Verify per-chunk CRC32 in read_png and wrap IHDR/zlib errors as ValueError; require finite numeric skin weights in MeshData; require isinstance(value, key) for Node components; raise RuntimeError with node name when CubeDemo orb is absent. Six regression tests added (CRC, corrupt-IDAT wrap, NaN/Inf weights, component value, orb-missing).
- **Consequences**: Corrupt PNGs fail fast with actionable ValueError; NaN weights rejected at construction; hand-built component dicts cannot desync queries; sample update error is diagnosable; 450 tests green, ruff clean, 6/6 aikit gates; simulate hash unchanged (no CubeDemo asset/behavior change on the happy path).



### ADR-047: Fix cone winding, merge normals and graph color params
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: Cone side normals pointed inward with inverted winding and the base cap stored -Y normals with +Y winding; MeshBuilder transformed normals with M instead of transpose(inverse(M)), breaking non-uniform merges while the GPU renderer already used the correct normal matrix; material-graph color/checker/material/pbr params rejected Vec3 even though _json_value serializes Vec3.
- **Decision**: Flip cone side cross order and both triangle windings to outward/CCW-consistent; transform merge normals with transpose(inverse(M)) matching gpu.renderer.normal_matrix (singular matrices now raise via Mat4.inverse); accept Vec3 for color, checker dark/light and material/pbr color/emissive params. Five regression tests added (outward normals, winding-vs-normal alignment, inverse-transpose values, Vec3 color, Vec3 checker/material).
- **Consequences**: Cone lighting and culling are correct; non-uniform merges match GPU shading; graph round-trips preserve Vec3; 455 tests green, ruff clean, 6/6 aikit gates; simulate hash unchanged (CubeDemo uses no cones, merges or graphs). Skin CPU-oracle normals remain a known follow-up.



### ADR-048: Strict construction-time validation for OBJ, textures and meshes
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: OBJ silently dropped face-slash extras, vertex w components and trailing junk; TextureData.checker with a 2-channel color failed deep inside with a byte-count message; MeshData accepted short/NaN tuples and non-integer indices, deferring failure to bounds() with a misleading unpack error.
- **Decision**: Reject face corners beyond v/vt/vn, require exact v/vn arity while honoring the OBJ homogeneous w coordinate (x/w, y/w, z/w; zero w rejected), accept vt with optional w; validate checker dark/light as 3-channel sequences with a naming TypeError; validate MeshData positions/normals/colors as 3 finite numbers, UVs as 2 finite numbers and indices as integers at construction. Six regression tests added (extra slash, w handling, junk/short vertices, channel counts, malformed tuples).
- **Consequences**: Malformed assets fail at the boundary with OBJ line numbers instead of silent corruption; 460 tests green, ruff clean, 6/6 aikit gates; simulate hash unchanged (no sample asset changes). Remaining: perspective Mat4*Vec3 guard, builder/primitive UV orientation decision, docs drift, S2 CLI/replay/clock groups.



### ADR-049: Reject ignored CLI flags and harden runtime boundaries
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: --serve/--describe/--playtest/--simulate silently ignored --frames/--size/--diff-out (e.g. --describe --diff-out misreported as a baseline error); CommandLog coerced seed 3.7 to 3 and silently emptied dict frames; run_log permanently reseeded global random; read_json choked on BOM that write_json_atomic peers (load_actions) already tolerate; FixedStepClock minted 15 phantom steps on a backwards wall timestamp and froze on NaN; snapshot coerced non-string names; load_actions reported bare AttributeError without the failing index. The swarm claim that --verify-determinism --trace is accepted was refuted on reproduction (already exit 2) and dropped.
- **Decision**: Extend the standalone-command guards (serve/describe/playtest plus a new simulate window guard) to reject window flags; require integer seeds, finite positive steps and list frames in CommandLog; save/restore random state around run_log; read JSON as utf-8-sig; ignore backwards wall time without retreating the clock and reject non-finite now; require string snapshot names; wrap bad action items as TypeError with actions[i]. Eight regression tests added across CLI, replay, headless, serialization, clock and snapshot suites.
- **Consequences**: Ignored flags now fail fast at exit 2 with the naming command; replay is side-effect-free and strict at the boundary; BOM files load; clocks cannot mint debt or freeze; 467 tests green, ruff clean, 6/6 aikit gates; simulate hash unchanged. Deferred: unbind-resurrect schema, snapshot missing-asset strictness, headless hold-last semantics, UI pause-capture semantics.



### ADR-050: Guard projective misuse and close doc drift
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: Mat4.transform_point silently returned non-divided points for projective matrices (eye-space z instead of NDC) while inverse() already rejected them; docs drifted (README geometry line claimed a skin export, endpoint table omitted /api/inspector and pinned schema 1, ARCHITECTURE pinned scene-doc version 1, omitted gltf/ from the layer tree and pbr from the material-graph row). ADR-029 multi-primitive note is stale (fan-out already ships) but ADRs are append-only, so it stands with this record noting the correction.
- **Decision**: transform_point (and Mat4*Vec3 through it) raises ValueError for projective matrices directing to project_point, mirroring inverse()'s affine check; analysis/world and builder paths are affine-only so behavior is unchanged. Docs: fix the geometry line, add the inspector endpoint row, correct schema versions to 2, add gltf/ and pbr to ARCHITECTURE.
- **Consequences**: Projection misuse fails fast with an actionable message; two math regression tests added; README stays within the 32500-char budget (32495) with the duplicated inspector clause folded into the endpoint table; 468 tests green, ruff clean, 6/6 aikit gates; simulate hash unchanged.



### ADR-051: Fail fast on hierarchy, script, mix and grid boundary misuse
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: Node.add_child accepted duplicate ids and deferred the failure to a later read; load_actions accepted command-log documents and silently dropped their seed; mix_clips clamped per voice, making mixes order-dependent and losing headroom (+1,+1,-1 mixed to 0 instead of 1); SpatialGrid._cells_for iterated an unbounded cell range (a 4001^3-cell box projects to ~87 minutes) and insert() stored the proxy before the iteration could fail, leaving partial state.
- **Decision**: Validate duplicate ids in add_child at write time (blank ids still defer to Scene assignment); reject seed/step-shaped documents in load_actions with a --replay pointer; sum voices then clamp once in mix_clips; cap proxies at 100k cells with a finite-bounds check and materialize the cell list before mutating grid state. Six regression tests added.
- **Consequences**: Hierarchy, script, mix and grid misuse fail at the boundary with actionable messages; mixes are order-independent; enormous proxies raise instead of hanging; 472 tests green, ruff clean, 6/6 aikit gates; simulate hash unchanged. Deferred: unbind-resurrect schema, snapshot missing-asset strictness, hold-last semantics, UI pause-capture semantics, UV-orientation decision, skin oracle purity, sphere pole topology, digest coverage.



### ADR-052: Cover full material, texture and skin identity in asset digests
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: Asset digests feed duplicates() and refresh() change detection, but _digest_material ignored metallic/roughness/emissive, texture digests ignored dimensions (a 2x8 and a 4x4 with identical bytes collided), and _digest_mesh ignored all skinning (joints/weights/names/bind matrices), so variants shared one digest. The parallel claim that refresh() only handles the first record was refuted by reading (it iterates every source) and dropped.
- **Decision**: Hash metallic/roughness/emissive into material digests, width/height plus pixel sha into texture digests, and joint/weight/skin-joint/bind-matrix groups into mesh digests with length-prefixed packing. Two existing assertions that pinned pixel-only texture digests were updated to the new contract. Four regression tests added (metallic/roughness/emissive divergence, reshaped-texture divergence, skin-weight divergence with no false duplicates).
- **Consequences**: Content-distinct assets no longer collide in duplicates()/find_by_digest() and refresh() detects their changes; 473 tests green, ruff clean, 6/6 aikit gates; simulate hash unchanged. apply_ui_action resume idempotence kept as-is (idempotent success, no harm reproduced); texture names stay out of digests by content-addressing design.



### ADR-053: Keep every reported node and isolate bot randomness
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: _node_report dropped any node whose center hit the projection plane (ZeroDivisionError -> continue skipped the whole entry, corrupting node_count and diffs); run_bot permanently reseeded global random like run_log did before ADR-049; run_bot and validate_fairness accepted NaN/Inf steps and wall budgets, silently disabling timeouts and poisoning clocks. The hygiene gate rejects bare except-pass, so the deliberate null-screen keep carries a scoped marker (bare form needs a 3+ char reason word per the checker).
- **Decision**: Degrade on-plane nodes to screen null instead of dropping them; save/restore global RNG around run_bot like run_log; require finite positive step and wall budgets in run_bot and validate_fairness. Five regression tests added (on-plane inclusion with null screen, RNG restore, NaN/Inf step rejection).
- **Consequences**: Frame reports never lose nodes; bot runs are side-effect-free and strictly validated; 475 tests green, ruff clean, 6/6 aikit gates; simulate hash unchanged. apply_ui_action resume idempotence and unbind-resurrect stay filed as judgment calls, not defects.


### ADR-054: Add deterministic particle bounce, friction and contact-kill
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: Particles stopped dead on every contact, so games needing sparks, debris or bouncing shots would hand-roll response math with divergent trajectories and hashes.
- **Decision**: Extend ParticleSystem.step with restitution=0.0, friction=0.0, kill_on_contact=False (defaults reproduce the legacy dead stop bit-identically, including a verbatim zero-assignment branch so no negative zero leaks into traces). Validation precedes the empty-box fast path. On a hit: kill drops the particle; else per-axis reflect-or-zero in swept X-Z-Y order with REST_SPEED 0.05 settle snapping; friction scales tangential velocity only on hit steps. CubeDemo gains a floor slab AABB center (0,-0.05,0) half (10,0.05,10) with restitution=0.45 stepped in update() but excluded from snapshot(). No Emitter, Particle, report, renderer, CLI or schema changes.
- **Consequences**: The fountain visibly bounces in headless frames while the simulate hash 772cac5232a0947b8f6d1914a5cf0cde is unchanged. Perf budget: step wall at most 1.05x legacy at 1k particles by 8 AABBs. Known quirk (pre-existing, filed as follow-up): a particle sliding tangentially while in box contact relocates to the box min face via the interior-start clause of the swept pass; the fountain never triggers it because lifetimes end before any settle.


### ADR-055: Fix slide-teleport by gating the sweep interior clause
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: The swept pass ejected any point strictly interior on the sweep axis to the min face, including points resting on a face (within POINT_SKIN) whose tangential motion should slide. A resting particle with sideways velocity teleported to the box corner and stopped. Supersedes the ADR-054 quirk paragraph: the quirk is fixed, not merely filed.
- **Decision**: Gate the interior-start clause on strict interiority on every axis (no skin tolerance), computed from the already-available point coordinates. Face-contact points (offset exactly one skin outside) skip the clause and slide; genuinely deep-interior spawns eject exactly as before. Two-line change in _move_point_flat; no signature, schema, or behavior change for crossings, rests, or ejections.
- **Consequences**: Sliding preserves tangential motion deterministically; frame-70 demo hash e37b744448a1fbbb5cf5f390f41753db is bit-identical pre/post fix and the simulate hash is unchanged. Failing-first slide/graze tests plus a deep-interior preservation lock added. Tangential exit off a box edge while still in the skin band now slides off cleanly instead of teleporting.


### ADR-056: Add skin-aware batch merging for identical rigs
- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: merge_batches skipped every skinned mesh, so rigged crowds paid one draw per model with no engine path to consolidate; per-game rig merging would fork draw-call accounting and frame hashes.
- **Decision**: Merge skinned groups keyed by material, joint-name tuple and node world-matrix tuple, concatenating positions, normals, UVs, colors, joints and weights verbatim with the shared inverse binds; the merged node reuses the common world matrix so deformation is bit-exact. MeshBuilder gains a mode-guarded add_skinned_mesh path; plan_batches and the merge summary gain additive skin counters; the web inspector exports them. Cross-transform merges (inverse-bind rebasing) and palette-union remaps stay future.
- **Consequences**: N identical rigs render as 1 draw with pixel-identical frames to the unmerged scene (proven by a headless Engine pixel-parity test on a test rig module). Static plans, pins and the simulate hash are unchanged (CubeDemo is unskinned). Perf budget: merge wall at most 1.3x current cost on equivalent groups; runtime draws strictly decrease.
### ADR-057: Key skin-aware batch merges on the full bind palette

- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: The skin-aware merge keyed groups by material, joint-name tuple and node world matrix only, and MeshBuilder accepted any member with matching joint names. Two rigs sharing joint names but carrying different inverse bind matrices merged into one group keeping the first binds, so the second rig deformed against the wrong rest pose. Reproduced with identical joints/materials/transforms and shifted binds collapsing to one group.
- **Decision**: Extend the plan/merge skin keys with the inverse bind matrix tuple and reject mismatched binds in MeshBuilder.add_skinned_mesh alongside the joint-name check. Remove the unused particles._AXES constant left over from the swept-pass change.
- **Consequences**: Differing bind palettes stay in separate groups and the builder fails fast at the boundary; identical rigs still merge to one draw with pixel-identical frames. 496 tests green, ruff clean, 6/6 aikit gates; simulate hash unchanged (CubeDemo is unskinned).


### ADR-058: Fix six reproduced 12-module swarm defects with minimal patches

- **Date**: 2026-11-04
- **Status**: Accepted
- **Context**: 12 parallel analysis subagents (one module each) returned completed documents; main session sampled and reproduced every implemented claim, refuted one (S04 None-context with schema 1 masked by legacy fallback, confirmed with schema 2) and narrowed one (animation duration must keep event-only clips working). Fabricated-batch rule not triggered: all sampled claims reproduced.
- **Decision**: Six minimal fixes: input.bind blank-context misroute (None vs empty), input.from_dict context str-coercion, particles.step and headless.run_simulation NaN/Inf step rejection, animation.duration tracks-only when tracks exist (event-only fallback preserved), analysis._stats per-cell grid divisor, mixer.render single master factor. Seven regression tests added (input x2, particles, headless asserts, animation x2, analysis grid, audio master).
- **Consequences**: 503 tests green, verify-determinism 120 ok, simulate hash 772cac5232a0947b8f6d1914a5cf0cde unchanged, headless report schema 10 ok, 6/6 aikit gates after fix pass. Filed-but-deferred: plan-vs-merge grouping divergence, sprite oracle vs renderer sizing, hold-last pressed parity, interior-eject direction, unbind-resurrect, touch-trigger hysteresis (real but behavior-changing, need separate versioned decisions).

### ADR-059: Fix five reproduced swarm defects with failing-first pins

- **Date**: 2026-11-05
- **Status**: Accepted
- **Context**: 12 parallel analysis subagents returned completed documents; main session reproduced a sample before touching code and refuted one flagship claim (batching B1 wrong-normal: code already computes transpose(inverse), verified against Mat4 column-major layout and rotation_z repro giving correct (0,1,0)). Five sampled claims reproduced and fixed.
- **Decision**: Five minimal fail-fast fixes: input contexts inherit custom bindings (merged from self.bindings, not DEFAULT_BINDINGS), Vec3 mul rejects non-numeric operands, Track rejects duplicate keyframe times (strictly increasing), PauseMenu.move requires int (rejects float/bool), web simulate step rejects non-finite (400 not 500). Five regression tests added; README tree fixed for test_swarm_fixes.py with size-budget trims; codebase map refreshed via update_knowledge_base.
- **Consequences**: 520 tests green, verify-determinism 120 ok hash 772cac5232a0947b8f6d1914a5cf0cde unchanged (no re-pin), headless 320x180 report ok, --describe accurate, 6/6 aikit gates pass. Filed-but-deferred: mesh_builder vs batch key divergence, sprite oracle drift, unbind resurrection, trigger teleport misses, audio unknown-bus policy, broadphase large-query contract (real but behavior-changing, need separate versioned decisions).

### ADR-060: Fail-fast on History capacity type, blank input bindings, unknown audio bus
- **Date**: 2026-11-05
- **Status**: Accepted
- **Context**: Stage 3 swarm triage reproduced three validation holes with scripts: History(True)/2.5 accepted, InputMap.from_dict accepted blank action/key while bind() rejects, Mixer.play accepted typo bus with silent full gain.
- **Decision**: Reject non-int History capacity with TypeError (bool explicitly rejected); reject blank action/key in InputMap.from_dict and context maps with ValueError matching bind(); reject unknown Mixer bus with ValueError (allow master). Three regression tests added.
- **Consequences**: No sim-hash change (validation-only, default paths untouched); typo bugs fail fast; audio unknown-bus deferred item from ADR-059 now closed.

### ADR-061: Add deterministic CPU view-frustum culling to the core renderer
- **Date**: 2026-11-05
- **Status**: Accepted
- **Context**: The renderer drew every world-visible node with no frustum test, so draw calls were the scaling limit; per-game culling would fork draw accounting and frame hashes.
- **Decision**: Add GL-free `keystone/culling.py` (normalized 6-plane extraction from `view_projection`, 8-corner world AABB via `world_matrix`, p-vertex test, on-plane visible, skinned always visible, `cull_scene()` reference API) plus frozen `Scene.culling` (`CullingSettings.enabled`, default on). The color pass culls inline in `group_instances(scene, planes)` reusing the already-computed world matrix (same predicate as `cull_scene`, proven by an agreement test; a second full traversal measured 1.38x so the inline path was chosen); the shadow depth pass is unchanged (off-camera casters still shade the frame). Gate with `--culling/--no-culling` in every `__main__` guard list; `--no-culling` preserves legacy pixels. Bump frame report schema 10 to 11 with `scene.culling`, add `capabilities.culling`, persist optional `environment.culling` in snapshot schema 1, export `culling` in the web scene/inspector, and extend `last_stats` with `culled_nodes/culling_enabled` plus a HUD `CULL N OFFSCREEN` line.
- **Consequences**: Off-screen meshes skip color-pass draws with identical on-screen pixels (10 behind-camera cubes: 6→5 draws, 830→710 tris, `culled_nodes` 10; `--no-culling` renders the legacy frame); `--simulate --frames 120` hash unchanged because culling never enters `snapshot()`. Frame/report hashes change and were re-pinned explicitly. Perf budget (measured, trimmed-mean over 40 headless frames at 320x180): CubeDemo wall `<=1.15x` no-cull baseline (observed 1.11x). Light-frustum shadow culling, LOD and occlusion remain future.

### ADR-062: Harden the 12-module engine audit with reproduced, fail-fast fixes

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: A second 12-module swarm (renderer, scene, loop, input, animation, particles, audio, collision, serialization, batching, HUD, web) returned 423 evidence rows. The lead reproduced the high-severity candidates independently; no batch was invalidated. The recurring root causes were permissive dataclass fields, frame-sampled one-shot edges, duplicated/nondeterministic serialization, and counters that disagreed with the renderer.
- **Decision**: Land minimal root-cause fixes with a failing-first test each: strict finite/type validation for `ActionState`, `InputMap`, `Transform`, `Node`, lights, particles, audio, physics and `CommandLog`; context-isolated binding round-trips; separate mouse-look vs click gating and pending-edge/look delivery across zero-step frames; one-shot repeated headless actions; trace deep copies; `Scene` reciprocal parent/child construction, iterative traversal, snapshot root/next-id preservation and strict versions; unique atomic temp files plus strict JSON and `stable_hash`; material-graph duplicate/cycle validation; PNG framing bounds; animation wrap events, channel type checks and inverse-transpose normals; nearest-face particle ejection; character step-up remaining-delta/zero-rise/nearest-face fixes; inside-sphere ray semantics and keyed raycast ties; exclude-aware merge and truthful instancing counters; playtest seed/witness/audit-trail fixes; web 400s, frame inference, empty-live-scene preservation, false settings, HEAD/405 and keep-alive close; report world/triangle/alpha/settings comparisons; singular-model and shadow-state renderer guards; glTF V-origin conversion; and the documented schema/version/capability drift.
- **Consequences**: Full suite 547+ tests green; `--verify-determinism --frames 120` remains `772cac5232a0947b8f6d1914a5cf0cde`; `--simulate --frames 120 --expect-hash 772cac...` exits 0; headless PNG/report proofs and 6/6 AIKit gates pass. Valid data is unchanged; invalid data now fails at the boundary. Filed-but-deferred items (stationary deep-particle depenetration, renderer cache eviction, report-hash image-path removal, HUD alpha blending, sprite size clamp, broadphase large-query policy, trigger teleport hysteresis, stateful web Step, emitter speed semantics, renderer cache and asset digest improvements) are recorded with reproductions in the Stage 4 report and are not silently implemented.

### ADR-063: Close the deferred audit items with 18 fixes and 9 evidenced drops

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The first closure pass left 26 verified defects deferred and several pre-fix reproduction scripts still asserted the old contract. The reviewer required every item to be fixed with a failing-first test or formally dropped with evidence, and every reproduction to become a passing post-fix assertion.
- **Decision**: Fix glTF reflected/singular matrix decomposition, skinned-node transform semantics (ignore the mesh node transform), finite normalized skin weights, context-loss-safe skinned release, stationary deep-particle depenetration, emitter speed as a magnitude, mixer bus removal muting, a minimum pitch guard, broadphase large-query linear fallback, grounded-only platform carry, zero-gravity ground probes, strict sphere tangency, negative-zero hash canonicalization, opaque HUD alpha blending, tiny-canvas menu suppression, diagnostics schema cleanup, explicit web reset-step labeling, finite animation track values/zero quaternions, sorted clip tracks, integer unique glTF joints, boolean coordinate rejection, Material/TextureData type checks, finite perspective parameters, world-visible disabled culling, pressure-free glTF weight validation, and finite material-graph parameters. Formally drop, with the recorded evidence and reasons: GPU cache eviction (VRAM/lifecycle policy), emitter deletion mid-flight (explicit author action; per-particle force snapshots would change the Particle contract), sprite clamp oracle (deferred visual policy), trigger teleport hysteresis (needs a swept temporal contract), report hash image path (intentional artifact identity; `same_image` is the pixel check), web resource/deployment limits, sub-120px exact headless capture (GLFW minimum; the message is now truthful), `--simulate` action-count default (documented behavior), and renderer cache/asset-digest performance work (workload/policy-dependent).
- **Consequences**: 644 tests green; 22/22 post-fix reproduction scripts pass via `reports/keystone-swarm-repro/verify_all.py`; the five named stale scripts (m2, m6, m7, m9, m11) are post-fix assertions and their `.pre_fix.py` evidence is preserved; determinism remains `772cac5232a0947b8f6d1914a5cf0cde`; headless schema 11 and `--describe` remain accurate; 6/6 AIKit gates pass. The drops are documented in `reports/keystone-swarm-deferred-closures.md`, not silently omitted.

### ADR-064: Reject malformed glTF accessors, asset cycles and unsafe direct pitch

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: A final broad M1 probe still reproduced three real validation gaps outside the original 26-row list: glTF accepted FLOAT indices, SCALAR POSITION and negative accessor counts; the asset registry accepted transitive dependency cycles; and assigning `PerspectiveCamera.pitch` directly above the clamp could make `look_at` fail.
- **Decision**: Enforce glTF accessor type/component rules for POSITION and indices, reject negative accessor counts even without a bufferView, detect transitive asset dependency cycles at registration, and clamp pitch inside `PerspectiveCamera.forward()` while preserving the stored value.
- **Consequences**: 647 tests green; 23/23 post-fix reproduction scripts pass; determinism remains `772cac5232a0947b8f6d1914a5cf0cde`; malformed imports and cycles now fail at the boundary, and direct camera pitch stays render-safe.

### ADR-065: Add deterministic prefabs for reusable scene subtrees

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: Unity/Unreal-style authoring needs a reusable entity/template primitive. Keystone could save whole scenes but had no way to capture a subtree and instantiate isolated copies without rebuilding it by hand; AI clients also lacked a structural prefab description.
- **Decision**: Add `keystone.prefab.Prefab` with `from_node()`, `from_scene()`, `instantiate(scene, parent=None, instance=None)`, `node_count` and JSON-safe `describe()`. Templates are detached; components are deep-copied per instance; mesh/material payloads stay shared; IDs become `instance:original-id` or scene-allocated when no prefix is given. Export `Prefab` from the public API and add `capabilities.prefabs` to `--describe`. `Prefab.instantiate(scene)` is the canonical call to avoid a `scene -> prefab -> scene` import cycle.
- **Consequences**: 652 tests green; prefab instances are isolated and deterministic, duplicate instance IDs fail through the existing scene duplicate guard, and the five-operation game contract is unchanged. A scene-editor UI and prefab file format remain future tooling work.

### ADR-066: Add a versioned project manifest and one-command scaffolding

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: Keystone could load an external game only through `--game package.module:Factory`; a human or AI had to hand-create a package, remember the five operations and pass a long spec. Unity/Unreal-style onboarding needs a project unit.
- **Decision**: Add `keystone.project` with a schema-1 `keystone.json` manifest (`name`, `game`, `description`, `assets`), strict load/save, `ProjectContext.describe()`, `create_project()`, and `load_project_game()`. Add `python -m keystone --new DIR [--name NAME] [--force]` scaffolding (`keystone.json`, a generated five-operation game module, README, `.gitignore`) and `--project DIR|keystone.json` to open it. `--project` adds the directory to the import path, uses the manifest game unless `--game` overrides it, and adds a `project` object to `--describe`.
- **Consequences**: A new project runs with one create command and one open command; generated projects are deterministic, headless-ready and contract-validated. Project manifests are local JSON and do not change the engine's five-operation contract. Prefab persistence, a scene-editor workflow and behavior/system hooks remain future work.

### ADR-067: Add a web-console scene editor with hierarchy, transforms and prefabs

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The web console could inspect a scene but not select or edit it; a Unity/Unreal-style workflow needs a hierarchy, transform editing and prefab insertion from the same AI-addressable API as the viewer.
- **Decision**: Add `keystone.web.editor` helpers and schema-1 `/api/editor`: `GET` returns hierarchy (nodes, roots, parent/child ids, local transforms, world matrices, tags/layers/components), selection and saved prefabs; `POST` supports `select`, `transform` (finite position/rotation/scale arrays), `save_prefab` (capture the selected node with `Prefab.from_node`) and `insert_prefab` (deterministic instance prefix or scene IDs). The console gains a hierarchy `<select>`, transform fields, prefab name/instance inputs and apply/save/insert buttons; the viewer reloads after edits. `--describe` advertises the editor schema and `/api/editor`.
- **Consequences**: Humans and AI clients share one editor contract; selection and prefabs are session-local, transforms mutate the live scene, and prefab insertion uses the deterministic prefab system. Editing a game-owned scene may be overwritten by the next `update()`; persistent editor state, undo/redo and prefab files remain future work. The five-operation game contract is unchanged.

### ADR-068: Persist versioned prefabs through the asset registry

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: Prefabs were in-memory templates; a Unity/Unreal-style authoring loop needs prefab files that survive a process restart and resolve shared mesh/material payloads without duplicating binary data. The asset registry already owned stable ids, digests, dependencies and hot reload but knew only meshes, materials and textures.
- **Decision**: Add `PREFAB_SCHEMA_VERSION = 1`, strict `Prefab.to_dict()`/`from_dict()` documents (transform, visibility, tags, layer, components and registered mesh/material ids), and atomic `Prefab.save()`/`load()` writing `.kprefab` files. Loading custom components requires an explicit `component_types` name map; non-JSON components, unknown types and wrong asset kinds fail at the boundary. Extend `ASSET_KINDS` with `prefab`, teach `asset_kind()`/`kind_from_suffix()`/`default_loader()` and `AssetRegistry.register_file(..., component_types=...)` about the kind, derive prefab dependencies from referenced assets automatically, and digest the canonical JSON document. Refresh uses a registry-bound loader so reloads re-resolve mesh/material ids.
- **Consequences**: 673 tests green; prefabs are a first-class asset with stable hashes, dependency tracking, missing-dependency reporting and hot reload; serialized files hold ids rather than duplicate payloads; the five-operation game contract and core module boundaries are unchanged. Editor prefab libraries and undo/redo persistence remain future work.

### ADR-069: Add node authoring and bounded undo/redo to the web editor

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The scene editor could select, transform and insert prefabs but could not create, delete, duplicate or reparent nodes, so human and AI authoring stopped at template placement. There was no way to recover from a bad edit, and mesh/material assignment from the asset registry was unavailable.
- **Decision**: Bump `EDITOR_SCHEMA_VERSION` to 2 and centralize `EDITOR_ACTIONS` in `keystone.schema` so the CLI description and web schema cannot drift. Add pure `create_node`, `delete_node`, `duplicate_node` and `reparent_node` helpers plus a bounded `EditorHistory` that snapshots the node tree, restores it atomically when an action fails, and exposes undo/redo depths. Wire the actions through `/api/editor`, accept registry asset ids for node mesh/material fields, and add console controls for create/duplicate/delete/reparent, undo and redo. `duplicate_node` reuses the prefab cloner so component copies stay isolated.
- **Consequences**: 674 tests green; authoring actions validate before mutation, failed edits leave the scene unchanged, undo/redo preserves node IDs while replacing node objects, and the editor document reports history depth. Selection and history remain session-local; persistent editor prefabs, scene files and component authoring remain future work. The five-operation game contract is unchanged.

### ADR-070: Add a file-backed prefab library to the editor

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: `.kprefab` persistence existed, but the editor kept captured prefabs in a session dictionary. Closing the console lost the authoring library, and AI clients could not discover what was on disk or why an entry failed to load.
- **Decision**: Add `keystone.prefab_library` with `PrefabLibrary` and `PrefabEntry`: one directory of `.kprefab` files, portable name validation that blocks path traversal, atomic save, registry/component-aware load, stable listing and per-entry error reporting. Wire an optional library into `GameSession`, list `source`/`error`/`node_count` in `/api/editor`, lazily load an entry on first insert, and expose the active `workspace.prefab_dir`. `--project .` defaults the library to `<project>/prefabs`; `--prefab-dir DIR` overrides it. Rebind the library to the game's live `AssetRegistry` after `build_scene()` because games may rebuild their registry.
- **Consequences**: 679 tests green; prefab authoring survives console restarts, invalid names and corrupt files are reported without breaking the editor, and only prefab writes touch the configured library directory. Project asset import, scene files and component authoring remain future work.

### ADR-071: Import project manifest assets into the game registry

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: `keystone.json` already listed `assets`, but nothing loaded them. A Unity/Unreal-style project needs relative `.obj`, `.png` and `.kprefab` files to become stable registry ids before scenes and editor commands reference them, without duplicating import code in every game.
- **Decision**: Add `project_asset_id`, `import_project_assets` and `attach_project_assets`. Manifest paths must be relative and stay inside the project; ids are deterministic `project:<relative-path>` strings, kinds come from the file suffix, and prefab entries receive the game's `component_types`. `load_project_game` and the `--project` CLI path attach assets to `game.assets` when the project declares any, with an actionable `Why:`/`Fix:` error on failure. The generated game owns one `AssetRegistry`, registers built-in meshes/materials with `replace=True`, and never replaces the registry during rebuilds.
- **Consequences**: 683 tests green; projects can ship assets without hand-wiring registrations, unsafe or missing paths fail before rendering, and editor asset ids survive rebuilds. Scene files, component authoring and play-in-editor remain future work.

### ADR-072: Persist typed components in scene snapshots

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: Scene snapshots preserved node identity, transforms, tags, layers, visibility, meshes and materials, but dropped typed components. Prefabs already had a component codec, and duplicating that logic would drift. A Unity/Unreal-style scene file must round-trip the same authored data the editor shows.
- **Decision**: Extract the component codec into `keystone.component_codec` and use it from both prefabs and snapshots. Bump `SCENE_SNAPSHOT_VERSION` to 2 and write a sorted `components` list per node; `scene_from_dict(..., component_types=...)` reconstructs them, rejects duplicate types, unknown names and unsupported payloads, and still accepts schema-1 snapshots without components.
- **Consequences**: 685 tests green; scene snapshots preserve dataclass, `to_dict`/`from_dict` and JSON-primitive components; loading a component-bearing scene without a type map fails explicitly. Editor scene files and component authoring remain future work.

### ADR-073: Add file-backed scene save/load to the editor

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: Component-aware snapshots made scene files possible, but the editor still could not persist authored scenes. A Unity/Unreal-style workflow needs named `.kscene` files that survive restarts, restore in place and report broken entries without taking down the editor.
- **Decision**: Add `keystone.scene_library` with `SceneLibrary`/`SceneEntry`: portable name validation, atomic `.kscene` save, strict registry asset-reference validation, component-aware load and `load_into()` backed by `restore_scene()`. Bump the editor schema to 3, add `save_scene`/`load_scene`, expose saved scenes plus `workspace.scene_dir`, and add console controls. `--project .` defaults the library to `<project>/scenes`; `--scene-dir DIR` overrides it. Loading a scene clears selection and undo history while preserving the game-owned `Scene` object.
- **Consequences**: 691 tests green; authored scenes survive console restarts, missing/wrong-kind assets and corrupt entries fail explicitly, and restore keeps `self.scene` identity. Asset browser assignment, component authoring and play-in-editor remain future work.

### ADR-074: Add registry asset inventory and assignment to the editor

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: `create_node` could reference registry assets by id, but existing nodes could not be inspected or reassigned. A Unity/Unreal-style inspector needs the asset browser and node mesh/material fields in the same AI-addressable editor document.
- **Decision**: Bump the editor schema to 4, include the registry's JSON-safe asset inventory (`id`, `kind`, `sha256`, `source`, `dependencies`) and each node's resolved `mesh`/`material` ids, and add `assign_asset` with `mesh`/`material` fields that assign or clear through the registry. Validate missing/kind-mismatched ids, route the mutation through `EditorHistory`, and add mesh/material selects plus an apply button to the console.
- **Consequences**: 692 tests green; humans and AI clients can discover assets and reassign node payloads with undo, while invalid ids fail with 400 before mutation. Component authoring and play-in-editor remain future work.

### ADR-075: Add typed component authoring to the editor

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The editor displayed component names but could not add, edit or remove them. Game-defined components already had a shared codec and optional `game.component_types` map for prefabs and scenes, so the editor lacked only the authoring contract and UI.
- **Decision**: Bump the editor schema to 5, expose the game's `component_types` names and each node's serialized `component_data`, and add `set_component`/`remove_component` actions. Data is decoded through `component_codec`, replacements are keyed by type, unknown or non-serializable payloads fail with 400, and mutations run through `EditorHistory`. The console adds a type select, JSON data editor and set/remove buttons.
- **Consequences**: 693 tests green; component edits undo and survive `.kscene` save/load, while games without a `component_types` map reject component authoring explicitly. Play-in-editor and richer component field forms remain future work.

### ADR-076: Add play/step/stop with authored-scene restore

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: `/api/simulate` rebuilds the game scene, so running the game from the editor discarded authored changes. A Unity/Unreal-style workflow needs a play mode that advances the live scene and restores the authored state on stop.
- **Decision**: Bump the editor schema to 6 and add `play_start`, `play_step` and `play_stop`. Start snapshots the component-aware scene with `scene_to_dict`; step calls `game.update(FIXED_STEP, ActionState)` for a bounded frame count with optional action payloads; stop restores through `restore_scene`, clears history/selection and reports `play.active`/`play.frames`. Editing actions and `/api/simulate` are blocked while playing. The console adds Play/Step/Stop controls.
- **Consequences**: 694 tests green; authored scene graph state is restored after play, while game-owned counters (time, particles) are not rewound; play mode is a scene preview, not a full state rewind. Full game-state snapshots and inspector property editing remain future work.

### ADR-077: Add inspector property editing for existing nodes

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The editor could create nodes with names, tags, layers and visibility, but could not change those properties afterwards. A Unity/Unreal-style inspector needs rename, hide/show, tagging and layer reassignment without delete-and-recreate.
- **Decision**: Bump the editor schema to 7 and add `set_node` with optional `name`, `visible`, `tags` and `layer` fields. Validate every supplied value before mutating, update atomically through `EditorHistory`, reject blank names/layers, non-boolean visibility and non-list tags, and add inspector fields plus an apply button to the console.
- **Consequences**: 695 tests green; node metadata edits undo cleanly and remain compatible with scene files, prefabs and queries. Transactional batch authoring and asset previews remain future work.

### ADR-078: Add atomic batch authoring for AI clients

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: AI clients often need several related edits (create a node, name it, assign assets, parent a child). Sending them one by one leaves partial scenes on failure and creates many undo steps.
- **Decision**: Bump the editor schema to 8 and add `batch` with up to 100 actions from a fixed scene-mutating set (`transform`, `set_node`, `assign_asset`, `set_component`, `remove_component`, `create_node`, `delete_node`, `duplicate_node`, `reparent_node`, `insert_prefab`). Run sub-actions through a reentrant session lock with history suppressed, take one pre-batch snapshot, restore the whole scene and selection on failure, and reject nested batches, undo/redo, play and file actions.
- **Consequences**: 696 tests green; an AI can apply a complete structural edit atomically and undo it in one step, while invalid or unsupported sub-actions fail before mutation. Asset previews and richer schema hints remain future work.

### ADR-079: Import project prefabs after their asset dependencies

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: Manifest assets were imported in list order. A `.kprefab` listed before its mesh dependency failed even though both files existed, which made manifest ordering a hidden constraint.
- **Decision**: Resolve and validate every manifest path first, import non-prefab assets in manifest order, then prefabs, and return records in the original manifest order. Missing paths fail before any registration.
- **Consequences**: 697 tests green; manifest order no longer constrains prefab dependencies and a missing file cannot leave a partially imported project. Asset metadata introspection remains future work.

### ADR-080: Expose kind-specific asset metadata in the editor

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The editor could list asset ids and kinds, but an AI client could not tell a useful mesh from an empty one, compare material factors, check texture size or see a prefab's contents without loading raw payloads.
- **Decision**: Bump the editor schema to 9 and enrich `asset_entries()` with metadata: mesh vertices/triangles/UV/color/skin-joint flags, material color/specular/shininess/metallic/roughness/emissive/texture flag, texture name/size, and prefab node count plus resolved asset dependencies. Keep the registry's id/kind/sha256/source/dependencies fields unchanged.
- **Consequences**: 698 tests green; AI clients can choose assets from summaries and catch empty or mismatched assets before assignment. Scene startup and asset previews remain future work.

### ADR-081: Open a saved scene when the editor starts

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: `.kscene` files survived restarts, but every console start rebuilt the game scene and required a manual load. A Unity/Unreal-style project should open its scene directly.
- **Decision**: Add `--scene NAME` for `--serve` with `--project` or `--scene-dir`, pass `initial_scene` through `serve`/`create_server`/`GameSession`, and eagerly build the game scene and `load_into` the named entry before the first request. Missing libraries or entries fail at startup with explicit errors.
- **Consequences**: 700 tests green; the editor opens on the authored scene with empty history/selection, and invalid scene names fail before serving. Non-serve scene loading and asset previews remain future work.

### ADR-082: Scaffold the editor workflow into new projects

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: New projects had `keystone.json` and a game module, but no prefab/scene directories or component hook, so the editor workflow required manual setup and `--scene` had no default library.
- **Decision**: Make `create_project()` create `prefabs/` and `scenes/` with short README files, initialize `self.assets = AssetRegistry()` and `self.component_types = {}` in the generated game, and document the save/serve/`--scene` loop in the generated README.
- **Consequences**: 700 tests green; a new project can open the console, save prefabs/scenes and reload them without extra setup, while existing projects remain compatible. Editor camera polish and non-serve scene loading remain future work.

### ADR-083: Expose dataclass field schemas for component authoring

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: AI clients could list component type names but not the fields needed for `set_component`, so payloads were guesswork. Dataclasses already carry enough metadata to describe their fields safely.
- **Decision**: Bump the editor schema to 10 and add `component_schemas`: dataclass types expose field name, type name, required flag and JSON-safe default; non-dataclass types expose an empty field list with a manual-codec note. No runtime component data is exposed beyond the existing serialized `component_data`.
- **Consequences**: 700 tests green; an AI can construct valid dataclass component payloads from `/api/editor` and still fall back to the `to_dict`/`from_dict` contract for custom types. Editor camera polish and non-serve scene loading remain future work.

### ADR-084: Add safe rename/delete for prefab and scene libraries

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The editor could save and load library entries but never rename or remove them, so AI clients had no lifecycle management and stale files accumulated.
- **Decision**: Add `PrefabLibrary`/`SceneLibrary` `rename()` and `delete()` with portable names, missing-entry KeyErrors, destination collision checks, raw JSON name updates, and atomic writes. Expose `rename_prefab`, `delete_prefab`, `rename_scene` and `delete_scene`; keep the cached prefab dictionary in sync and reject the actions in batches or play mode. Bump the editor schema to 11.
- **Consequences**: 703 tests green; library lifecycle is safe and AI-addressable, while deletes remain immediate and intentionally non-undoable. Library UI controls and editor camera polish remain future work.

### ADR-085: Expose library rename/delete in the console

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: Rename/delete existed only in the JSON API; humans had to call the API directly to manage scene and prefab files.
- **Decision**: Add new-name fields plus Rename/Delete buttons for scene and prefab libraries, wire them to the existing schema-11 actions, and include them in the busy-state button set. No API or schema change.
- **Consequences**: 703 tests green; the console covers the full save/load/rename/delete lifecycle for both libraries. Editor camera polish and non-serve scene loading remain future work.

### ADR-086: Add an independent orbit camera to the editor viewport

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The WebGL viewport always used the game camera, so inspecting an authored scene from another angle required changing gameplay state. A Unity/Unreal-style editor needs viewport navigation independent of the scene.
- **Decision**: Add a `lookAt` matrix and spherical editor camera state to `viewer.js`: left-drag orbits, the wheel zooms within bounds, and Reset view re-frames from the scene camera. The editor camera survives scene refreshes, while the game camera remains untouched. Add a viewport Reset view button and a `touch-action: none` canvas rule.
- **Consequences**: 703 tests green and both JS modules pass `node --check`; navigation is independent of gameplay state, with no pan/fly or gizmo controls yet. Non-serve scene loading remains future work.

### ADR-087: Suggest saved scene and prefab names in the console

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The console listed saved scenes/prefabs in editor state but its text inputs required remembering exact names, which made load/rename/delete error-prone.
- **Decision**: Add `<datalist>` suggestions populated from `editor.scenes` and `editor.prefabs`; labels show node counts or a load-error marker. No API or schema change.
- **Consequences**: 703 tests green and both JS modules pass `node --check`; the console exposes the same library names the AI API already returns. Non-serve scene loading remains future work.

### ADR-088: Load saved scenes for simulate and headless runs

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: `.kscene` files were usable only through `--serve`; AI clients could not simulate or render an authored scene without starting the console.
- **Decision**: Add optional `scene` parameters to `run_simulation()` and `Engine`, prepare the game scene once in the CLI, restore the named `.kscene` through `SceneLibrary`, and pass it to the chosen run. Allow `--scene` with `--serve`, `--simulate` or `--headless` when `--project`/`--scene-dir` supplies the library; reject other combinations.
- **Consequences**: 705 tests green; saved scenes drive editor, simulation and headless rendering without rebuilding, while replay/playtest scene loading remains future work.

### ADR-089: Load saved scenes for replay and playtest

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: Replay and playtest create fresh game instances, so the simulate/headless prepared-scene path could not be reused. Their factories also skipped project asset attachment.
- **Decision**: Add optional `scene_loader(game, scene)` hooks to `run_log`, `verify_log`, `run_bot` and `validate_fairness`, called after each fresh `build_scene()`. Extend `--scene` to `--replay` and `--playtest`, build the scene loader lazily, and use a shared `make_game()` factory that reattaches project assets for every run. Fairness probes now see the same authored layout.
- **Consequences**: 708 tests green; transcripts and fairness verdicts run against saved scenes, and project assets are available to every fresh instance. Windowed scene loading and editor visual polish remain future work.

### ADR-090: Complete scene loading across verify and windowed runs

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: After simulate, headless, replay and playtest support, `--scene` was still rejected for verify-determinism and windowed runs even though both already build a scene and can accept a prepared one.
- **Decision**: Add optional `scene_loader` to `run_script`, `verify_determinism` and `assert_deterministic`, pass the CLI scene loader through both verify passes, and allow `--scene` on the windowed path where the prepared scene already reaches `Engine`. `--describe` remains the only incompatible command.
- **Consequences**: 710 tests green; every runnable path accepts authored scenes except discovery, while windowed execution itself remains covered by the existing startup checks rather than a display-dependent test.

### ADR-091: Render dataclass component schemas as console inputs

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The API exposed dataclass field schemas but the console still required hand-written JSON, so human component authoring remained error-prone despite the schema data.
- **Decision**: Generate typed inputs from `component_schemas` for int, float, string, boolean and JSON-valued fields, prefill from the selected component or defaults, parse values back into a data object for `set_component`, and retain the JSON editor for custom `to_dict`/`from_dict` codecs. No API or schema change.
- **Consequences**: 710 tests green and `app.js` passes `node --check`; dataclass components are form-editable while custom types keep the explicit JSON path. Visual selection focus and asset previews remain future work.

### ADR-092: Add focus-selected framing to the viewport camera

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The orbit camera could navigate freely but could not jump to the selected node, which made large scenes slow to inspect.
- **Decision**: Add `SceneViewer.focusNode(nodeId)`: read the selected node's world translation, set it as the orbit target, clamp the distance to a useful range, and re-render. Add a Focus selected viewport control and cover the JS with `node --check`.
- **Consequences**: 710 tests green; selection and viewport navigation share one workflow, while selection highlighting and asset previews remain future work.

### ADR-093: Highlight the selected node in the viewport

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The hierarchy and inspector showed the selected node, but the 3D viewport did not, so selection was ambiguous in dense scenes.
- **Decision**: Add `SceneViewer.setSelected(nodeId)`, pass the current editor selection on every `showEditor`, and add a `u_selected` fragment-shader rim term. No API or schema change.
- **Consequences**: 710 tests green and both JS modules pass `node --check`; selected geometry is visibly outlined without affecting the game camera or scene data. Asset previews and richer viewport tools remain future work.

### ADR-094: Add console keyboard shortcuts for common editor actions

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The console exposed buttons for undo, redo, delete and focus, but keyboard-driven editing was unavailable and the interface encouraged mouse-only use.
- **Decision**: Add document-level shortcuts when focus is outside inputs/textareas/selects/contenteditable: Ctrl/Cmd+Z undo, Ctrl/Cmd+Shift+Z or Ctrl/Cmd+Y redo, Delete deletes the selected node, F focuses it, Escape clears selection. Reuse the existing `run()` busy guard and editor actions; no API or schema change.
- **Consequences**: 710 tests green and `app.js` passes `node --check`; shortcuts and buttons share one validated command path. Asset previews and richer viewport tools remain future work.

### ADR-095: Show kind-specific asset metadata in the console

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The editor API exposed mesh/material metadata, but the console asset selectors showed only ids, so humans could not compare counts or material factors before assignment.
- **Decision**: Add an `asset-info` readout that renders the selected mesh/material metadata as formatted JSON and refresh it on selection changes. No API or schema change.
- **Consequences**: 710 tests green and `app.js` passes `node --check`; asset metadata is visible in both AI documents and the human console. Thumbnail previews remain future work.

### ADR-096: Add mesh bounds to editor asset metadata

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: Mesh metadata listed vertex and triangle counts but not extents, so AI clients could not reason about size or choose focus distances.
- **Decision**: Bump the editor schema to 12 and add `bounds.min`/`bounds.max` to mesh metadata, computed from the payload positions (zero bounds for empty meshes). No new API action.
- **Consequences**: 710 tests green; asset summaries now carry placement and framing information, and the console metadata readout shows it automatically. Thumbnail previews remain future work.

### ADR-097: Add play-mode frame and action controls to the console

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: `play_step` accepted actions, but the console always advanced one default-input frame, so play mode could not exercise gameplay controls.
- **Decision**: Add `play-frames` and `play-actions` inputs, validate a 1..10000 frame count and JSON action list, and send both to `play_step`; the API already repeats the last action and clears pressed edges. No backend or schema change.
- **Consequences**: 710 tests green and `app.js` passes `node --check`; play mode exercises real action scripts while preserving authored-scene restore. Thumbnail previews and camera panning remain future work.

### ADR-098: Add shift-drag camera panning to the viewport

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: Orbit and zoom covered rotation and distance, but inspecting off-center geometry still required orbiting around the scene target.
- **Decision**: Derive camera right/up basis vectors from yaw and pitch, and make shift-drag translate the orbit target in that plane with distance-scaled motion. No API or schema change.
- **Consequences**: 710 tests green and `viewer.js` passes `node --check`; viewport navigation now covers orbit, pan, zoom, reset and focus without touching the game camera. Thumbnail previews remain future work.

### ADR-099: Import glTF/GLB scenes as prefab-library entries

- **Date**: 2026-11-07
- **Status**: Accepted
- **Context**: The engine could load glTF 2.0/GLB, and projects could import `.obj`, `.png` and `.kprefab`, but a glTF scene could not enter the editor asset pipeline. Unity/Unreal-style projects need one-step scene-model import.
- **Decision**: Add `keystone.gltf_import` with `is_gltf_asset()` and `import_gltf_prefab()`: load the scene, register textures/materials/meshes as `gltf.<name>.texture.N`/`.material.N`/`.mesh.N` with replace-on-reimport, save the scene as `<prefabs>/<name>.kprefab`, and return the prefab. Project attachment skips glTF during normal asset import, creates `<project>/prefabs` when needed, and imports glTF/GLB files after regular assets so the game registry and editor library are ready. `load_project_game` and `--project` inherit the behavior.
- **Consequences**: 714 tests green; glTF/GLB models become insertable prefabs with stable sub-asset ids, and re-import refreshes their payloads. External glTF buffer/image dependency tracking and thumbnail previews remain future work.

### ADR-100: Scaffold a starter scene and prefab into new projects

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: New projects had the scene/prefab libraries and component hooks but no content, so `--serve --scene main` could not work until the user manually saved something.
- **Decision**: After writing the generated game, load it through an isolated importlib spec, build its scene, and save `scenes/main.kscene` plus `prefabs/cube.kprefab` with the game's `AssetRegistry` and `component_types`. Document the `--serve --scene main` path in the generated README.
- **Consequences**: 714 tests green; a fresh project opens with a working scene and reusable cube prefab. Sample art, richer starter scenes and thumbnail previews remain future work.

### ADR-101: Select scene nodes by clicking the viewport

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Selection required the hierarchy or inspector; the viewport was display-only, which is unlike Unity/Unreal-style editors.
- **Decision**: Compute world-space AABBs for visible mesh nodes on scene load, cast a camera ray from the click position through the camera basis and FOV, pick the nearest AABB hit, and dispatch the existing `select` editor action (or clear selection on empty space). Drags beyond four pixels and shift-pan gestures do not select. No API or schema change.
- **Consequences**: 714 tests green and both JS modules pass `node --check`; viewport clicks and hierarchy selection share one command path. Ray picking is AABB-level, so overlapping bounds may prefer the nearer box; triangle-accurate picking and thumbnails remain future work.

### ADR-102: Add bounded texture previews to editor asset metadata

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Asset metadata exposed counts and factors but no visual preview, so choosing a texture or textured material required opening the scene document or external files.
- **Decision**: Add an in-memory `png_bytes()` encoder, generate a nearest-neighbour thumbnail capped at 64px for each texture, encode it as a PNG data URI, expose it on texture metadata and on each material's `texture` summary, and show the selected material texture preview in the console. Bump the editor schema to 13.
- **Consequences**: 714 tests green and `app.js` passes `node --check`; previews stay bounded in size and the PNG writer reuses the same encoder. Triangle-accurate picking and richer material swatches remain future work.

### ADR-103: Add scene/prefab duplication to the library lifecycle

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Save/load/rename/delete existed, but copying a scene or prefab required saving under a new name or manual file work. Unity/Unreal-style asset libraries treat duplicate as a first-class operation.
- **Decision**: Add `duplicate(old, new)` to `PrefabLibrary` and `SceneLibrary`: validate names, require the source, reject same-name and destination collisions, copy the JSON with the internal `name` updated, and return the new entry. Expose `duplicate_prefab`/`duplicate_scene` and console buttons, and refresh the cached prefab under its new name. Bump the editor schema to 14.
- **Consequences**: 717 tests green; scene/prefab libraries now cover save, load, rename, duplicate and delete with cached-prefab consistency. Transform gizmos and prefab overrides remain future work.

### ADR-104: Publish ready-to-send examples for every editor action

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Field schemas told AI clients which keys existed but not how to assemble a valid request. Every action still required inference from docs or tests.
- **Decision**: Add `EDITOR_EXAMPLES` with one JSON payload per action, include it as `endpoints.editor.schema.examples` in `/api`, and test that the example keys exactly match `EDITOR_ACTIONS` and each payload's `action` matches its key.
- **Consequences**: 718 tests green; AI clients can copy a known-valid request shape directly from the discovery endpoint. Examples are documentation and must be updated whenever an action's required fields change. Transform gizmos and prefab overrides remain future work.

### ADR-105: Add camera/environment authoring with full-scene undo

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The editor could change nodes but not the scene camera, lights, atmosphere or render toggles; those settings required code or direct scene-file edits.
- **Decision**: Add `set_scene` with optional `camera` and `environment` mappings, strict validation (finite vectors, FOV/near/far ranges, non-negative fog, light/point-light constructors, boolean toggles, unknown-key rejection), and assign only after full validation. Expose `scene_settings` in `/api/editor`, add a console JSON editor, and extend `EditorHistory` snapshots from nodes-only to the full scene state so undo/redo restores camera and environment too. Bump the editor schema to 15.
- **Consequences**: 719 tests green; camera, lighting, atmosphere and render toggles are AI- and human-authorable with atomic failure and full-scene undo. Transform gizmos, prefab overrides and behavior systems remain future work.

### ADR-106: Add keyboard transform nudging for the selection

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Transforms required typing into numeric fields or dragging nodes in the viewport; there was no quick keyboard adjustment for placement.
- **Decision**: Add arrow-key X/Z nudges and PageUp/PageDown Y nudges for the selected node, 0.1 units normally and 1.0 with Shift, reusing the validated `transform` action and undo history. Ignore input/textarea/select/contenteditable targets and suppress browser scrolling. No API or schema change.
- **Consequences**: 719 tests green and `app.js` passes `node --check`; placement is keyboard-accessible while retaining one undo step per nudge. Transform gizmos remain future work.

### ADR-107: Add hierarchy and asset filters to the console

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Large scenes and registries produced long select lists, making the target node or mesh/material hard to find.
- **Decision**: Add case-insensitive hierarchy and asset filter inputs. Hierarchy matching covers id, name, layer, tags and component names while preserving indentation; asset matching covers id, kind and metadata. Filters update client-side without API calls.
- **Consequences**: 719 tests green and `app.js` passes `node --check`; navigation stays fast without changing the editor document contract. Transform gizmos and prefab overrides remain future work.

### ADR-108: Add non-destructive project validation for AI/CI

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Project failures surfaced only when a game was loaded or a scene/prefab was opened. AI and CI needed one command that checked assets, glTF imports and both libraries without mutating the project.
- **Decision**: Add `validate_project(context, game=None)`: build the game scene, copy game assets into an isolated registry, import manifest assets, import glTF scenes into a temporary prefab library, then report per-entry scene/prefab errors. Add `--project DIR --validate-project` as a standalone command, print a schema-1 JSON report and exit 1 on errors. Skip the normal project asset attachment on validation so no glTF prefabs are written.
- **Consequences**: 721 tests green; AI/CI can validate the full project authoring surface without side effects. Transform gizmos, prefab overrides and behavior systems remain future work.

### ADR-109: Add structured scene diffs for AI iteration

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: AI clients could save and load scenes but could not tell what had changed since the last save, forcing full-document comparisons or blind overwrites.
- **Decision**: Add `keystone.scene_diff.diff_scene_documents()`: deterministic node diffs keyed by id (name, parent, tags, layer, visibility, transform, mesh/material ids, components) plus one-level camera/environment/root section diffs. Expose `diff_scene` against a saved `.kscene`, keep the last diff on the editor document, add a console Diff scene button and bump the editor schema to 16.
- **Consequences**: 725 tests green; AI and human editors can inspect deltas without loading the saved scene or diffing full JSON. Three-way merges, transform gizmos and prefab overrides remain future work.

### ADR-110: Make library deletes recoverable through trash/restore

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Scene and prefab deletes unlinked files immediately, so an AI or human mistake was irreversible and no recovery path existed in the editor.
- **Decision**: Add `library_trash.py` and route library deletes into a `.trash` directory with unique file names. Add `trash()` and `restore(trash_name)` to both libraries, expose entries in `/api/editor`, add `restore_prefab`/`restore_scene` and console buttons, and keep cached prefabs synchronized. Bump the editor schema to 17.
- **Consequences**: 728 tests green; deletes are recoverable without overwriting live entries, and corrupt/legacy trash files remain inert. Transform gizmos, prefab overrides and behavior systems remain future work.

### ADR-111: Add a viewport translate gizmo with one-action drags

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Nodes could be selected and nudged, but direct viewport translation still required typing coordinates; Unity/Unreal-style authoring expects draggable axis handles.
- **Decision**: Draw an unlit X/Y/Z arrow gizmo at the selection's world position with camera-distance scaling. Hit-test the projected axis segments, begin an axis drag on pointer-down, and preview a world-space delta on the selected node and its descendants. Ctrl/Cmd snaps to 0.25 units. On release restore the preview and send one validated `transform` action whose local position is derived through the parent world inverse. Hide the gizmo in play mode. No REST or schema change.
- **Consequences**: 728 tests green, both JS modules pass `node --check`, and one drag equals one undo entry. The gizmo is translate-only and world-axis aligned; rotation/scale gizmos and local-space axes remain future work.

### ADR-112: Link prefab instances and add revert/apply actions

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Prefab insertion produced detached copies. Later prefab edits could not reach existing instances, and there was no way to discard instance overrides or push them back into the prefab.
- **Decision**: Add `PrefabLink(name, instance)` as editor-only node metadata. Inserting a single-root prefab always allocates a deterministic instance prefix and stamps the root link; multi-root prefabs stay unlinked. Expose `prefab_link` in the editor document, persist it in scene snapshot schema 3 (schemas 1-2 load without links), keep it through undo/redo, and add `revert_prefab` (replace the linked instance with a fresh template copy, preserving sibling order and one undo entry) and `apply_prefab` (capture the instance back into the prefab cache and `.kprefab` library with rollback on save failure). Prefab capture and instantiation strip links, so nested instances remain unsupported. Renaming a prefab updates existing links. Bump the editor schema to 18.
- **Consequences**: 731 tests green; prefab workflows are link-aware and reversible, and snapshots carry the metadata without changing the engine scene document. Multi-root instances, nested prefabs, per-property override tracking and automatic propagation of prefab edits to existing instances remain future work.

### ADR-113: Add local-axis rotate and scale gizmos

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The viewport could only translate; rotation and scale required typed inspector fields, unlike Unity/Unreal direct manipulation.
- **Decision**: Extend the gizmo framework with a mode switch. Translate keeps world-axis arrows; rotate draws three local-axis rings hit-tested against projected segments and previews an axis-angle rotation around the selection origin; scale draws local-axis box handles and previews a local-axis scale matrix. Ctrl/Cmd snaps translate to 0.25 units, rotation to 15 degrees and scale to 0.1; release sends one `transform` action with the composed local quaternion or scaled vector. Console Move/Rotate/Scale buttons and W/E/R select the mode; play mode hides all gizmos. No REST or schema change.
- **Consequences**: 731 tests green and both JS modules pass `node --check`; rotation and scale are local-axis only and each drag remains one undo entry. World-space rotation, multi-selection and numeric gizmo readouts remain future work.

### ADR-114: Toggle translate gizmos between world and local axes

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Translate handles were always world-axis, which makes placement awkward for rotated parents; Unity/Unreal editors switch between global and local handles.
- **Decision**: Add a `gizmoSpace` state to the viewer and a Space button plus X shortcut in the console. World mode keeps the fixed X/Y/Z arrows; local mode derives the arrow basis from the selected node's world matrix. Rotate and scale remain local-axis. Toggling cancels any active drag and re-renders. No REST or schema change.
- **Consequences**: 731 tests green and both JS modules pass `node --check`; translate now supports both spaces while each drag remains one action and one undo entry. World-space rotation, multi-selection and numeric gizmo readouts remain future work.

### ADR-115: Expose a prefab-instance inventory in the editor document

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Prefab instances carry editor-only links, but AI clients and the console had to scan every node to find them.
- **Decision**: Add a deterministic `prefab_instances` list (`id`, `name`, `instance`) to `editor_document`, derived from nodes with a `prefab_link`. Document it in schema 19 and the AI guide. No new action or persistence.
- **Consequences**: 731 tests green; linked roots are discoverable in one read, while the existing per-node `prefab_link` remains the source of truth. Nested and multi-root instances remain future work.

### ADR-116: Allow prefab reverts inside atomic batches

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: AI clients could batch scene edits, but recovering a prefab instance required a separate undo step, so recovery could not be composed atomically with other authoring.
- **Decision**: Add `revert_prefab` to `BATCH_ACTIONS`. The existing nested `_batch_depth` path applies it without a second history entry, and a failure still rolls the whole batch back. Bump the editor schema to 20.
- **Consequences**: 732 tests green; batch scripts can transform and recover instances under one undo entry. `apply_prefab` remains outside batches because it writes the prefab library; multi-root instances remain future work.

### ADR-117: Report prefab-link changes in scene diffs

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: `diff_scene` compared transforms, visibility, assets and components, but ignored editor-only prefab links, so AI clients could not see instance link changes.
- **Decision**: Add `prefab_link` to `NODE_FIELDS` and bump `SCENE_DIFF_SCHEMA_VERSION` to 2. Before/after values are link dictionaries or null.
- **Consequences**: 733 tests green; saved-scene comparisons now report link changes alongside other node fields. Nested and multi-root instance tracking remains future work.

### ADR-118: Support multi-root prefab instances as groups

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Only single-root prefabs received instance links, so multi-root prefab assets could be inserted but not reverted or applied as a unit.
- **Decision**: Link every inserted root with the same `PrefabLink`. Add `Prefab.from_nodes()` for multi-root capture and strip the source instance prefix from template IDs. Group helpers require all linked roots to share one parent and read their order from that parent. Revert removes the whole group, instantiates the prefab, and reinserts the new roots at the group's earliest sibling index. Apply captures the whole group as a multi-root prefab. Bump the editor schema to 21.
- **Consequences**: 735 tests green; multi-root insert, revert, apply and undo are covered, `prefab_instance_count` counts groups, and split groups fail with a clear 400 instead of silently replacing one root. Nested prefabs and per-property override tracking remain future work.

### ADR-119: Keep multi-root prefab groups atomic for delete and reparent

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: After multi-root support, deleting or reparenting one linked root could split a group, making later revert/apply fail.
- **Decision**: Make `delete_node` remove every root sharing the clicked link and return the group parent. Make `reparent_node` move every group root to the target and reject moves into the group itself. Split groups now fail with a clear 400.
- **Consequences**: 736 tests green; multi-root groups stay atomic through deletion, reparenting and undo. A future explicit unlink action can expose per-root detachment when needed.

### ADR-120: Support nested prefab instances with prefab schema 2

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Prefab capture and instantiation stripped every link, so nested instances were flattened and could not be composed, reverted or applied as nested prefabs.
- **Decision**: Prefab documents are schema 2 and persist each node's `prefab_link`; schema-1 documents load with flat links. Capture strips the captured roots' links and effective instance prefixes, preserves descendant links, normalizes each nested link relative to its immediate parent, and rejects root links, self-references and links outside their parent instance. Instantiation computes effective `outer.inner...` prefixes, rebases nested links and IDs, and allocates a deterministic `prefab` prefix when a nested template is instantiated without one. Bump the editor schema to 22.
- **Consequences**: 740 tests green; nested capture, instantiation, revert/apply, prefix rebasing and schema-1 migration are covered. Cross-prefab cycles, per-property overrides and automatic dependency validation remain future work; nested prefab assets should be saved alongside their dependencies.

### ADR-121: Track and resolve per-field prefab overrides

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Whole-instance revert/apply hid which fields diverged from the template and forced all-or-nothing resolution.
- **Decision**: Structurally map instance roots and children to prefab roots and children, stopping at nested prefab boundaries. Compare `name`, `visible`, `tags`, `layer`, transform position/rotation/scale, registry-resolved mesh/material ids and whole components. Expose `prefab_overrides` and `prefab_override_count` in `/api/editor`. Add `revert_prefab_override` and `apply_prefab_override` with `id` and `field`: revert restores one scene field through the undo history; apply clones the template, mutates one field, saves the library and swaps the cache only after success. Bump the editor schema to 23.
- **Consequences**: 744 tests green; field-level overrides are discoverable and resolvable. Component overrides are whole-component granularity, structural mismatches stop child mapping, nested applies update that prefab only because outer templates are snapshots, and apply is an asset write rather than a scene-undo operation.

### ADR-122: Deterministic component lifecycle hooks

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Authored components were inert data; editor play mode only advanced the game's own `update()` and provided no reusable component behavior loop.
- **Decision**: Add `keystone.lifecycle.ComponentRuntime`. Components opt in with `start(context)`, `update(context)` and/or `stop(context)` methods. Hooks receive a frozen `LifecycleContext(scene, node, component, dt, frame)`. Components run in scene DFS order and by component type; start happens once, update runs each fixed tick, stop runs in reverse start order, components without hooks are ignored, and components added after start begin on the next tick. Editor play snapshots the scene, starts the runtime before the first frame, updates it before each `game.update()`, and stops it before restoring the authored scene. Editor schema 24 advertises hooks in component schemas and includes the runtime active/frame/started/hooks summary in play state.
- **Consequences**: 750 tests green; authored behaviors run deterministically in editor play mode and games can opt into the same runtime without changing the five-operation contract. Hook priorities, per-hook error isolation, automatic windowed-engine wiring and multi-scene behavior remain future work.

### ADR-123: Additive scene groups with persisted metadata

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The editor edited one scene at a time; Unity/Unreal-style additive authoring needs named scene containers that can be loaded, saved and unloaded independently.
- **Decision**: Add `SceneGroup(name)` metadata on container nodes and persist it in scene snapshot schema 4; schema 1-3 documents load without groups. Add `add_scene` (load a `.kscene` through the library as a named child group, clone its roots with prefab links/components/nested groups, and rename only colliding node IDs), `unload_scene` (history-backed removal) and `save_scene_group` (write group children through a temporary Scene using the current camera/environment). Expose `scene_groups`/`scene_group_count` and node `scene_group` in `/api/editor`. Bump the editor schema to 25 and scene diff schema to 3.
- **Consequences**: 753 tests green; additive scene groups survive whole-scene save/load, save in place and unload with undo. Added scene camera/environment are ignored, saving uses the current editor settings, container transforms are not persisted, save-as is not exposed, and multi-selection remains future work.

### ADR-124: Selection sets and batch authoring

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The editor selected one node; Unity/Unreal-style authoring needs ordered selection sets and batch transform, visibility and delete operations.
- **Decision**: Keep `selected_id` as the primary node for backward compatibility and add an ordered `selected_ids` set. Add `select_many` with replace/add/remove/toggle modes, `transform_selection` (world position delta plus local rotation/scale deltas applied to top-level selected nodes only), `toggle_selection_visible` and `delete_selection` (deduplicated prefab groups), each scene edit using one undo entry. Expose `selected_ids`/`selection_count` and multi-select flags. Make the hierarchy multi-select, Ctrl/Cmd-click viewport selection toggle, and draw a centroid group-translate gizmo while rotate/scale stay single-selection. Bump the editor schema to 26.
- **Consequences**: 755 tests green; batch authoring, selection modes, parent/child deduplication, visibility toggles, delete/undo and console multi-select are covered. Group rotate/scale around a shared pivot, box selection and multi-node inspector fields remain future work.

### ADR-125: Group rotate and uniform scale around the selection centroid

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Multi-selection supported only translation, so rotating or scaling several nodes around a shared center required per-node edits.
- **Decision**: Extend `transform_selection` with `pivot`, `group_rotation` (world quaternion) and positive uniform `group_scale`. Group mode cannot mix the independent position/rotation/scale fields, applies to top-level selected nodes, converts new world positions back through the parent inverse, composes local rotations through the parent world rotation, and multiplies local scales uniformly. The multi-selection gizmo now renders world rings/scale handles at the centroid, previews the same `T(pivot) * T * T(-pivot)` transform across selected subtrees, and submits one action with undo. Bump the editor schema to 27.
- **Consequences**: 756 tests green; group rotation and uniform scale around the centroid preview and commit correctly for root selections, and parent/child selection deduplication is retained. Non-uniform parent transforms can make the local decomposition approximate, group scale is uniform rather than axis-local, and box selection/multi-node inspector editing remain future work.

### ADR-126: Viewport marquee box selection

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Viewport selection required individual clicks; multi-selection needed a marquee gesture without disrupting camera orbit and gizmo drags.
- **Decision**: Add an explicit box-select mode (`B` or the console button). In that mode, left-drag draws an overlay rectangle, projects each visible node's eight world-AABB corners, and selects nodes whose screen AABB intersects the marquee. No modifier replaces the selection, Shift adds, and Ctrl/Cmd toggles; hits are submitted through the existing `select_many` action, so highlighting and the batch centroid gizmo work unchanged. Gizmo handles keep pointer priority; pointercancel, mode changes and play-mode editing disable cancel the marquee. No API or schema change.
- **Consequences**: 756 tests green; marquee selection reuses the selection-set contract and static console/viewer coverage verifies the wiring. Hidden/meshless nodes and nodes with bounds crossing the camera plane are not box-selected; box mode suppresses orbit until toggled off, and multi-node inspector fields remain future work.

### ADR-127: Multi-node shared inspector editing

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The inspector edited only the primary node; multi-selection could not batch-edit shared name, visibility, tags, layer or absolute transforms.
- **Decision**: Add `set_selection_properties` (name/visible/tags/layer) and `set_selection_transform` (absolute local position/rotation/scale), each applying the same validated values to every ordered selected node under one undo entry. Expose `selection_summary` with per-field `shared`/`value` entries and a `mixed` list; the console shows mixed fields and routes Apply transform/Apply node properties through the batch actions when more than one node is selected. Bump the editor schema to 28.
- **Consequences**: 758 tests green; multi-node property/transform editing, shared/mixed summaries and undo are covered. Absolute transform edits intentionally collapse selected nodes to the same value, mixed fields show the primary inspector value until overwritten, and per-field mixed-value entry remains future work.

### ADR-128: Axis-local group scaling around the selection centroid

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Multi-selection scaling was uniform, so the X/Y/Z scale handles could not stretch a selection along one world axis.
- **Decision**: Let `group_scale` be either a positive scalar (uniform) or three positive X/Y/Z factors. Group scaling applies the factors to world offsets from `pivot`, multiplies local scale components by the same factors, and converts positions back through the parent inverse; group rotation still works alongside it. The multi-selection scale gizmo previews `T(pivot) * S(axis) * T(-pivot)` for the dragged world axis and submits one `transform_selection` action with the corresponding factor array and undo. Bump the editor schema to 29.
- **Consequences**: 758 tests green; axis-local and uniform group scaling, previews, invalid-factor rejection and undo are covered. Rotated or non-uniformly parented nodes can only approximate world-axis scaling under the local TRS model, and multi-node inspector/box-selection refinements remain future work.

### ADR-129: Scene-group save-as with source settings and container transforms

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Additive scene groups ignored source camera/environment, discarded container transforms on group save and could not be saved under a new name.
- **Decision**: Persist optional source camera/environment documents in `SceneGroup` metadata and scene snapshot schema 5. `add_scene` captures the source documents and copies the source root transform/visibility onto the container. `save_scene_group` restores source settings through `scene_from_dict`, writes the container transform as the saved root transform, and accepts an optional `name` for save-as; save-as writes first, then updates group name/container name under one undo entry. Editor schema 30 and the scene-group inventory expose the source settings and container roots.
- **Consequences**: 760 tests green; source settings, container transforms, save-as, undo and cross-session reload are covered. Undo restores save-as metadata but leaves the newly written scene file as an asset side effect; legacy groups without stored settings fall back to current editor settings.

### ADR-130: Box selection proxies and near-plane clipping

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Marquee selection ignored hidden and meshless nodes and dropped AABBs whose corners crossed the camera near plane.
- **Decision**: Keep click-picking on visible mesh bounds, but build separate box-selection bounds for every mesh node regardless of visibility and world-position proxies for meshless/hidden nodes. Clip each world AABB's six faces against the camera near plane in view space, project the clipped polygon vertices, and marquee-test the resulting screen AABB; include the node if the camera lies inside its bounds. Proxies use an 8px screen tolerance. No API or schema change.
- **Consequences**: 760 tests green; hidden/meshless nodes and near-plane-crossing bounds are selectable, with static viewer coverage. Proxies can produce false positives for coincident empty nodes, click-picking remains visible-mesh-only, and box selection intentionally has no occlusion test.

### ADR-131: Named multi-step editor transaction history

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Undo/redo moved one step at a time and `/api/editor` exposed only stack depths, so an AI client could not see which authoring actions were undoable or roll back a named sequence in one request.
- **Decision**: Store a label with every `EditorHistory` entry. `apply(..., label=...)` records the action plus its `id`/`name` target, and atomic batches record one `batch N actions` entry. `undo` and `redo` accept a 1-100 `steps` count, return the number applied, preserve the remaining redo entries during multi-redo, and `describe()` exposes counts, the limit and newest-first `undo_stack`/`redo_stack` labels. The server validates step counts, derives labels from the action payload, and bumps the editor schema to 31. The console adds a History steps input and an undo/redo label readout.
- **Consequences**: 761 tests green; multi-step undo/redo, newest-first labels, batch labels, redo preservation and invalid-step rejection are covered. History labels are in-memory only (loading a scene or starting play clears them), and selection changes are intentionally not history entries.

### ADR-132: Real-time play mode with pause and resume

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The editor advanced play only when Step was pressed and had no paused state, so it could not behave like a Unity/Unreal game view.
- **Decision**: Add `play_pause` and `play_resume` editor actions, a `paused` flag in the play document, and editor schema 32. Pause/resume require an active play session and remain valid while paused. Step still advances the fixed frame count and keeps the paused flag. The console Play button starts a guarded real-time loop that batches elapsed frames into `play_step` requests at the fixed step, refreshes the scene, and stops on Pause, Stop, or an error; Pause/Resume buttons and a paused play-state label expose the loop, and Step pauses a running loop before advancing.
- **Consequences**: 762 tests green; pause/resume validation, paused stepping, edit blocking and stop restoration are covered. Browser refresh cannot pause the loop, labels remain in-memory, and the loop advances at wall-clock rate with a 0.25s catch-up cap, so deterministic verification still uses `--simulate` or explicit play_step calls.

### ADR-133: Isolated prefab edit mode

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Prefabs could only be changed through an inserted instance, so editing a template required scattering scene objects and could not isolate the authored scene or its undo history.
- **Decision**: Add `edit_prefab`, `save_prefab_edit` and `close_prefab_edit` with editor schema 33. `edit_prefab` instantiates the template into a fresh scene with copied camera/environment settings, keeps the authored scene, selection and history aside, and marks edits dirty. `save_prefab_edit` captures the isolated root group through the existing multi-root prefab path and writes the library; `close_prefab_edit` optionally saves and restores the authored scene, selection and history. While editing, play, scene-library and prefab-library mutation actions are blocked; nested prefabs may be inserted but not reverted/applied. The editor document exposes `prefab_edit` with name, roots, root count and dirty state, and the console adds Edit, Save, Save & close and Discard & close controls.
- **Consequences**: 763 tests green; open/edit/save/discard, history isolation, blocked actions, camera copying, cross-session reload and missing-mode errors are covered. Prefab edits do not auto-refresh existing scene instances until revert/apply, asset writes are not scene-undoable, and nested prefab edit-in-place remains future work.

### ADR-134: Scene/Game viewport modes

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The WebGL viewport always used the free editor camera, so play mode never cut to the scene camera and there was no Unity/Unreal-style Scene view versus Game view separation.
- **Decision**: Track `viewMode` in `SceneViewer` (`scene` or `game`). Switching to Game view stores the editor camera, derives a camera state from the live scene yaw/pitch/position, follows the scene camera on every scene reload, and suppresses pointer navigation, click selection, box selection, rim highlights and gizmos. Switching back restores the editor camera. The console adds a View: Scene/Game toggle, Play auto-switches to Game view and Stop returns to Scene view, and Reset view re-derives the game camera. No API or schema change.
- **Consequences**: 763 tests green; static viewer/console coverage confirms the mode, camera derivation and auto-switch wiring. Game view is still the WebGL inspection approximation rather than the authoritative OpenGL render, exposes the single scene camera, and offers no runtime input capture or resolution controls.

### ADR-135: Refresh authored prefab instances from the edited template

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Saving an isolated prefab edit left existing authored instances stale until each one was reverted or applied by hand.
- **Decision**: Add `refresh_prefab_instances` with a `name` and a boolean `keep_overrides` (default false). It replaces top-level authored instance groups of that prefab with the current template in one undo entry, skips nested or split groups, and when `keep_overrides` is true skips groups with field overrides. The action reports `refreshed`, `skipped_overrides`, `skipped_nested`, `skipped_invalid` and `total` counts, is blocked during prefab edit mode and play, and the console adds a Refresh instances button. Bump the editor schema to 34.
- **Consequences**: 764 tests green; force refresh, override-preserving skip, undo, missing-prefab and prefab-edit blocking are covered. Nested instances inside a refreshed group come from the template, overridden groups need explicit revert/apply resolution, and template writes remain asset side effects rather than scene-undo entries.

### ADR-136: Scene-view grid and persistent snap toggle

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The Scene view had no ground reference grid, and snapping required holding Ctrl/Cmd for every drag, which slowed precise authoring.
- **Decision**: Build minor/major grid lines and colored X/Z axes in the WebGL viewer and render them with the existing line shader only in Scene view, behind depth testing so geometry occludes the grid. Add Grid and Snap console toggles with G/S shortcuts. Snap now activates when the toggle is on or Ctrl/Cmd is held, and all translate/rotate/scale rounding routes through one `snapActive` predicate. No API or schema change.
- **Consequences**: 764 tests green; static viewer/console coverage verifies grid geometry, rendering, toggles and the snap predicate. Grid spacing and snap increments remain fixed, the grid is presentation-only and absent from Game view, and game-view camera controls stay disabled.

### ADR-137: Save a multi-selection as a multi-root prefab

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The editor could insert, revert and apply multi-root prefabs, but `save_prefab` only captured one node, so a multi-selection could not become a template.
- **Decision**: Accept an ordered `ids` list on `save_prefab`. Deduplicate ids in selection order, drop nodes whose selected ancestor already covers them, require the remaining top-level roots to share a parent, and capture them through `Prefab.from_nodes`. Single `id` behavior is unchanged. The console sends the whole selection automatically when more than one node is selected, and the editor schema reaches 35.
- **Consequences**: 765 tests green; multi-root save, library reload, duplicate-id dedupe, descendant folding, mixed-parent rejection and missing-id errors are covered. Captured roots must share a parent, asset writes remain outside scene undo, and nested prefab links are preserved by the existing capture path.

### ADR-138: Perspective and orthographic view presets

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The Scene view was perspective-only, so axis-aligned top/front/side authoring common in Unity and Unreal was unavailable.
- **Decision**: Track a Scene-view projection mode and preset in `SceneViewer`. A projection button cycles Persp, Top, Front and Side (O shortcut). Orthographic presets reuse the editor camera state, orient yaw/pitch for the axis, and use a standard orthographic matrix sized by the camera distance; wheel zoom changes the orthographic height. Game view remains perspective, and grid, picking, box selection and gizmos continue through the same view-projection path. No API or schema change.
- **Consequences**: 765 tests green; static viewer/console coverage verifies the projection matrix, presets, button and shortcut wiring. Presets snap the camera to world axes without an up-axis switch, orthographic size is tied to the orbit distance, and no separate per-viewport camera state is stored.

### ADR-139: In-console prefab override panel

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The API reported per-field prefab overrides, but the console hid them, so resolving a divergence still required hand-written API calls.
- **Decision**: Render `prefab_overrides` in the console as instance groups with errors, per-node/field rows showing template and instance values, and Revert/Apply buttons that call the existing `revert_prefab_override` and `apply_prefab_override` actions. Build the DOM with `textContent` and `createElement`, refresh the scene after each action, and keep the existing busy/run guard. No API or schema change.
- **Consequences**: 765 tests green; static console coverage verifies the panel and both actions. Revert remains scene-undoable, Apply remains an asset write, and large component values wrap instead of expanding the panel width.

### ADR-140: Structured camera, environment and render-toggle inspector

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Camera and lighting authoring required hand-editing a raw JSON textarea, which was slow and error-prone for people and AI clients.
- **Decision**: Add labeled camera position/yaw/pitch/fov controls, environment light direction/color/intensity, ambient, fog density, and shadows/color/post/bloom/sprites/culling toggles. Fill them from `scene_settings` on every editor refresh, submit only the edited camera or environment fields through the existing validated `set_scene` action, and keep the JSON textarea as an advanced fallback. No API or schema change.
- **Consequences**: 765 tests green; static console coverage verifies the controls, fill path, readers and both apply actions. Near/far, background/sky and point-light fields stay in advanced JSON, toggle state follows the editor document after undo, and partial environment payloads preserve untouched engine fields.

### ADR-141: Live play snapshot and status inspection

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Play mode exposed frames and component lifecycle but not the game's own snapshot or status, so inspecting runtime state required a separate simulation.
- **Decision**: Add `status` and `snapshot` to the play document while play is active, with `status_error` and `snapshot_error` when a game hook fails. Snapshots are JSON-checked before exposure; stopped play returns both as null. The console renders the play document as JSON under a live snapshot panel. Bump the editor schema to 36.
- **Consequences**: 767 tests green; active/stopped shapes, JSON snapshots and failing hooks are covered. Snapshot calls run under the editor lock on each editor document refresh, game hooks remain foreign code, and non-JSON snapshots surface as errors rather than breaking the API.

### ADR-142: Deterministic project export bundles

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Projects could be created and opened, but shipping a game still required manual file copying and no build artifact recorded what was packaged.
- **Decision**: Add `--export DIR` for `--project`. Export loads and validates the project game, assets, scenes and prefabs, then copies runtime project files while excluding caches, tests, docs and a local engine source tree. It vendors the installed `keystone` package under `vendor/keystone`, writes `run.py`, `requirements.txt` and `EXPORT.md`, and finishes with a schema-1 `BUILD.json` containing sorted relative paths, sizes and SHA-256 hashes plus scene/prefab/file totals. A non-empty destination is refused unless `--force` is passed; the destination may sit inside the project because its subtree is excluded from the copy.
- **Consequences**: 771 tests green; bundle structure, hashes, launcher execution, force behavior, CLI output, validation failures and development-file exclusion are covered. The bundle still needs the pinned runtime dependencies, game modules with same-named imports can share `sys.modules` during validation, and export is a copy operation rather than a standalone executable build.

### ADR-143: Inline animation clip preview and scrubber

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The engine had deterministic clips, sampling and pose application, but the editor could not preview an authored clip, so animation remained a code-only feature.
- **Decision**: Add `preview_animation` with an inline schema-1 clip document and a non-negative preview time. The action parses through `AnimationClip.from_dict`, samples the pose, applies it with `apply_pose` in one undo entry, and exposes `animation_preview` with name, time, updated node ids and track count. The console adds a clip JSON editor, preview time, Preview animation and Sample selected node actions. Bump the editor schema to 37.
- **Consequences**: 772 tests green; pose application, undo, invalid time/clip rejection, play-mode blocking and sample generation are covered. Clips are inline and non-persistent for now, unknown node ids are ignored by `apply_pose`, and previews overwrite scene transforms until undo or another preview.

### ADR-144: File-backed animation clip library

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Animation preview accepted only inline clip JSON, so authored clips could not be saved, listed, or reused between editor sessions.
- **Decision**: Add `AnimationLibrary` over `.kanim` documents in a project `animations/` directory, with save/load/delete/restore/trash and stable entries. Add `--animation-dir`, default it to `DIR/animations` for projects, and expose the inventory in `/api/editor`. Add `save_animation`, `delete_animation` and `restore_animation`; `preview_animation` now accepts a library `name` or inline `clip` and reports its source. The console adds a clip-name field, datalist, save/delete/restore controls and preview-by-name. Bump the editor schema to 38.
- **Consequences**: 775 tests green; library round trips, cross-session reload, preview by name, delete/restore, missing-library errors and ambiguous preview payloads are covered. Clip names are portable file stems, save is an asset write rather than scene undo, and there is no rename/duplicate or timeline keyframe editor yet.

### ADR-145: Workspace layout persistence

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The browser editor forgot its Scene camera, view mode, projection, grid and snap settings on every reload, unlike Unity/Unreal workspaces.
- **Decision**: Store a schema-free layout snapshot in browser `localStorage` under a per-game key. Snapshots contain the editor camera target/distance/yaw/pitch, Scene/Game mode, projection preset, grid and snap. Camera drags, wheel zoom, reset/focus and the viewport toggles schedule a debounced save; the console restores the layout after the first scene and editor load, and a Reset layout button clears the record and restores defaults. Storage failures are ignored and malformed records fall back to defaults. No API or schema change.
- **Consequences**: 775 tests green; static viewer/console coverage verifies snapshots, restoration, debouncing and reset wiring. Layout is per browser and game name, Game view still re-derives its camera from the live scene, and Reset layout is local rather than a server operation.

### ADR-146: File-backed material library and editor

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Materials are core PBR assets, but the editor could only assign materials created in game code; it could not author, save or reuse material assets.
- **Decision**: Add `MaterialLibrary` over `.kmaterial` JSON documents with save/load/entries/register-all and texture-id resolution. Add `--material-dir`, default it to `DIR/materials`, and expose the inventory in `/api/editor`. Register saved materials as `material.<name>` after the game scene builds but before scene/prefab libraries load. Add `save_material` (writes and registers) and `assign_material` (applies or clears a node material under one undo entry). The console edits color, metallic, roughness, emissive, specular, shininess, checker and texture id and can save, assign or clear. Bump the editor schema to 39.
- **Consequences**: 778 tests green; library round trips, texture resolution, registry registration, assignment/undo, cross-session reload, missing-library errors and missing-material errors are covered. Delete/restore and material graphs remain future work, saving is an asset write rather than scene undo, and material registration depends on the game exposing an AssetRegistry.

### ADR-147: Scene-view pivot icons for meshless nodes

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Meshless nodes (empties, group containers and other scene markers) were selectable through box proxies but invisible in the Scene view, making them hard to find and author.
- **Decision**: Draw a small amber three-axis pivot cross at every meshless node's world position using the existing gizmo line shader and the `boxProxies` positions. Selected pivots tint green, the icon scales with camera distance through `gizmoScale`, and the pass is skipped in Game view. No API or schema change.
- **Consequences**: 778 tests green; static viewer coverage verifies the pivot geometry and render pass. Icons are scene-view presentation only, depth-tested against geometry, and do not replace click selection or box-proxy hit testing.

### ADR-148: Draggable hierarchy tree

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The hierarchy was a flat multi-select list; reparenting required the separate parent dropdown and Reparent button, unlike Unity/Unreal tree drag-and-drop.
- **Decision**: Replace the hierarchy `<select>` with a role-tree list of draggable rows showing indentation, prefab badges and selection state. Clicking selects, Ctrl/Cmd-click toggles, dragging a row onto another node calls `reparent_node` with that node as parent, and dropping on empty hierarchy space reparents to the scene root. Drag-over rows and the tree background get dashed feedback. The server remains authoritative for self/descendant/prefab-group validation. No API or schema change.
- **Consequences**: 778 tests green; static coverage verifies tree semantics, draggable rows, drag/drop wiring and reparent routing. Drag/drop is not covered by a real-browser integration test, filtered views only show matching rows, and multi-select drag moves only the dragged node while prefab groups still move atomically through the server.

### ADR-149: Material delete and restore lifecycle

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Saved materials could be created and assigned but never removed, so the material library grew without a lifecycle.
- **Decision**: Add `MaterialLibrary.delete/trash/restore` using the shared recoverable trash helper. Add `delete_material` and `restore_material` actions. Deletion is refused while any node in the current scene references the registered material object; otherwise the file moves to `.trash`, the registry record is removed, and a later restore re-registers `material.<name>`. The console adds Delete material and Restore material controls. Bump the editor schema to 40.
- **Consequences**: 779 tests green; library delete/restore, in-use protection, registry removal/re-registration, inventory/trash exposure and restore are covered. Deleting a material still referenced by an unsaved or unloaded scene is the user's responsibility, and scene/prefab asset writes remain outside scene undo.

### ADR-150: Animation timeline scrubber

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Animation preview accepted only a typed time value, with no duration feedback or visual timeline for scrubbing.
- **Decision**: Add a range scrubber to the animation panel. Its duration comes from the selected library entry when available, otherwise from the maximum key time in the inline clip JSON, with a 0.01s floor and a safe 1s fallback for malformed input. Scrubbing mirrors the time field; releasing the scrubber previews once through `preview_animation`. The time field also clamps the scrubber. No API or schema change.
- **Consequences**: 779 tests green; static coverage verifies duration derivation and scrub/time wiring. Scrubbing records one preview undo entry per release, invalid inline JSON only affects duration estimation, and playback/loop controls remain future work.

### ADR-151: Real-time animation preview playback

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The timeline could scrub one pose at a time but could not play a clip continuously, so animation review required repeated manual releases.
- **Decision**: Add a `record` flag to `preview_animation` (default true); record-free frames apply the sampled pose without history. The console adds a Play/Pause button that records one initial frame, then drives wall-clock preview frames through direct API calls at roughly 30 fps, wrapping at the clip duration, capping elapsed catch-up, guarding one in-flight frame, and stopping on errors or any editor action. Bump the editor schema to 41.
- **Consequences**: 779 tests green; record-free history behavior, playback wiring, schema examples and duration/scrub integration are covered. Playback leaves the final pose in the scene until Undo, does not persist or loop-event, and the browser loop is not covered by a real-browser timing test.

### ADR-152: Collapsible hierarchy tree

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The draggable hierarchy rendered every node, so large scenes became a long list with no way to fold subtrees.
- **Decision**: Keep a client-side set of collapsed node ids. Rows with children get a toggle that stops propagation, flips the set, and re-renders; descendants of collapsed nodes are hidden unless a hierarchy filter is active, and a selection change expands the selected node's ancestors. No API or schema change.
- **Consequences**: 779 tests green; static coverage verifies collapse state, ancestor checks, toggle markup and selection reveal. Collapse state is not persisted across reloads, filtered views deliberately ignore folding, and drag/drop still targets visible rows.

### ADR-153: AI-readable scene validation report

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: AI and human authors could save scenes with unregistered assets, dangling prefab links or duplicate names without an explicit preflight report.
- **Decision**: Add `validate_scene`, returning a schema-1 report with `ok`, error/warning counts, node count and structured issues (`severity`, `node_id`, `field`, `message`). Check unregistered mesh/material references, dangling prefab links, blank names, duplicate names and empty scene groups; warn when the game exposes no AssetRegistry. The action does not mutate history, resets on the next editor action, and the console adds Validate scene with a compact count readout. Bump the editor schema to 42.
- **Consequences**: 780 tests green; valid, missing-material, dangling-link, duplicate-name and reset cases are covered. Validation uses registry identity and current prefab cache, reports no geometry/topology or performance issues, and does not block saving on errors.

### ADR-154: Editable snap increments

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Snap rounding was hard-coded to 0.25 units, 15 degrees and 0.1 scale, so authors could not match a project grid or angle convention.
- **Decision**: Store translate/rotate/scale snap increments on `SceneViewer`, validate them as finite positive numbers, and route translate, rotate and scale rounding through those values. The console adds Snap move/rotate/scale number inputs, persists increments in the workspace layout snapshot, restores validated values, and resets defaults (0.25, 15, 0.1) with Reset layout. No API or schema change.
- **Consequences**: 780 tests green; static viewer/console coverage verifies editable increments, layout persistence and reset wiring. Extreme increments are allowed, snapping remains opt-in through the toggle or Ctrl/Cmd, and the nudge shortcuts keep their fixed 0.1/1.0 steps.

### ADR-155: Project-relative asset import from the editor

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The editor could assign registry assets but could not import new mesh, texture or prefab files, so authors had to edit `keystone.json` and restart the server.
- **Decision**: Add `import_asset` with a project-relative path. Require a `--project` directory, resolve and contain the path, accept only `.obj`, `.png` and `.kprefab`, append new paths to the manifest atomically, register `project:<path>` with replace semantics, and restore the previous manifest if registration fails. Re-importing a listed path refreshes its registry record without duplicating the manifest entry. glTF/GLB and other formats fail with guidance toward the CLI manifest pipeline. Expose `imported_asset` and `workspace.project_dir`; add a console path input, Import asset button and readout. Bump the editor schema to 43.
- **Consequences**: Targeted project/web tests and the full suite cover new, duplicate, traversal, missing, unsupported, glTF and no-project cases plus manifest rollback. Editor import is synchronous under the editor lock and does not hot-reload changed files outside an explicit import; glTF/GLB still requires a restart.

### ADR-156: Asset hot reload with scene and history rebinding

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: File-backed assets were loaded at import or startup, so re-exported `.obj`, `.png` or `.kprefab` files left stale payloads in the scene, and `AssetRegistry.refresh()` had no editor surface or structured report.
- **Decision**: Add `reload_assets`, which snapshots record ids before calling `AssetRegistry.refresh()`, maps changed old payload identities to new payloads, and rebinds scene node mesh/material references, inline material textures and every undo/redo snapshot. Failure and missing files keep the last-good payloads. Return a schema-1 `asset_reload` report with checked/reloaded/unchanged/failed/missing lists plus `rebound` and `history_rebound` counts; expose it in the editor document and add a console Reload assets button. Bump the editor schema to 44.
- **Consequences**: Targeted tests cover changed geometry, failed and missing files, history rebinding and a missing registry. Prefab record payloads reload in the registry but existing instances are not regenerated, external texture references inside unchanged prefab records are not rewritten, and the action is synchronous under the editor lock.

### ADR-157: Editor glTF/GLB scene import

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The CLI imported glTF/GLB scenes into prefab libraries, but the editor rejected those formats, so authors had to edit `keystone.json` and restart to bring in a 3D scene.
- **Decision**: Add `import_gltf` with a project-relative `.gltf`/`.glb` path and optional prefab name. Require a project directory and prefab library, validate the source and name before writing, append new sources to the manifest atomically, import through `import_gltf_prefab`, and report the generated prefab, derived `gltf.<name>.*` assets, duplicate/replaced state and manifest count. On failure roll back the manifest and remove newly added registry assets; pop any stale in-memory prefab cache entry. The console routes `.gltf`/`.glb` paths from the existing Import asset control. Bump the editor schema to 45.
- **Consequences**: Project and web tests cover import, reimport, insertion, bad suffix, traversal, missing file, missing project/library and manifest rollback. Reimported prefabs overwrite the library entry with an atomic write; overwritten derived assets are not restored if a partial import fails after registration, and external glTF buffers resolve relative to the source file.

### ADR-158: Project startup scene

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Opening a project still required remembering `--scene`, and no manifest field recorded which saved scene a game should start with.
- **Decision**: Bump the project manifest to schema 2 with an optional `startup_scene`, while accepting schema-1 manifests. `create_project` records `main`; `--project` opens the startup scene for scene-aware commands when `--scene` is absent, but `--describe`, `--validate-project` and `--export` never load it. Add `set_startup_scene` (name or null), require a project and scene library, validate that the saved scene exists, and write the manifest atomically. Expose top-level `startup_scene` plus console Set startup/Clear startup controls. Bump the editor schema to 46.
- **Consequences**: Project tests cover schema-1 compatibility, name validation, persistence and CLI defaults; web tests cover setting, clearing, missing scenes, invalid names, no project and no scene library. Scene names are limited to the library alphabet, and the console updates its document but does not automatically reload the scene after the change.

### ADR-159: Scene dirty tracking and revert

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The console could save and load scenes but never showed whether the live scene differed from its saved file, and there was no way to discard local edits.
- **Decision**: Track `saved_scene` and `scene_dirty` in `GameSession`. Mark scene-editing actions dirty, leave selects, play, validation, library-only actions and asset import/reload neutral, and clear the flag on save/load/revert. Add `revert_scene`, which reloads `saved_scene` (or `startup_scene` as a fallback), clears history and selection, and reports `name`, `node_count` and `cleared_history`. Update `saved_scene` on save/load/rename, clear it when the saved scene is deleted, and block revert during prefab edit/play. Expose top-level `saved_scene`, `scene_dirty` and `revert` document fields plus console Saved/Unsaved readout and Revert button. Bump the editor schema to 47.
- **Consequences**: Web tests cover dirty transitions, play neutrality, save/load, rename/delete interactions, revert, missing saved scenes and prefab-edit blocking. Undo after a revert cannot restore the discarded scene because history is cleared, and undo back to the saved state still reports dirty.

### ADR-160: Project asset inventory and forget-from-project

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Assets could be imported and reloaded but never removed from `keystone.json` or the registry, so discarded experiments accumulated and the editor had no manifest inventory.
- **Decision**: Expose `project_assets` in the editor document and add `forget_asset` for project-relative `.obj`, `.png` and `.kprefab` paths. Before writing, block when any scene node mesh/material, material texture, registry dependency or cached prefab references the asset. Then remove the path from the manifest atomically, unregister the file-backed record and keep the source file for re-import. Reject glTF/GLB with guidance and unsupported formats. Add a console Forget asset control and project-path suggestions. Bump the editor schema to 48.
- **Consequences**: Project tests cover manifest/registry removal, file retention, re-import, unsupported formats and rollback; web tests cover inventory, forgetting, node and prefab protection, glTF guidance, traversal and no-project errors. Saved scene files and prefab-library files that are not currently loaded are not scanned, so forgetting may still break those references.

### ADR-161: Editor project builds

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The validated project export existed only as a CLI command, so the console could edit and preview a project but could not produce a runnable build.
- **Decision**: Add `build_project` with a project-relative target (default `build`) and `force`. Resolve the target inside the project, run the existing validated export pipeline, and return only build metadata (`schema`, relative `target`, `BUILD.json` path, file/byte summary). Non-empty targets fail with force guidance; traversal, absolute paths, root targets and validation failures return 400. Add target/force console controls and a build readout. Bump the editor schema to 49.
- **Consequences**: Web tests cover a first build, BUILD.json/run.py creation, non-empty refusal, forced rebuild, traversal/absolute targets and missing project context. Builds are synchronous under the editor lock and can take seconds while the engine and project files are copied; the in-memory editor scene is not exported, only on-disk project files.

### ADR-162: Asset usage reports across live and saved content

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Forgetting an asset only checked the live scene, registry dependencies and cached prefabs; authors and AI clients could not ask where an asset was used before removing or replacing it, and saved scenes or prefab files could keep dangling references.
- **Decision**: Add `asset_usages` with exactly one of an exact asset id or a project-relative path. Return structured references from scene nodes (mesh/material/texture), registry dependencies/textures, in-memory and saved prefabs, saved scenes, plus project-manifest membership, registered/kind, reference count and `found`. Reuse the same report in `forget_asset`, which now blocks saved scene and prefab file references. Add a console Find usages button and readout. Bump the editor schema to 50.
- **Consequences**: Web tests cover live nodes, saved scenes, prefabs, project-path lookup, unknown ids, mutual-exclusion errors, traversal errors and saved-reference forget blocking. Saved-content scans load library entries on each request, so very large libraries make the action slower; unreadable entries are skipped rather than failing the report.

### ADR-163: Registry-backed material texture picker

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The material panel accepted a free-text texture id, so imported texture assets had to be typed manually and there was no visual confirmation of the chosen texture.
- **Decision**: Replace the texture id input with a select populated from registry texture assets, independent of the asset text filter. Preserve unregistered texture ids as a "missing" option, show a thumbnail from the asset preview metadata, and update the preview on selection changes. No API or schema change.
- **Consequences**: Static console tests cover the select, preview image, re-render wiring and missing-id fallback. The picker only lists registered textures; a missing id is preserved but saving it still fails through the existing material decoder until the texture is imported again.

### ADR-164: Deterministic animation state machines

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The engine had deterministic clips, crossfades, timed events and an animation controller, but no state machine, so games and AI clients had to reimplement state, parameter and trigger handling.
- **Decision**: Add `AnimationState`, `AnimationTransition` and `AnimationStateMachine` with named clips, loop/speed settings, parameter conditions (`greater`, `less`, `equal`, `not_equal`, `trigger`), declaration-order transitions, trigger consumption on entry, crossfade durations, clip events, a schema-1 JSON round trip and a report. States and transitions validate shapes, names, references, operators and finite values; the machine owns one `AnimationController`. Export the types from the public `keystone` package.
- **Consequences**: New tests cover parameter transitions, state speed/loop settings, trigger consumption, timed events, crossfades, serialization, reports and validation. The machine is synchronous and core-only; editor state-machine authoring and file libraries are not included yet, and multiple states sharing a clip name share one controller clip.

### ADR-165: File-backed state machines and editor preview

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The deterministic state machine core existed, but authors and AI clients could only use it from code; there was no library, console panel or scene preview.
- **Decision**: Add a `.kstate` `StateMachineLibrary` in the animation directory with atomic save, load summaries, recoverable delete and restore. Add `save_state_machine`, `delete_state_machine`, `restore_state_machine` and `preview_state_machine`. Preview loads a machine by name, applies a `parameters` object and `triggers` list, advances `frames` by a positive `step`, applies the final pose to the scene, and reports current state, parameters, events, updated nodes, record flag and the machine report. Add a console JSON authoring panel with save/preview/delete/restore controls and a library datalist. Bump the editor schema to 51.
- **Consequences**: Library and web tests cover save/load/delete/restore, preview transitions, pose application, record-free previews, malformed documents, missing names and missing libraries. Each preview starts from the saved machine state, so parameter changes and trigger consumption do not persist across requests; editing an existing machine still requires pasting its JSON because no load-to-editor action is included.

### ADR-166: Load state machines into the editor

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Saved `.kstate` machines could be previewed but not loaded back into the console JSON panel, so editing one required opening its file outside the editor.
- **Decision**: Add `load_state_machine`, which loads a saved machine and returns `state_machine_document` (`name`, `machine`) in the editor document. The console adds a Load state machine button that fills the name field and JSON textarea from the response. Reset the loaded document on every action and bump the editor schema to 52.
- **Consequences**: Web and static tests cover loading, missing names, missing libraries and textarea wiring. The action reads the file through the validated state machine parser, but the returned document is transient and is not persisted until Save is pressed.

### ADR-167: Shared asset assignment for multi-selection

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: `assign_asset` edited one node, so a multi-selection could not share or replace a mesh/material in one operation.
- **Decision**: Add `assign_asset_selection`, which resolves every selected node under the editor lock and runs the existing `assign_assets` validation for each node inside one history entry. The console adds an Assign to selection button that sends only non-empty mesh/material fields; single-node clearing stays on `assign_asset`. Bump the editor schema to 53.
- **Consequences**: Web tests cover two-node assignment, one-step undo, empty selection and invalid asset errors. Nested selections receive the assignment on every selected node, and the console cannot clear both fields across a selection.

### ADR-168: Copy/paste selection

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Multi-selection could transform and delete nodes but not copy or paste them; duplicate handled only one node at a time.
- **Decision**: Add `copy_selection`, which captures the top-level selected nodes as a detached clipboard `Prefab` (folding nested selections and requiring a shared parent), and `paste_nodes`, which instantiates fresh IDs under the selected node or an explicit `parent` in one undo entry. Expose a `clipboard` report (`count`, `names`) and console Copy/Paste buttons. Bump the editor schema to 54.
- **Consequences**: Web tests cover two-node copy/paste, fresh IDs, shared mesh values, one-step undo, parent paste and empty selection/clipboard errors. The clipboard holds payload references for the session, persists across scene edits, and is not written to disk.

### ADR-169: Library animation keyframe authoring

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Clips could be previewed, sampled, scrubbed and saved, but the editor could not add or remove keyframes, so animation authoring stopped at external JSON.
- **Decision**: Add `set_animation_key`/`remove_animation_key` for library `.kanim` clips. They target the selected node and one position/rotation/scale channel at a non-negative time; values default to the node's current transform. Set replaces a key within `1e-6` or inserts it sorted, remove drops the key and empty tracks, and both save the clip atomically and return an `animation_key` report. Add console channel selector and Set key/Remove key controls. Bump the editor schema to 55.
- **Consequences**: Web tests cover insert/replace/sorted times, current-transform defaults, explicit values, preview, removal, empty-track cleanup and error cases. Key edits write library assets and are not scene-undoable; the browser must preview separately to see the authored pose.

### ADR-170: Layer visibility toggles

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Scenes with many layers could not hide unrelated nodes, and there was no AI-readable layer inventory or visibility state.
- **Decision**: Add a `layers` inventory (`name`, `count`) and session-only `hidden_layers` to the editor document, plus `set_layer_visible`. Hidden layers remain in the scene document but the viewer filters them from scene-view rendering, picking, marquee bounds and pivots; game view ignores the filter. The console renders checkbox toggles. Bump the editor schema to 56.
- **Consequences**: Web tests cover counts, hide/show, node preservation and invalid inputs; static tests cover the toggle container and viewer wiring. Visibility is not persisted to layouts or project files, and hiding a layer does not clear a selection inside it.

### ADR-171: Node lock protection

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Large or prefab-heavy scenes could be accidentally transformed or deleted; there was no editor-only lock state or AI-readable lock report.
- **Decision**: Add session-only `locked_ids`, `set_nodes_locked` for an id list or current selection, a `locked` flag per node document, and top-level `locked_ids`/`locked_count`. Locked nodes and descendants reject transforms, batch selection transforms, delete selection/node, reparent, asset assignment, component edits and prefab revert/apply while remaining selectable and visible. Add console Lock/Unlock selection controls and a locked-count readout. Bump the editor schema to 57.
- **Consequences**: Web tests cover lock state, transform/delete/asset/component/reparent rejection and unlock recovery; static tests cover the console wiring. Locks are not persisted to project files or layouts, and refresh_prefab_instances is not yet lock-aware.

### ADR-172: Named scene-view camera bookmarks

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The editor camera could be reset or focused, but recurring inspection views had to be recreated manually every session.
- **Decision**: Add viewer `cameraBookmark`/`applyCameraBookmark` methods with finite target/distance/yaw/pitch validation. The console stores named bookmarks per game in `localStorage`, renders a sorted select, and provides Save view, Go to view and Delete view controls with a terse readout. No API or schema change.
- **Consequences**: Static tests cover the controls, script wiring and camera methods. Bookmarks are client-local, do not travel with the project, and malformed storage falls back to an empty set.

### ADR-173: Commit audit fixes unchanged reload identity

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1→3 audit found that `AssetRegistry.refresh()` re-registers a changed file even when its digest is unchanged. `reload_scene_assets` rebound only `reloaded` records, leaving scene and history references on the old payload object. Identity-based asset usage and forget protection could then miss live nodes after a no-op re-save.
- **Decision**: Rebind old payload identities for both `reloaded` and `unchanged` refresh results when the payload object actually changed. Add a regression that touches an identical `.obj`, reloads, asserts the node and history use the new registry payload, and confirms `asset_usages` still finds the node.
- **Consequences**: The audit fix is covered by the targeted web test and the full AIKit 6/6 gate. Unchanged records now do a small identity-map check even when their content did not change.

### ADR-174: Commit audit keeps startup scene in sync with library edits

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1→6 audit found that renaming or deleting a saved scene updated `saved_scene` but not the project manifest's `startup_scene`. A restart could open a missing startup scene.
- **Decision**: When the renamed/deleted scene is the startup scene and a project is configured, rewrite the manifest atomically through `set_project_startup_scene`. Rename rolls the file name back if the manifest write fails; delete clears the manifest before moving the file and restores the old startup value if the delete fails.
- **Consequences**: A new web test covers startup rename and delete persistence. Scene library operations are slightly heavier when they touch the startup scene; scenes without a project manifest behave as before.

### ADR-175: Commit audit orders asset refresh by dependencies

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1→9 audit found that `AssetRegistry.refresh()` walked source ids alphabetically. A changed prefab whose id sorted before its changed mesh dependency could load the old mesh payload and then keep it after the mesh reloaded.
- **Decision**: Compute a dependency-first refresh order from each record's current dependency edges, falling back to sorted order if a cycle or incomplete graph blocks progress. Keep report lists sorted for stable AI output. Add a regression where `aaa.prefab` depends on `zzz.mesh`; after changing both, the reloaded prefab must reference the reloaded mesh payload.
- **Consequences**: The new registry test and full AIKit gate cover the fix. New dependencies introduced only by a changed prefab file are still unknown until that prefab loads, so an exotic dependency-changing edit can retain the old order.

### ADR-176: Commit audit isolates state clips by state name

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1→12 audit found that `AnimationStateMachine` keyed its controller clips by `AnimationClip.name`. Two states with distinct clips sharing a clip name overwrote each other, so one state played the wrong animation.
- **Decision**: Register a `replace(clip, name=state.name)` copy for each state in the controller, and play/crossfade by state name. Reports continue to expose the original clip name. Add a regression where states `a` and `b` both use a clip named `shared` with different positions and assert each pose is preserved.
- **Consequences**: State-machine playback is isolated by state name even when source clips collide; controller `current` now names the active state rather than the clip. No schema or API change.

### ADR-177: Commit audit decouples crossfade time from playback speed

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1→15 audit found that crossfade progress advanced by `dt * playback speed`. A state with speed 0 could therefore start a crossfade that never completed, leaving the controller permanently blending.
- **Decision**: Advance `_blend_elapsed` by wall `dt` while playback speed continues to scale clip time. Add a zero-speed target transition test and adjust the existing non-unit-speed crossfade test to wall-clock duration.
- **Consequences**: Crossfades now always take their declared wall-clock duration regardless of clip speed; non-unit-speed playback still changes sampled pose time. No schema or API change.

### ADR-178: Commit audit reports inherited node locks

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1→End audit found that `node_document` marked only directly locked ids, while edit checks walked ancestors. A child of a locked parent appeared unlocked but could not be edited.
- **Decision**: Add an ancestor-aware `_node_locked` helper and use it for every node document's `locked` flag. Add a regression that creates a child under a locked parent, asserts the child reports locked, and confirms its transform is rejected.
- **Consequences**: Lock indicators now match enforcement for descendants. Locks remain session-only and `refresh_prefab_instances` remains outside lock enforcement.

### ADR-179: Merge-preserving prefab instance refresh

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: `refresh_prefab_instances` with `keep_overrides` skipped any instance whose fields differed from the current template, so authors could either propagate a prefab edit or keep instance edits, never both. Deriving overrides by comparing an instance with the *current* template was also wrong after a template edit: an untouched instance field could look like an override and block the new template value.
- **Decision**: Store each instance node's template values in `Node.prefab_base` when it is inserted, reverted or applied, and persist the mapping in scene snapshot schema 6. Override reports and `_resolve_prefab_override` compare current values with this baseline instead of the current template. `refresh_prefab_instances` with `keep_overrides: true` captures baseline-relative fields (including nested instance nodes), replaces instances with the current template, reapplies the captured values, and reports `preserved_overrides`/`dropped_overrides`; a false flag still performs a clean replacement. `apply_prefab_override` moves affected baselines to the value written into the prefab. Scene diff schema 4 reports baseline changes.
- **Consequences**: Template-owned changes now propagate to every instance while authored name, visibility, tags, layer, transform, mesh/material and component overrides survive. Baselines travel with `.kscene` files and undo snapshots. Structural edits are not field overrides: adding a child in the template adds it to refreshed instances, while an override on a template node that is removed is reported as dropped. Overrides remain editor metadata rather than prefab-file contents, and the editor document schema and five-operation game contract are unchanged.

### ADR-180: Commit audit rebinds cached prefab and clipboard payloads

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->21 audit found that `reload_scene_assets` rebound scene nodes and undo/redo snapshots after a same-content asset reload, but not the session's cached `Prefab` templates or clipboard. Inserting or refreshing a prefab could therefore reintroduce the stale mesh/material object that the reload had just replaced.
- **Decision**: Extend `reload_scene_assets` with optional `prefabs` and `clipboard` inputs, rebind node payloads inside every cached template and the clipboard through `_rebind_prefab_assets`, and report `prefab_rebound` and `clipboard_rebound`. Keep the existing `rebound` and `history_rebound` keys. Add a regression that saves a prefab and copies the selection before an unchanged reload, then asserts both caches and a newly inserted instance use the reloaded payload.
- **Consequences**: Same-content reloads now keep every editor-owned payload reference consistent. The report grows by two counts; callers that omit the new inputs keep the old behavior and fields. Prefab library files still store asset ids, so disk round trips were already safe.

### ADR-181: Commit audit restores saved-scene state after rename rollback

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->24 audit found that a startup-scene rename updates `saved_scene` before writing the project manifest. If the manifest write fails, the file rename is rolled back but `saved_scene` still names the rolled-back file, so dirty/revert state points at a missing scene.
- **Decision**: Capture the previous `saved_scene` before the library rename and restore it in the manifest-failure path before rolling the file back. Add a regression that forces `set_project_startup_scene` to fail and asserts the file, startup scene, saved scene and manifest all return to the original name.
- **Consequences**: Failed startup renames are now atomic from the editor's point of view. Successful renames and renames unrelated to the startup scene are unchanged; the fix adds no API or schema surface.

### ADR-182: Commit audit makes prefab refresh lock-aware

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->27 audit found that `refresh_prefab_instances` still replaced every top-level instance of a prefab, including groups with locked nodes. That bypassed the lock protection added for transforms, deletes, asset/component edits and prefab revert/apply.
- **Decision**: Add an optional `is_locked` predicate to `refresh_prefab_instances`. A group whose root or any descendant is locked is skipped before override capture, and the report gains `skipped_locked`. The server passes its ancestor-aware lock check. Add a regression that locks only a child of one instance, renames the prefab, refreshes, and asserts one group is skipped and the other updated; unlocking makes both refresh.
- **Consequences**: Locked prefab instances now survive a bulk refresh while unlocked siblings still receive template changes. The action reports the skipped count instead of failing, so a mixed scene remains usable. Direct calls without `is_locked` keep the previous behavior.

### ADR-183: Commit audit scopes prefab apply baselines to the applied group

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->30 audit found two problems in the new override baseline flow. Applying an outer prefab seeded baselines for every descendant, including nested prefab groups, which erased nested overrides. Applying also rebased baselines before the prefab library write, so a failed write left instance metadata pointing at a template that was never saved.
- **Decision**: Remove baseline seeding from `apply_prefab_instance` and add `seed_prefab_instance_baselines`, which rebases only the applied group's own nodes and skips nested groups. The `apply_prefab` action calls it only after the library write succeeds. Add regressions for nested overrides surviving an outer apply and for a failed library write keeping the old template, baseline and override report.
- **Consequences**: Nested instance overrides survive outer prefab applies, and failed applies are metadata-atomic. `apply_prefab_instance` is now a pure capture helper; callers that need baselines call the new helper after persistence.

### ADR-184: Commit audit rebases prefab edit baselines after save

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Moving baseline seeding out of `apply_prefab_instance` fixed apply rollback and nested-group preservation, but `save_prefab_edit` still captured the edit scene without rebasing it. After a successful save, the isolated edit scene reported every saved name/transform as an override against the old baseline.
- **Decision**: Call `seed_prefab_instance_baselines` on the edit scene after the prefab library write succeeds. Add assertions that a saved prefab edit reports zero overrides while remaining dirty until the save.
- **Consequences**: The edit scene reflects its saved prefab immediately, and a failed write still leaves the edit baseline untouched. The direct apply action already uses the same post-write rebase helper.

### ADR-185: Commit audit restores replaced glTF assets on failed re-import

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->3 audit found that a failed glTF re-import rolled back only registry ids that did not exist before the attempt. Existing `gltf.<name>.*` ids replaced during the partial import stayed bound to the new payloads, so the old prefab file could resolve to a half-imported material, mesh or texture.
- **Decision**: Snapshot every `AssetRecord` before `import_gltf_prefab`, remove ids added by the failed attempt, and re-register every changed or missing old record with its original payload, kind, source and dependencies. Restore non-prefab records before prefabs so dependency resolution sees the old graph. Add a regression that changes a glTF material, forces `Prefab.from_scene` to fail after registration, and asserts old payload identities and digests return.
- **Consequences**: Failed glTF imports are registry-atomic even when they overwrite a previously imported scene. The manifest rollback is unchanged, and the helper only runs on the failure path.

### ADR-186: Commit audit clears forgotten assets from undo history

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->6 audit found that `forget_asset` scanned authored content for references but ignored undo/redo snapshots. Deleting a node that used an asset let the asset be forgotten, and Undo then restored a node bound to an unregistered mesh, material or texture payload.
- **Decision**: Add `EditorHistory.clear_payloads`, which walks every undo and redo snapshot and nulls matching mesh/material references or replaces inline materials whose texture matches a forgotten texture. The `forget_asset` action calls it after the registry removal succeeds and reports `history_cleared`. Add a regression that deletes an asset-bearing node, forgets the source, undoes, and asserts the restored node has no mesh.
- **Consequences**: Forgetting an asset can no longer resurrect stale payloads through history. Undo still restores the structural edit, but the forgotten reference becomes empty. Reports and schema grow by one count; live and saved content checks are unchanged.

### ADR-187: Commit audit reports history references in asset usage

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->9 audit found that `asset_usages` scanned the live scene, registry, prefabs and saved scenes but not undo/redo snapshots. After a node using an asset was deleted, the usage report could say the payload was unused while history still held it.
- **Decision**: Add `EditorHistory.count_payloads` and a `history_references` count to `asset_usage_report`. Count mesh, material and inline-material-texture identities in both stacks. Keep the count out of `references`/`found` because `forget_asset` now safely clears history instead of blocking on it. Add a regression that creates and deletes a node, then checks the count without changing authored references.
- **Consequences**: AI and human clients can see pending history references before forgetting or reloading an asset. The report is additive; existing `references` semantics and the forget gate stay authored-content-only.

### ADR-188: Commit audit completes state-machine library lifecycle

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->12 audit found that the `.kstate` library added in this range could save, load, delete and restore machines, but had no rename or duplicate operations. Prefab and scene libraries already expose both, so AI and editor clients had to edit `.kstate` files by hand to reorganise machines.
- **Decision**: Add `StateMachineLibrary.rename` and `duplicate`, preserving the JSON body and rejecting source/target collisions, missing entries and same-name duplicates. Add `rename_state_machine` and `duplicate_state_machine` editor actions, mark them scene-neutral, bump the editor schema to 58, and map file collisions to a 400 with a name-choice fix. Add library and web regressions.
- **Consequences**: State machines now share the library lifecycle shape of prefabs and scenes. The console has no rename/duplicate buttons yet; the actions are available to AI clients and scripts, and adding controls later needs only a UI delivery task.

### ADR-189: Commit audit clears forgotten assets from the clipboard

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->15 audit found that the selection clipboard, added in this range, was not covered by `forget_asset`. After copying a selection and deleting its source node, an asset could be forgotten while the clipboard still held the payload; pasting then reintroduced an unregistered mesh/material/texture.
- **Decision**: Add `clear_clipboard_payloads` and `count_prefab_payloads`. `forget_asset` clears matching clipboard payloads after registry removal and reports `clipboard_cleared`; `asset_usages` reports `clipboard_references` separately, without raising `references` or blocking forget. Add a copy-delete-forget-paste regression that asserts the pasted node has no mesh.
- **Consequences**: Forgotten assets no longer survive in the clipboard, and clients can see pending clipboard references before forgetting. Existing clipboard content and references semantics are otherwise unchanged.

### ADR-190: Commit audit prunes selection when hiding a layer

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->18 audit found that hiding a layer removed its nodes from the viewport but left them in `selected_ids`. Inspector edits and gizmos could therefore continue to act on invisible nodes.
- **Decision**: When `set_layer_visible` hides a layer, filter the current selection to nodes whose layer remains visible and update the primary selection through `_set_selected_ids`. Showing the layer again does not restore the pruned selection. Add a two-layer selection regression.
- **Consequences**: Selection and hidden-layer state stay coherent across editor documents. Hiding a layer is still session-only and neutral to scene dirtiness; existing viewer filtering is unchanged.

### ADR-191: Commit audit rebinds registry material textures on reload

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->21 audit found that asset reload rebound scene nodes, history, cached prefabs, clipboard and inline node materials, but left registry material records pointing at the old texture object. A future node assigned from the registry could render with stale texture data.
- **Decision**: Before rebinding scene payloads, walk registry material records, replace any inline texture found in the reload map, re-register the material payload and add the old-material-to-new-material mapping so scene, history, prefab and clipboard references converge on the same object. Report `registry_rebound`. Add a texture-file reload regression that checks registry material, node material and texture identities.
- **Consequences**: Texture hot reload now reaches every material owner, not only live scene nodes. The report grows by one count; failed or missing textures still keep last-good payloads.

### ADR-192: Commit audit loads prefab sources after non-prefab sources

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->24 audit found that dependency-first refresh used each prefab's previous dependency list. A changed prefab that newly referenced a changed mesh not in its old list could load before the mesh and keep the old payload.
- **Decision**: When selecting the next ready source, order non-prefab kinds before prefabs, then sort by id. Prefabs therefore resolve new asset ids against freshly loaded meshes, materials and textures while prefab-to-prefab edges still follow the old graph. Add a regression where an initially meshless prefab starts referencing a changed mesh.
- **Consequences**: New prefab asset edges are handled without a second refresh pass. The known limitation remains for new material-to-texture edges, which are both non-prefab and still ordered by the old graph.

### ADR-193: Commit audit blocks deleting ancestors of locked nodes

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->27 audit found that lock checks covered selected nodes and ancestors but not descendants. Deleting an unlocked parent removed a subtree containing a locked child, bypassing lock protection.
- **Decision**: Add `_ensure_subtree_unlocked_locked` and use it for `delete_node` and `delete_selection`. It reports every locked node in the affected subtrees. Child creation under locked parents remains allowed because such children inherit the lock; only destructive deletion is blocked.
- **Consequences**: Locks now protect complete subtrees from deletion without changing hierarchy-growth behavior. Existing lock and inherited-lock tests remain valid.

### ADR-194: Commit audit makes prefab override apply transactional

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->30 audit found that `apply_prefab_override` rebased instance baselines before the prefab library write. If the write failed, the template stayed old but the override diff disappeared, so clients could no longer see or revert it.
- **Decision**: Snapshot every node baseline before applying an override, and restore all baselines if template construction or the library write raises. Add a regression that patches `PrefabLibrary.save` to fail and asserts the old template and override report remain.
- **Consequences**: Failed override applies are metadata-atomic. Successful applies still rebase all affected instances and assign the updated prefab cache only after persistence.

### ADR-195: Commit audit orders new material-texture edges first

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->33 audit found that the prefab-last ordering fix still left new material-to-texture edges unresolved: both kinds are non-prefab, so a changed material that newly references a changed texture could load first by id.
- **Decision**: Order ready sources by kind priority: mesh/texture first, materials next, prefabs last, then id. Existing dependency edges still win. Add a loader-based regression where a material starts with no texture, then starts referencing a changed texture file.
- **Consequences**: New material-texture edges now resolve against fresh texture payloads. Prefab and material new-edge cases are covered; a prefab that newly depends on another prefab remains bounded by the old graph.

### ADR-196: Commit audit keeps prefab edit ids unique and override mapping structural-safe

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->36 audit found two issues. New nodes created in prefab edit mode received bare `node-N` ids that could collide with template ids after the `edit:` prefix was stripped, so save failed. Override reports also stopped at any parent whose child count differed from the template, hiding existing child overrides after adding a template node.
- **Decision**: Before capturing a prefab edit, normalize every outer edit node id under the `edit:` prefix with a collision-safe suffix. Map template and instance nodes by the stable id suffix for override reports, per-field revert/apply and baseline seeding, skipping nested groups. Add a regression that adds a node in edit mode and still sees an existing child override.
- **Consequences**: Prefab edit save accepts newly created nodes even when allocator ids collide, and override reports survive structural template edits. Nested groups keep their separate mappings; nodes whose ids were externally renamed remain best-effort.

### ADR-197: Commit audit maps state-machine restore collisions to 400

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->39 audit found that restoring a trashed state machine whose live name was occupied raised `FileExistsError`, which `editor_action` did not map, so the HTTP surface returned a 500 for a normal collision.
- **Decision**: Catch `FileExistsError` in `restore_state_machine` and raise a 400 WebProblem with a rename-or-delete fix. Add a save-delete-save-restore regression.
- **Consequences**: Restore collisions are actionable client errors. The library still refuses to overwrite live entries; prefab and scene restore paths are unchanged.

### ADR-198: Commit audit rejects same-name rename of a missing state machine

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->42 audit found that `StateMachineLibrary.rename` returned a summary entry when source and target names were identical, even when no file existed. The editor therefore reported success for a missing machine.
- **Decision**: Check source existence before the same-name shortcut. Add a regression that `rename("missing", "missing")` raises KeyError like any other missing rename.
- **Consequences**: Same-name rename of an existing machine still returns its entry, while missing machines now produce the standard 404 mapping. No file or schema change.

### ADR-199: Commit audit protects locked descendants from prefab revert

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->45 audit found that `revert_prefab` checked only the selected instance root before replacing the whole group, so a locked child could be deleted by reverting its unlocked parent.
- **Decision**: Use the subtree lock check for `revert_prefab`, matching delete actions and refresh. Add a regression that locks a child, selects the instance root, and asserts revert returns 400 while the child remains.
- **Consequences**: Prefab revert preserves locked descendants. Apply remains read-only for the scene and is unchanged.

### ADR-200: Commit audit protects locked descendants from prefab apply

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The cumulative 1->End audit found that `apply_prefab` checked only the selected instance root before writing the whole group into the prefab library. A locked child could be baked into the template and its lock protection bypassed.
- **Decision**: Use `_ensure_subtree_unlocked_locked` for `apply_prefab`, matching prefab revert, delete and refresh. Add a regression that locks a child and asserts applying its unlocked parent returns 400.
- **Consequences**: Prefab apply now honors locks anywhere in the captured group. The action remains outside scene undo because it writes the prefab library.

### ADR-201: Deterministic 1D animation blend spaces

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: Keystone had clips, crossfades, events and state machines, but scalar-driven blends such as walk-to-run still needed game-side pose code. Unity/Unreal-style animation authoring needs a reusable blend primitive.
- **Decision**: Add `BlendSample` and `BlendSpace1D`. Samples carry a clip and finite threshold; the space sorts thresholds, rejects duplicates and empty inputs, clamps outside the range, samples both neighbours at the same clip time and uses `blend_poses` for the linear in-between. Provide schema-1 `to_dict`/`from_dict`, a JSON-safe `report` and public package exports. Add unit tests for interpolation, clamping, ordering, serialization, reports and validation.
- **Consequences**: Games and AI clients can drive a scalar animation blend deterministically. State-machine integration and editor authoring of blend spaces remain future work; the core API is additive and game-agnostic.

### ADR-202: Blend-space states and editor preview

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The 1D blend-space primitive was core-only. State machines could not sample it, and AI/editor clients had no way to preview an inline blend space.
- **Decision**: Extend `AnimationState` with optional `blend_space` and `blend_parameter`; serialize both additively, derive the representative clip when omitted, and have the state machine sample the blend space at the active parameter after controller time advances. Add schema-1 JSON/report metadata. Add a `preview_blend_space` editor action that applies an inline blend pose with optional undo recording, and expose `blend_space_preview`. Bump the editor schema to 59. Add core and web regressions.
- **Consequences**: Blend states work in code and through the JSON state-machine API; editor clients can preview them. Clip events still come from the representative clip, and the console has no dedicated blend-space authoring panel yet.

### ADR-203: Console blend-space authoring panel

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: ADR-202 shipped `preview_blend_space` and blend states, but the console had no authoring surface, so a person could only reach them through raw JSON. An unfinished uncommitted panel also carried a mangled `applyNodeProperties` signature.
- **Decision**: Add a console blend-space panel: a JSON textarea seeded with a valid single-sample schema-1 blend space, a preview-parameter and preview-time field, and Preview blend / Save blend state buttons wired to `preview_blend_space` and `save_state_machine`. Saving merges one blend state into the panel's state-machine JSON so other states, transitions and parameters survive, and `load_state_machine` now mirrors a saved blend state back into the blend panel for re-editing. Repair the `applyNodeProperties` signature and gate the panel in the static console test.
- **Consequences**: The console can author, preview and reload blend states without external tooling. The panel edits the same `.kstate` document as the state-machine JSON field, and previews still record one undo entry per press.

### ADR-204: Blend states loop and crossfade through a caller-supplied pose provider

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: ADR-202 integrated blend spaces by letting `AnimationStateMachine.advance` resample the space after the controller advanced. That left loop wrapping and crossfade targeting inside the controller, which only knows the active clip. Three reproduced defects followed: a looping blend state froze at the end of its representative clip instead of looping; a blend state spanning clips of different lengths wrapped at the representative clip's length rather than the space's `duration`; and `crossfade` sampled the representative clip, so blending into or out of a blend state ramped toward that clip and then popped to the blended pose.
- **Decision**: Add an optional `AnimationController.set_pose_provider(pose, wrap_duration)` seam. When installed, `_moment` wraps at the supplied duration and `crossfade`/`advance_with_events` ask the provider for the pose at a time instead of sampling the active clip; `play` clears the provider so a stale sampler never leaks onto a plain clip. `AnimationStateMachine` installs a provider for blend states on construction, play and every transition, and stops post-advance resampling. The default no-provider path is unchanged, so plain clips keep byte-identical playback and the canonical `--simulate` hash.
- **Consequences**: Blend states loop, wrap and crossfade exactly like plain states and at the blend space's own duration. Blend sampling now runs inside the controller's blend math, so a crossfade interpolates between sampled blend poses. Clip events still come from the representative clip, and a provider that is set is trusted to return finite poses.

### ADR-205: Give each implicit state one owner where a defect was reproduced

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: A catalog of implicit state machines produced many candidates. Re-verification against the live source and by execution rejected eight of them, including three that looked like bugs but were correct behaviour: `play_step` advancing while paused is the documented Step workflow, a failed asset load reporting the same failure instead of retrying is correct, and blend-state events and crossfade entry events already fire exactly once. Five real defects remained, all sharing one shape: a single fact stored in several primitives with no owner.
- **Decision**: Give each reproduced defect one owner. `ComponentRuntime.start` unwinds through `stop()` when a component raises, so a failed start never leaves a half-started scene. `playtest.OUTCOMES` declares `timeout` and `read_outcome` accepts the declared vocabulary, so a transcript round-trips. The console's `showEditor` stops the client loop whenever the authoritative `editor.play.active` is false, and `playResume` confirms the server state before re-arming. `viewer.cursorFor(axis)` becomes the single cursor rule for all six state changes. `_close_prefab_edit_locked` clears `_scene_before_prefab`. Record accepted and rejected findings in `docs/IMPLICIT_STATE_AUDIT.md`.
- **Consequences**: Each fixed fact has exactly one owner and one regression pinning it. Behaviour is unchanged wherever the rejected claims described correct code, so the canonical `--simulate` hash and every existing test stay identical. `history.History` remains a public but unused class; removing it is a breaking API change left as a follow-up rather than folded into a defect-fix change.

### ADR-206: Reject zero frames and unknown component keys

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: `--frames` accepted 0, then every mode tested it for truthiness (`args.frames if args.frames else ...`), so `--simulate --frames 0` silently ran one frame, `--playtest --frames 0` ran 120, and both reported the coerced count. The shared `component_codec` was also the only versioned loader in the engine that ignored unknown keys, and an unknown dataclass field escaped as a raw `TypeError` rather than the `ValueError` every sibling loader raises.
- **Decision**: Validate `--frames` as an integer of at least 1 at the argument boundary, so a requested count is honoured or rejected and never silently changed. Make `component_from_dict` reject unknown document keys, and validate dataclass field names before construction so an unknown field becomes a `ValueError` naming it. Keep the web API's existing non-negative contract, which already reports `frames: 0` honestly.
- **Consequences**: An agent can trust the frame count it asks for, and a typo in an authored component document fails loudly with the same message shape the other ten loaders use. Valid documents are unaffected; only previously-ignored mistakes now raise.

### ADR-207: Live input binding, core asset rebinding and a single version source

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: `reports/keystone-improvement-2026-11-08.md` measured the seam between the engine and its only production consumer. Every actionable claim was re-verified against live source by execution and held: the engine built `InputMap()` at `app.py:59` with no game hook while `DEFAULT_BINDINGS` had no combat buttons; `AssetRegistry.refresh` never touched a scene and rebinding lived only in `web/editor.py`; and the version was stated in `pyproject.toml`, `__init__.py` and a stale `ARCHITECTURE.md` claim of v0.46.0 with no `CHANGELOG.md` and no `--version`.
- **Decision**: Add an optional `GameModule.bind_input(mapping)` hook that the engine calls once after building its map, owned by `Engine._apply_game_bindings`, with a failing hook closing the context and renderer before re-raising. Add `InputMap.unbound_buttons(buttons)` so a game can detect actions its `actions()` contract advertises but no binding can produce. Move the rebinding rule into `keystone/asset_io.py` (`rebind_payload`, `rebind_node_assets`, `rebind_prefab_assets`) and add `AssetRegistry.reload(scene)` which refreshes and rebinds in one call, reporting `rebound` and `registry_rebound`; the web editor now imports those helpers instead of keeping private copies. Single-source the version in `keystone/_version.py` and add a standalone `--version` flag that rejects combination with any run mode.
- **Consequences**: A game can deliver its own live controls and prove its declared buttons are reachable; any `AssetRegistry` consumer gets real hot reload rather than only the web editor; and version drift is caught by `tests/test_version.py`, which also requires `CHANGELOG.md` to name the current release. All three changes are additive and optional, so default behaviour, saved documents and the canonical `--simulate` hash are unchanged. Findings that need shader, schema or renderer work (F4 camera rig, F5 light list, F6 instancing keys, F3 animation masks, F10 sprite nodes) remain recorded in the report rather than being sketched into core without evidence.

### ADR-208: Close the additive adoption gaps and record the deferred ones

- **Date**: 2026-11-08
- **Status**: Accepted
- **Context**: The remaining findings from `reports/keystone-improvement-2026-11-08.md` were re-verified by execution and all ten held. Three were worse than described: `widgets` already shipped `truncate_text` and `line_height` so the HUD gap was narrower than claimed, `plan_instanced` already reported `instanced_calls` so only `plan_batches` was misleading, and two content-identical meshes still produced two instancing groups. Four need work this change cannot justify on evidence: F5 needs a shader and a scene-schema bump, F10 a renderer path, F11 a consumer contract that a second game should define, and F14 removal of a public class.
- **Decision**: Fix the six additive ones. `apply_pose` takes an optional `mask` so animation can own rotation/scale while simulation keeps position. `PerspectiveCamera.up()` and `basis()` expose the camera frame. `plan_batches` gains `node_draws` and `instanced_calls` beside the compatibility `draw_calls`, without a schema bump because consumers pin the existing key. `Canvas` gains `text_width`, `line_height`, `fit_text`, `text_right` and `text_center`. `TextureData.pattern()` adds deterministic `cell`/`grid`/`panel`/`rivets`/`noise` presets. `keystone.testing` gains `scene_fingerprint` and `assert_scene_budget` so testbeds assert invariants instead of exact counts.
- **Consequences**: A game can layer animation on simulated nodes, derive the camera basis instead of hand-rolling it, read render metrics whose names state what they count, measure and clamp HUD text, build procedural textures without per-project loops, and pin scene budgets rather than brittle snapshots. Every default path is unchanged, so the canonical `--simulate` hash and the reference PNG are byte-identical. Content-keyed instancing, the light list, sprite nodes, the versioned store and `History` removal stay open with their evidence recorded.

### ADR-209: Playtest observers and external policy registration (F7)

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: F7 was the one report finding left untriaged, and re-verification confirmed all four of its parts: `run_bot` had no per-frame hook, no evidence module existed, `--policy` accepted only the three built-ins, and `agents.observe` is a snapshot adapter rather than a runtime observer. The consumer therefore ships its own 739-line play harness and 107-line bot instead of using the engine's, so core playtest stays unvalidated against real content.
- **Decision**: Add read-only `on_frame(frame, action, snapshot)`, `on_event(name, payload)` and an `events` frame map to `run_bot`, and ship `load_policy()` plus a `--policy package.module:factory` CLI form so a game can register its own policy. Observers cannot change the chosen action: the transcript, actions, final snapshot and hash are identical with or without them, which a regression pins both with and without `trace`. The full `keystone.evidence` capture/route/PlayReport layer stays deferred because it needs a concrete consumer route to define its shape.
- **Consequences**: A game can collect its own frame telemetry and register its own bot policy without forking the runner, which is the report's stated first slice. Built-in policies and every existing transcript are byte-identical, so `--expect-hash` pins and the canonical `--simulate` hash do not move. The evidence module remains the largest open item from the report.

### ADR-210: Linear-time procedural texture presets with a size ceiling

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: The pattern presets added in ADR-208 were written as per-pixel Python loops. Measured: `panel` took 180 ms and `rivets` 288 ms at 512x512, and `rivets` was O(size^4) because it re-scanned the whole texture once per corner stud. `TextureData.pattern` also had no upper bound, so one call could allocate hundreds of megabytes.
- **Decision**: Rewrite the margin presets to build each distinct row once and repeat it. `_panel` computes the left and right margins from cumulative prefix sequences and caches one row per distinct edge distance, and `_rivets` visits only each stud's bounding box instead of the whole texture. Add `MAX_PATTERN_SIZE = 2048` (16 MB) and reject larger sizes with an actionable message. `noise` keeps its per-pixel cost because its output is per-pixel by definition.
- **Consequences**: `panel` 180 ms -> 2 ms and `rivets` 288 ms -> 6.5 ms at 512x512, both now linear in pixel count. A regression pins the timing and the pixel output: an independent reference implementation of the original definition must match byte for byte across nine sizes including the odd ones, which is what caught two margin-order bugs in the first rewrite attempt. No rendered output changes, so the canonical `--simulate` hash and the reference PNG are unchanged.

### ADR-211: Close the set_node and set_selection_properties lock bypass

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: An adversarial pass over every locked-node mutation path found that `set_node` and `set_selection_properties` were the only two handlers missing the `_ensure_unlocked_locked` guard that transform, delete, reparent, assign_asset, component edits and the prefab actions all call. Repro confirmed a locked node could be renamed, moved to another layer, re-tagged and hidden, and a selection containing a locked node could be bulk-edited. The existing lock test enumerated twelve rejections but happened to omit exactly these two actions.
- **Decision**: Call `_ensure_unlocked_locked` on the target node in `set_node` and on every selected node in `set_selection_properties`, matching their siblings. Extend the lock regression to cover rename, layer, visibility and bulk rename so the enumeration can no longer silently miss a path.
- **Consequences**: A lock now means what it says for property edits as well as transforms, deletes and asset changes. No test in the suite relied on the previous permissive behaviour, which confirms the bypass was an oversight rather than a contract. The canonical `--simulate` hash is unchanged.

### ADR-212: Serialize vectors as floats so one load does not change a document

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: `Vec3` and `Quat` declare float fields but accept int components without coercion. The snapshot and animation writers emitted components raw, while their readers always rebuilt floats. A consumer that wrote `Vec3(1, 2, 3)` therefore got `[1, 2, 3]` before a load and `[1.0, 2.0, 3.0]` after it, so a document changed textually across one save/load cycle even though every value was identical. The built-in scenes use floats and were unaffected, which is why nothing caught it.
- **Decision**: Normalize at the writer. `_vec3_to_list` and `_transform_to_dict` in `scene_snapshot` and `Track.to_dict` in `animation` emit `float(...)` for every component, mirroring what their readers already do. Coercing inside `Vec3.__post_init__` was rejected because that constructor sits on the per-frame render path.
- **Consequences**: A document written before and after a load is byte-identical, so snapshot hashes and textual diffs compare cleanly for int-constructed vectors. Values are unchanged and the serialized document remains schema 6, so existing files still load. `tests/test_round_trip_stability.py` pins the symmetry for transforms, lights and clip tracks, and all four cases fail without the writer change.

### ADR-213: Decode WAV samples with one scale on both signs

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: `read_wav` divided negative samples by 32768 and positive samples by 32767, while `write_wav` scaled both signs by 32767. Round-tripping a clip therefore bent every negative sample toward zero by one 16-bit step while positives stayed put. Measured on a known clip: negatives came back +0.0000127 higher, positives -0.0000127 lower. That is asymmetric distortion, not quantization error, and the existing round-trip test compared only one positive sample with `places=2`, so it could not see it.
- **Decision**: Divide every decoded sample by 32767 and clamp to [-1, 1], making encode/decode an odd function. The clamp is required because an external file may carry -32768, which would otherwise exceed -1.
- **Consequences**: A round trip is now symmetric: both signs lose at most one step, and full-scale +/-1.0 round-trips exactly (it used to come back as -0.99997 for -1.0). A regression asserts the odd-symmetry invariant and the one-step bound across a spread of values. The canonical `--simulate` hash is unaffected because audio is not on the render path.

### ADR-214: A post-start failure must name the step that failed, not the game factory

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: One catch-all around the whole run printed "Keystone could not start." and always appended "Fix: pass a valid 'package.module:Factory' ...". That advice is only correct while loading the game. Every later failure inherited it, so a corrupt baseline report or a `--diff-out` size mismatch told the caller to replace a game module that had loaded and presumably worked. An agent following that advice would rewrite working code. The corrupt-baseline case also surfaced a raw `json` decoder message.
- **Decision**: Record whether `load_game` succeeded. Before it, keep the startup message and factory advice. After it, print "Keystone could not finish." and pick the fix from the failing option via `_run_failure_hint` (baseline size, `--diff-out` directory, output path, playtest). Read both comparison reports through `_read_comparison_report`, which names the report file and the expected producer instead of leaking a decoder string.
- **Consequences**: Every post-start failure now names something the caller can act on, and the two failure classes are distinguishable from the first line. `tests/test_cli_failure_advice.py` pins both branches, the pixel-keyed baseline gate and `--diff-out` writing its image; the two advice tests fail against the pre-fix handler. Errors that were never blamed on the factory, such as a missing game module, keep their existing text.

### ADR-215: Number keys and diagnostics for dead input bindings

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: `Engine` already calls an optional `bind_input(mapping)` hook and `InputMap.unbound_buttons()` reports declared actions with no binding. The shooter testbed still could not bind weapon slots: `_KEYS` had no digit names, so binding `slot1` to `"1"` produced a control a real `GLContext` never reports. The hook also accepted any non-blank key name without saying that `mouse_left` is not a key; the existing test bound `fire` to `mouse_left`, which `sample()` can never satisfy.
- **Decision**: Add `"0"` through `"9"` to `_KEYS` and expose `key_names()`. Add `InputMap.unknown_keys(supported)` and compute `Engine.unbound_buttons`/`Engine.unknown_keys` once after the game's bind hook. `describe_game()` reports `capabilities.input_keys`, and the README documents the hook plus the mouse-click distinction.
- **Consequences**: A game can bind number-row slot actions on a real context. A dead binding such as `fire -> mouse_left` is now reported as `(“mouse_left”,)` instead of silently never firing, and declared buttons with no binding remain visible. Targeted tests cover the digit table, unknown-key reporting, engine diagnostics and the describe payload; the existing bind-hook tests still pass.

### ADR-216: Project a node's bbox by clipping at the near plane, not by dropping corners

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: `_node_report` projected each of a mesh's eight world-AABB corners and kept only those with `-1 <= ndc.z <= 1`, so corners behind the near plane were discarded. The sample scene's 20x20 floor sits under the camera, and exactly half its corners are behind the near plane: the surviving four are all on the far edge at `z = -10`, so the floor's bbox collapsed to `[16.11, 27.81, 79.89, 27.81]` — a zero-height line at the horizon. A rendered frame shows the floor filling the lower 56% of the image, so the report told a vision model the opposite of the truth. Nothing caught it: the only test asserted `bbox is not None`.
- **Decision**: Add `_projected_bbox`, which clips each of the twelve box edges against the near plane `z + w == 0`, projects the crossings, and clamps every result into the frame. Clipping at `w == 0` was rejected because that is the eye plane, where projection sends points to infinity (the first attempt produced a division by zero at the crossing). `bbox` keeps its meaning — the largest on-screen box the node can occupy — and stays `null` only when no corner is in front of the camera.
- **Consequences**: The floor now reports `[0.0, 27.81, 96.0, 64.0]`, matching the rendered image, and the cubes are unchanged because they sit fully in front. Report schema stays 11 (values corrected, structure unchanged) and the schema notes now state the clamping rule. `tests/test_projected_bbox.py` covers visible, offscreen, near-plane-crossing and no-corners cases with an identity matrix, and `tests/test_analysis.py` pins the floor regression; that test fails against the corner-dropping code. The canonical `--simulate` hash and reference PNG are unchanged because the fix touches report projection only.

### ADR-217: A `--project` load failure names the manifest field, not `--game`

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: `--new` writes `"game": "<name>:Game"` into `keystone.json`, binding the project to a class name. Renaming that class — an ordinary refactor for an AI author — breaks every `--project` command, and the catch-all printed "Fix: pass a valid 'package.module:Factory' ...". That advice is wrong for this caller: `--project` derives the spec from the manifest, so there is no factory argument to pass, and the message never named the file that needs editing. Reproduced by renaming `class Game` to `class DemoGame`, which failed `--validate-project` with the factory advice, while correcting only the manifest field made it pass.
- **Decision**: Add `_start_failure_hint`, which returns manifest guidance when `args.project` is set ("check the 'game' field in <dir>/keystone.json") and the original factory advice otherwise. Explicit `--game` failures keep their existing text because there the factory argument really is the thing to fix.
- **Consequences**: An AI authoring a project is told which file to edit, and the recovery is verifiable in one step. `tests/test_cli_failure_advice.py` scaffolds a project, renames the class, asserts the manifest guidance and the absence of the factory text, then fixes the field and asserts recovery; that test fails against the pre-fix handler. The scaffold itself is unchanged, so existing projects keep working.

### ADR-218: An editor-action 400 carries a fix matched to its cause

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: Walking the authoring loop over HTTP showed `save_scene` failing with `{"error": "no scene library is configured", "fix": "send a valid editor action with finite transform values"}`. One hardcoded `fix` answered every 400 from roughly sixty editor actions, so the advice was unrelated to the cause. An AI following it would retry with different numbers forever; the actual remedy is starting the server with `--scene-dir`.
- **Decision**: Add `_action_fix(message)`, which maps the known failure families to the change that fixes them: a missing `<kind>` library names `--<kind>-dir`, a missing scene library for `load_scene` names `--scene-dir`, play/prefab mode errors name the action ordering, selection errors name `select_many`, batch limits cite `MAX_BATCH_ACTIONS`, and an unknown action points at `GET /api/editor`. The generic hint remains as the fallback for genuinely malformed values.
- **Consequences**: Every listed cause now yields advice a caller can act on, and the derived flag names were checked against `--help` (`--scene-dir`, `--prefab-dir`, `--material-dir`, `--animation-dir`). `tests/test_web.py` asserts the `save_scene` fix and then proves it sufficient by saving successfully with `scene_dir`, so the advice is tested as executable rather than as prose; it fails against the single generic hint.

### ADR-219: Multiple point lights via a list, with a single-slot compatibility view

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: `Scene` carried `point_light: PointLight | None`, a single optional slot, and the fragment shader uploaded one set of point-light uniforms. Measured consequence: assigning a second lamp silently overwrote the first, so any scene needing two local lights (lamps, torches, coloured fill light) was impossible. ADR-208 deferred this because it "needs a shader and a scene-schema bump"; engine parity is now an explicit project goal, so the deferral is reconsidered on that basis.
- **Decision**: Store lights in `Scene.point_lights: list[PointLight]` and keep `point_light` as a property over it: reading returns the first light, assigning rebuilds the list, so every existing reader and writer keeps working unchanged. The shader takes `u_point_count` plus fixed `MAX_POINT_LIGHTS = 8` arrays and loops, cutting off at the count; the renderer uploads up to that cap and drops the rest. Snapshot, web scene document, editor settings, `set_scene` and the schema allow-lists all gain a `point_lights` entry beside the existing `point_light`; readers prefer the list and fall back to the singular field, so schema-6 files load unchanged.
- **Consequences**: A scene can light a level with up to eight local lights, and the editor can author them through `set_scene`. Single-light output is byte-identical: the loop reproduces the original attenuation and sRGB handling, and the canonical `--simulate` hash plus the 4899-byte reference PNG are unchanged. Verified by rendering one red and one blue lamp separately and together — the combined image differs from either and is brighter (11.24 vs 9.74 mean luma), and the centre pixel carries both channels. Twelve lights render without error. The two-light test fails when the upload is capped at one light, which is the limitation it guards. Note that a light list is not yet scene-group aware and shadows still come from the directional light only.

### ADR-220: Placed sprite nodes reuse the particle billboard pass

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: Sprites existed only as the particle rendering path: `_draw_sprites` read `particles.particles` and returned early when no particle system was passed. There was no way to place a camera-facing quad as scene content, so a glow, marker or billboarded sign had to be faked with a mesh. ADR-208 deferred sprite nodes as needing "a renderer path".
- **Decision**: Add `Sprite(size, color, alpha)` and `Node.sprite`. `_draw_sprites` now also walks the scene for nodes carrying a sprite, using the node's world position, and no longer requires a particle system. Because one shared `u_sprite_color` tint could not express per-sprite colour, the instance buffer grows from 5 to 8 floats with a per-instance `a_tint` attribute that the fragment shader multiplies in; particle rows write `(1, 1, 1)`, so existing particle output is unchanged. The snapshot writes `sprite` per node and reads it back.
- **Consequences**: A sprite is real scene content: it follows the node transform, respects `visible`, and needs no particle emitter. Verified by rendering only the sprite: one red sprite lights the centre pixel red while the empty scene lights nothing, red and green sprites produce different images (so the tint is per instance), `alpha = 0` and a hidden node draw nothing, and size scales coverage monotonically from 4 lit pixels at 0.2 to 468 at 3.0. The canonical hash and 4899-byte reference PNG are unchanged, and the three render tests fail if the scene loop is removed. Sprites are not yet carried through prefabs or reachable from the web `set_node` action; both are follow-ups rather than omissions.

### ADR-221: A sprite node reports the quad it draws in the frame report

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: Adding sprite nodes created a vision gap immediately visible in a probe: a sprite-only node rendered 2066 lit pixels while `_node_report` still reported `bbox: null`, because boxes were computed only from `node.mesh` bounds. That is exactly the failure mode the project goal targets — pixels on screen that no node claims, so a vision model cannot attribute them. Fixing it exposed a second fault: `_projected_bbox` iterated the fixed twelve box edges over the incoming corner list, which raised `IndexError` for the four corners of a quad.
- **Decision**: When a node has no mesh but has a sprite, report the projected board of its quad (corners at `(±size, ±size)` in node space) and include a `sprite` description carrying size, colour and alpha in the report schema. Replace the fixed edge list with `_edges_for(count)`: eight corners keep the twelve box edges, and any other count connects consecutive corners, so a quad is clipped along its perimeter rather than through a diagonal it does not have.
- **Consequences**: A sprite now reports a bbox matching where it draws — at 96x64 the probe sprite reports `[36.91, 20.91, 59.09, 43.09]` — so an AI can locate and attribute it, and the box scales with `size`. A node carrying both a mesh and a sprite still uses the mesh bounds, so a decorative sprite cannot inflate a physical object's footprint. `tests/test_sprite_nodes.py` pins the bbox, its growth with size, the sprite description and the mesh-precedence rule. The report schema notes list the new `sprite` fields; the canonical hash and reference PNG remain unchanged because no built-in scene places a sprite.

### ADR-222: A sprite survives prefabs, undo and the web editor

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: ADR-220 added `Node.sprite`, but a probe of every path that carries scene content found the field silently dropped in three of them: the editor's node document never reported it and `set_node` rejected it ("needs name, visible, tags or layer"), the prefab document and `instantiate` both omitted it, and the editor's undo snapshot omitted it so undo would erase a sprite. Scene snapshots already worked. That meant an AI working through the web API — the intended authoring path — could not create a sprite at all, and a prefab instance lost one on placement.
- **Decision**: Give `Sprite` `to_dict`/`from_dict` on the type itself so snapshot, prefab and editor share one serialisation instead of three copies. The editor node document reports `sprite`; `set_node` accepts it, treating a mapping as a partial update of the named fields and `null` as a clear, validated through the same `_unknown_keys` and finite-number checks as other payloads. Prefabs write and read it, the instance clone copies it, and the override baseline records it so a per-instance sprite override can be captured and reapplied.
- **Consequences**: A sprite created over HTTP now persists through undo, prefab capture, JSON round trip, instantiation and reload, so the AI authoring loop closes. Partial `set_node` payloads update only the named fields, verified by changing `alpha` alone and confirming `size` survives. `tests/test_sprite_nodes.py` covers the type round trip, malformed documents, prefab document and instance, a JSON round trip, the editor document and set/partial-update/clear, malformed payloads and undo; four of those fail when the document and instance fields are reverted.

### ADR-223: Advertise the new capabilities where an AI looks for them

- **Date**: 2026-11-09
- **Status**: Accepted
- **Context**: After ADR-219 and ADR-220, a probe asked whether an AI could *discover* either feature. It could not: `--describe` advertised neither `point_lights` nor `sprite_nodes`, the editor schema's `node` field list omitted `sprite`, and `SCENE_SCHEMA` claimed nothing about it. A capability an agent cannot find in the discovery payload is, for authoring purposes, absent. While fixing the schema I also found `web/scene.py` did not emit `sprite` at all, so declaring it there would have made the schema describe a field the export never sends.
- **Decision**: `describe_game` reports `capabilities.sprite_nodes` and `capabilities.point_lights` (the numeric cap, taken from `MAX_POINT_LIGHTS` rather than restated). Both engine schemas list `sprite` on `node`, `set_node` gains it in its allowed fields, and the scene export now emits `sprite` per node so the declaration is true.
- **Consequences**: An agent reading `--describe` or the editor schema can find both features and their field names without reading the source. `tests/test_sprite_nodes.py` asserts the advertised capabilities, the three schema entries and that the scene export actually emits the sprite it promises; the capability and schema assertions fail when the advertisement is removed. The canonical hash and reference PNG are unchanged.

### ADR-224: Key batch and instancing groups by payload content, not object identity

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: ADR-208 recorded F6: `group_instances` and `plan_batches` keyed groups by `id(mesh)` and `id(material)` (merge keyed by material identity alone), so two separately loaded copies of one asset never shared a group even when every field was equal. The metrics half of F6 had already landed; this is the content-key half. The consequence is load-order and allocation drift: an AI-authored project that imports one OBJ twice, or a prefab clone path that rebuilds an equal payload, silently loses batching, and a plan says two different things about scenes with identical content.
- **Decision**: Add `keystone.content` with `mesh_digest` and `material_digest`, using the asset registry's existing SHA-256 field stream so a registered payload and an unregistered copy agree. Digest results are cached by object identity because payloads are frozen; the cache keeps a strong reference to each key so an id cannot be reused while its entry is live and is capped at `DIGEST_CACHE_LIMIT = 1024` entries. `plan_batches`, `merge_batches` and `group_instances` key static groups by `(mesh digest, material digest or None)`; merge and skinned keys use the material digest in place of its identity; the asset registry delegates to the same functions.
- **Consequences**: Two separately built equal payloads now form one group: the new two-node probe reports `groups=1`, `instanced_calls=1`, `saved_calls=1`, and merge reports one group, where the pre-change code reported two identity groups and no savings. A 256-node scene of equal cubes groups to one group with 255 saved calls; a warm grouping pass measured 21.4 ms against 28.6 ms for the first (digest-populating) pass on this box. The canonical `--simulate` hash `772cac5232a0947b8f6d1914a5cf0cde` and the 4899-byte reference PNG are unchanged because grouping changes only which equal payload represents a group, not draw content. `tests/test_content.py` pins digest equality, every material field, cache reuse and type errors; one batch and one instancing case fail against identity keys.

### ADR-225: A camera-following rig and a reserved overlay layer

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: F4 in the improvement report was the last open review finding: the engine had camera basis helpers but no way to express content that belongs to the lens. A first-person game hand-computed a viewmodel transform from `forward/right/up` and put it in the world scene, which meant camera-relative parts polluted node counts, culling and batch plans, and level geometry could cut through a held item. ADR-208 deferred the rig as needing renderer work, and the report asked for either an overlay sub-scene or camera-relative nodes with their own metrics.
- **Decision**: Add `keystone.camera_rig.CameraRig`. The rig owns one ordinary scene root on the reserved `OVERLAY_LAYER = "overlay"`; `attach()` creates children at camera-space offsets (`+X` right, `+Y` up, `-Z` forward) and `sync()` writes the camera position plus a `Ry(-yaw) * Rx(pitch)` quaternion to the root. Because the payload is a normal node layer, snapshots, prefabs, undo and the editor already carry rigs with no schema change. `group_instances` gains `layer` and `exclude_layer`; the renderer draws world content without the overlay layer, then clears depth and draws overlay geometry and placed overlay sprites in a second pass. Overlay nodes are skipped by world culling totals, `plan_batches`, `merge_batches`, `plan_instanced` and the shadow pass, and the renderer reports `overlay_calls`, `overlay_triangles` and `overlay_nodes`. `--describe` advertises `camera_rig` and `overlay_layer`.
- **Consequences**: A viewmodel is now scene content with persistence for free and cannot be occluded by the world. Verified with a red wall at `z = -3` and a blue rig part at `z = -1`: the world-only frame reads red at the centre, the rigged frame reads blue, hiding the part restores red with `overlay_calls = 0`, and a rigged frame reports `shadow_calls = 1` because overlay parts cast no world shadow. Plan probes report `node_draws = 1`, `overlay_calls = 1` for one world and one overlay cube, so world metrics no longer include the lens. `sync()` is explicit because the engine has no per-frame hook into game-owned objects; the cost is one line in `update()`, and a forgotten call is visible as a stale rig. `tests/test_camera_rig.py` and `tests/test_overlay.py` pin the offset math, pitch clamp, layer, snapshot round trip, discovery payload, both render passes and the metric split. The canonical `--simulate` hash and the 4899-byte reference PNG are unchanged because no built-in scene uses a rig.

### ADR-226: Bind a clip onto pooled node ids instead of re-authoring motion

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: F3 in the improvement report recorded the second half of the animation gap: clips key tracks by node id, so a pooled game (`enemy-00` through `enemy-23`) has to author a neutral `subject` target and bind it per slot by hand, which means either duplicating clips or rewriting their tuples outside the engine. The mask half (`apply_pose(..., mask=...)`) already shipped; this is the binding half, and it is the last unretargeted path in the animation API.
- **Decision**: Add `AnimationClip.bind(targets, name=None)`. It validates the mapping (non-blank string source and target), rejects a source id the clip does not animate with a message naming both the unknown ids and the ids the clip does animate, and returns a new immutable clip whose position, rotation and scale tracks are rewritten by the mapping while unmapped tracks keep their ids. `name` renames the result so per-slot copies can live in one controller without overwriting each other. `--describe` reports `capabilities.animation_binding`.
- **Consequences**: One authored motion now serves every pooled instance: three slots registered as `spin@enemy-00..02` sample into `enemy-00..02` respectively, and the bound pose is field-identical to the source pose under the new key. Strictness is deliberate: a typo in a binding would otherwise leave the track on the neutral id and animate nothing, which is the class of silent failure this project keeps closing. Collisions with a retained id surface as the existing duplicate-track validation. `tests/test_animation_binding.py` pins all channels, value parity, immutability of the source, unmapped retention, renaming, controller registration, both rejections and the discovery flag. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene binds a clip.

### ADR-227: HUD layout widgets and right-edge safety

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: F8 was the last P2 HUD finding. `Canvas` already carried `text_width`, `line_height`, `fit_text`, `text_right` and `text_center`, but `keystone.ui.widgets` offered only `panel()` and `button()`, so every game hand-rolled rows, tables, bars and badges. The report's visible symptom was a rightmost HUD line clipping at the viewport edge on a 960x540 capture, and the engine's own right metrics panel had the same unguarded sizing: at a 100-pixel viewport the longest value sized the panel to 113 pixels and the text started at x = -13.
- **Decision**: Add `label_row`, `table`, `progress_bar` and `badge` to `keystone.ui.widgets`. `label_row` clamps its right edge to `min(x + width, canvas.width)`, trims the value to the row, then trims the label to whatever the value leaves, and draws label before value. `table` stacks rows with a validated gap and returns the height used. `progress_bar` validates a finite value, clamps it to 0..1, and skips a zero-width fill because a zero rectangle is not a draw. `badge` measures its capsule from the font metric and returns its width. The engine overlay truncates each right-panel value to the remaining width and caps the panel at the viewport.
- **Consequences**: A HUD row now cannot overlap its value or leave the frame: the 390x844 and 320x200 probes put every text element inside the canvas, and the 100x140 probe would have failed before the overlay clamp because the right panel started at x = -19. Row content degrades to a shortened label rather than a clipped glyph, which is visible in the frame report because labels are report metadata. `tests/test_ui_widgets.py` pins opposite-edge alignment, label trimming, viewport margins, empty rows, table stacking and height, bar fill and clamping, badge geometry and the four overlay viewports; the widget cases fail at import before this change. The canonical `--simulate` hash and the 4899-byte reference PNG are unchanged because the built-in demo status text is shorter than the panel budget.

### ADR-228: Deterministic capture routes as the evidence harness

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: F7 was the last P1 finding. `run_bot(..., on_frame=, on_event=)` and external policies had landed, but there was still no way to stage a scene over a run and collect per-checkpoint images and reports, so a consumer had to write its own capture script. The report asked for `Scenario`/`Route` staging callbacks, capture with PNG and JSON, and a diff between runs.
- **Decision**: Add `keystone.evidence` with `Checkpoint`, `Route`, `capture_route`, `diff_evidence` and `write_evidence`. A `Route` is a name, a frame budget, ordered labelled checkpoints and an optional `stage(frame, scene)` callback. `capture_route` drives any object with `run(frames)`, `capture(image, report)` and a `scene` (the real `Engine` qualifies) one frame at a time, calls `stage` before each step, and at each checkpoint writes `NNNN-label.png` plus the frame report, then hashes the checkpoint evidence with the project's `stable_hash`. `diff_evidence` matches by label, reports image changes, luminance/content/counter deltas, and reports renamed checkpoints as `missing` and `added`. Staging failures are wrapped with the route name and frame so a broken route points at the frame that broke. `--describe` reports `capabilities.evidence` and the package exports the five names.
- **Consequences**: A change can be proven with byte-identical reruns and a labelled diff instead of a bespoke script. Two reruns of the six-frame `cube-proof` route produce the same route hash and the same PNG hashes; staging a red background from frame 3 makes only the `settled` checkpoint differ in the diff while `entry` stays unchanged, which is exactly the discrimination an evidence trail needs. The engine gains no new loop hook: routes call `run(1)`, so the windowed path and the CPU cost are unchanged. A route holds the engine for its duration, which is the intended usage. `tests/test_evidence.py` pins route validation, checkpoint ordering, per-frame staging, byte-identical reruns, staged-diff discrimination, renamed checkpoints, atomic write, type errors, the frame-numbered staging error and the discovery flag. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene runs a route.

### ADR-229: Deterministic grid pathfinding as a core service

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: With the improvement-report backlog closed, the next engine-parity gap for a Unity/Unreal-shaped core was navigation. The engine had collision, broadphase and a character controller but no way to answer "what is the route from A to B", so every game would have to vendor or write its own search. Recast-style navmesh generation is out of scope without geometry tooling; a bounded grid is the smallest honest core service, and it is deterministic and window-free, which matches the AI evidence model.
- **Decision**: Add `keystone.pathfinding` with an immutable `NavGrid` (width, height, blocked cells; `with_blocked`/`with_open` return copies), `PathResult` (start, goal, path, cost, expanded, and a derived `found`), `find_path(grid, start, goal, diagonal=False)` and `path_report(result)`. A* uses a fixed neighbour order and ties break on coordinates, so identical inputs give identical paths and expansion counts. Diagonal steps cost sqrt(2) and are refused unless both orthogonal cells are open, preventing corner cuts. A blocked or out-of-bounds start raises, an out-of-bounds goal raises, and a blocked goal returns not-found because that is a map condition rather than a call error. `--describe` reports `capabilities.pathfinding` and the package exports all four names.
- **Consequences**: A game can now route an agent over a walled grid without a dependency, and an AI can diff `path_report()` between two builds as evidence. A three-cell diagonal route costs 4.242641 where the four-connected route costs 6.0, so the diagonal mode is measurably shorter; the corner test with `(1, 0)` blocked forbids the `(0, 0) -> (1, 1)` shortcut; a duplicated deterministic run returns an equal `PathResult`; and an unreachable report has an empty path and zero steps. The engine stays genre-neutral: the module knows nothing about agents, scenes or meshes. `tests/test_pathfinding.py` pins grid validation and immutability, straight and detoured routes, unreachable and endpoint errors, diagonal cost and corner refusal, determinism, report shape and the discovery flag. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene routes anything.

### ADR-230: Waypoint following as the movement side of navigation

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: ADR-229 added route search, but a route is not movement. A game still had to convert cells to world points and decide when a waypoint is reached, and the naive `time * speed` advance breaks the moment collision resolution holds a body against a wall: the follower would skip waypoints the body never visited. That is the classic reason engines separate a nav agent from its controller.
- **Decision**: Add `keystone.navigation` with `PathFollower`, `grid_path_points` and `navigation_report`. `PathFollower` holds world-space waypoints, a speed and an arrival radius; `advance(position)` is position-driven, skipping every waypoint inside the radius and returning a speed-scaled wish velocity plus `done`. A consumed route stays done. `grid_path_points(cells, cell_size, origin, height)` maps grid cells to cell-centre world points, which is the only pathfinding-aware part of the module. `navigation_report` returns JSON-safe progress (`waypoint`, `waypoints`, `target`, `remaining_distance`, `speed`, `done`). `--describe` reports `capabilities.navigation` and the package exports the three names.
- **Consequences**: The follower composes with `CharacterController` without owning movement: in the integration test a body dropped onto a floor walks a three-cell route to x > 2.3 and stops with the route consumed. Because advancement is position-driven, 30 calls from one stuck position return the same wish velocity and index, which is the property that keeps wall contact from teleporting an agent past geometry. A route with the start cell included skips that cell on the first call; callers must call `advance` every frame, which is the documented contract. Waypoint conversion rejects malformed cells and non-positive cell sizes instead of guessing. `tests/test_navigation.py` pins grid conversion, aim, radius ordering, completion, stuck behaviour, remaining distance, empty routes, validation, controller integration, report shape and the discovery flag. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene navigates.

### ADR-231: Distance-attenuated spatial audio without a device

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: The audio core could mix clips on named buses but had no position anywhere: `Mixer.play` takes gain and pitch only, so a game had to compute attenuation itself and keep it consistent with bus gains and clipping. The README already states no hardware output is a design choice, so the honest feature is a deterministic spatial mixdown, not a device layer.
- **Decision**: Add `keystone.audio_spatial` with `SoundSource` (position, clip, gain, pitch, min/max distance, bus), `distance_gain`, `spatial_mix` and `spatial_report`. Attenuation is linear: 1 at or inside `min_distance`, 0 at or beyond `max_distance`, interpolated between. `spatial_mix` merges caller bus gains over the mixer defaults, plays every source with `source.gain * attenuation` on its bus and pitch, and returns a `spatial-mix` clip using the mixer's sample rate; inaudible sources still contribute their pitch-scaled silence, so mix length is stable. `spatial_report` emits per-source distance, attenuation, source gain, bus and audibility plus audible/silent counts. `--describe` reports `capabilities.spatial_audio` and the package exports the four names.
- **Consequences**: A game can position a sound against a listener without a dependency, and an AI can diff `spatial_report` as evidence. At a listener origin with `min 1`, `max 10`, a source at 5.5 measures 0.5 attenuation and one at 3/4/0 with `min 0` measures exactly 0.5 because distance is 3D; a source at 40 is silent but keeps the clip length; two impulses at full volume add to 0.75; pitch 2 halves the mixed length; `bus_gains={"sfx": 0.25}` scales the mix by a quarter; and an unknown bus is rejected by `Mixer`. Clips are mono, so this is attenuation without panning, which the module docstring states. The same pass fixed `Mixer.render()` on an empty voice list, which returned a clip at the process default sample rate instead of the mixer's own; a non-finite listener is now rejected even when zero sources would otherwise skip attenuation entirely. `tests/test_audio_spatial.py` pins attenuation bounds and monotonicity, source and argument validation, mix gain, addition, pitch, silence, bus overrides, determinism, report shape and the discovery flag. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene emits sound.

### ADR-232: Author nav grids from the level's own collision boxes

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: ADR-229 made route search and ADR-230 made movement, but a game still had to hand-maintain the blocked-cell set beside its collision AABBs. That is a correctness hazard the engine can remove: move a wall, forget the grid, and the agent routes through it. Navigation data also had no document form, so an AI could not inspect, diff or author it outside a running process.
- **Decision**: Add `NavGrid.to_dict()`/`from_dict()` (schema 1: width, height, sorted blocked pairs) with strict validation that rejects a wrong schema, non-integer sizes, non-list blocked data, malformed or duplicate cells and out-of-bounds cells. Add `keystone.nav_authoring` with `grid_from_boxes(width, height, boxes, cell_size=1.0, origin=None, clearance=0.0)`, `write_navgrid` and `read_navgrid`. Rasterization blocks a cell when its world-space centre lies inside a box inflated by `clearance` on X and Z, so navigation follows the same AABBs the character collides with and a radius keeps a walkable margin. Vertical extents are ignored by design; callers pass the obstacles for the relevant floor. `--describe` reports `capabilities.nav_authoring` and the package exports the three functions.
- **Consequences**: A level's walls now produce its nav grid with one call, and the grid round-trips through a JSON document whose blocked list is sorted and duplicate-free, so an AI can diff two levels' navigation as evidence. A 4x4 grid with a box over cell (1,1) blocks exactly that cell; the same box with clearance 0.4 still blocks one cell, while clearance 0.6 blocks the full 3x3 square of centres inside the inflated extents, which is the conservative behaviour a body radius wants. Origin and cell size map world centres deterministically, out-of-grid boxes block nothing, and malformed documents or boxes fail with type or value errors instead of guessing. `tests/test_nav_authoring.py` pins document round trips and rejections, rasterization cases, file I/O, type errors and the discovery flag. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene authors navigation.

### ADR-233: Derive collision boxes from scene geometry

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: ADR-232 rasterized AABBs into a nav grid, but the caller still had to collect those boxes. Scene meshes already know their world-space bounds, and the culling layer computes them for visibility; leaving the bridge to every game repeats the same loop and invites a different rule for hidden or camera-relative nodes.
- **Decision**: Add `keystone.nav_authoring.scene_boxes(scene, layer=None)`. It walks the scene in traversal order and returns one `AABB` per visible node with a `MeshData`, using `culling.world_bounds` for the transformed extent. Nodes on `OVERLAY_LAYER` are always skipped because camera-relative content never blocks a level, and an optional `layer` narrows the result to one named layer. A non-Scene argument and a non-string layer raise TypeError; a blank layer raises ValueError. The package exports `scene_boxes`.
- **Consequences**: A level now feeds navigation in one line - `grid_from_boxes(48, 32, scene_boxes(scene))` - and hidden or viewmodel geometry cannot leak into the walkable set. A scene with one pillar at world (2.5, 2.5) blocks exactly grid cell (2,2), and A* routes from (0,2) to (4,2) around it via row 1 or 3, which is the end-to-end seam this closes. A parent at x=10 moves the derived box to x=10, hidden and overlay nodes are skipped, and traversal order is preserved so the box tuple is deterministic. Boxes are axis-aligned world extents of the full mesh, so a rotated narrow wall blocks its enclosing box; that is the conservative behaviour consistent with `grid_from_boxes`. `tests/test_scene_boxes.py` pins collection, visibility, layer filtering, hierarchy transforms, ordering, validation and the route integration. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene authors navigation.

### ADR-234: Line-of-sight path smoothing on the grid

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: A* returns a cell-by-cell route, so a follower walks a staircase even across an empty room. Games normally simplify routes before following them, but a simplifier that ignores walls reintroduces the exact failure pathfinding prevented. The engine had no visibility primitive to build that simplifier on.
- **Decision**: Add `line_of_sight(grid, start, goal)` and `smooth_path(grid, path)` to `keystone.pathfinding`. Visibility uses a DDA over cell centres, visits every cell the segment crosses, returns False when any is blocked, and additionally rejects a diagonal crossing whose two orthogonal neighbours are not both open, matching the movement corner rule. `smooth_path` greedily chooses the furthest visible cell from the current anchor and repeats, so every output segment is visible, the endpoints are preserved, and the result is deterministic. Empty and one/two-cell routes are returned unchanged; malformed cells raise TypeError, out-of-grid or blocked cells raise ValueError. `--describe` reports `capabilities.path_smoothing` and the package exports both functions.
- **Consequences**: An open six-cell route collapses from six waypoints to two, a clear (0,0)-(4,4) diagonal collapses to two, while a wall route keeps the corner points it must round and every kept segment passes `line_of_sight`. A diagonal line past a wall corner at (1,0) is rejected, so smoothing cannot create a corner cut that `find_path` would refuse. Because visibility is exact on the grid rather than sampled, a thin blocked cell cannot be skipped between samples. Radius safety still belongs to the grid: inflate obstacles with `grid_from_boxes(..., clearance=...)` before smoothing. `tests/test_path_smoothing.py` pins visibility, corner rejection, collapse, wall retention, endpoint preservation, short routes, determinism, validation and the discovery flag. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene routes.

### ADR-235: Scene picking on the navigation bounds, and a ray-distance fix

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: Physics exposed `raycast` over a caller-supplied list of keyed AABBs, and navigation had just gained `scene_boxes`, but a game still had to rebuild scene bounds and map keys to ask "what is under this ray". Picking is a baseline Unity/Unreal capability (Physics.Raycast, LineTrace) and the natural way for a person or an AI to select and inspect scene content. While wiring the bridge, a pre-existing defect surfaced: `ray_aabb` and `ray_sphere` normalized the ray direction for the slab/sphere math and then multiplied the result by the original direction length, so any non-unit ray reported distance scaled by the length again (a direction of (2,0,0) doubled every hit).
- **Decision**: Add `keystone.picking` with `SceneHit`, `raycast_scene` and `hit_report`. `raycast_scene` derives world AABBs from visible mesh nodes exactly as navigation does (skipping overlay and hidden nodes), honours an optional layer and an ignore set of node ids or names, shortens the query with `max_distance`, and delegates to `physics.raycast` so ties break on node id. The hit carries the node id, node name, world distance, contact point and box. `hit_report` emits a schema-1 hit or miss document. Fix `ray_aabb` and `ray_sphere` to treat the normalized parameter as the world distance: compare it with `ray.t_max` directly and return it without rescaling. `--describe` reports `capabilities.scene_raycast` and the package exports the three names.
- **Consequences**: A scene ray now resolves to a node in one call, and a miss is explicit rather than a `None` that callers must re-derive. A ray through a hidden node, an overlay viewmodel, an excluded layer or an ignored id reaches the solid node behind it; `max_distance` cuts before a hit at 4.5 from a 5.0 limit; and a non-normalized direction (2,0,0) now reports the same 1.5 world distance as (1,0,0), which the new physics test pins for both AABB and sphere queries. Existing unit-direction callers are unchanged. The engine now has two complementary bounds views from one rule set: navigation cells from `scene_boxes`, and picking hits from the same mesh extents. `tests/test_picking.py` pins nearest hit, filters, max distance, direction scaling, tie determinism, misses, validation, reports and discovery; `tests/test_physics.py` adds the non-unit direction case. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene picks.

### ADR-236: Word-wrapped HUD paragraphs

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: The HUD stack had measured text helpers and layout widgets, but every line was single-line: a game showing a multi-line hint, dialogue or error had to split strings itself and re-implement measurement. That is exactly the kind of repeated layout code the widget work removed for rows and tables, and it is a common AI-authored HUD need.
- **Decision**: Add `keystone.ui.font.wrap_text(text, max_width, scale)` and `Canvas.paragraph(x, y, width, text, color, scale, line_gap=0)`. Wrapping is greedy at word boundaries, preserves explicit newlines (a trailing newline adds a blank line), preserves blank paragraphs as spacing, truncates a single word wider than the limit with the existing `truncate_text`, and preserves case for the canvas to uppercase at draw time. `paragraph` draws each non-empty line at the shared line height plus the validated gap, returns the height consumed, and treats a zero or negative width as "draw nothing" like the widgets. `--describe` reports `capabilities.ui_text_wrap`.
- **Consequences**: A game can render wrapped HUD text in one call without exceeding the width: every drawn line is at most the requested width, an overlong word degrades to a shorter glyph-safe word instead of clipping, and blank lines occupy vertical space while drawing nothing. An empty string produces no lines and zero height, so a conditional hint costs nothing. `tests/test_ui_text.py` pins word wrapping, explicit newlines, overlong words, whitespace, empty text, per-line width, determinism, paragraph drawing, gaps, blank lines, width limits, validation and the discovery flag. The engine overlay does not use paragraphs yet, so the canonical `--simulate` hash and the 4899-byte reference PNG are unchanged.

### ADR-237: Sphere and box overlap queries over scene bounds

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: Picking answered "what does this ray hit", but games also need "what is in this area" for proximity, explosions, triggers and AI perception, and the engine only had raw `AABB`/`Sphere` overlap tests over caller-built colliders. Rebuilding scene bounds and mapping keys back was the same gap picking closed for rays.
- **Decision**: Extend `keystone.picking` with `SceneOverlap`, `overlap_scene(scene, shape, layer=, ignore=)` and `overlap_report`. The shape is a `Sphere` or `AABB`; results are every visible world mesh whose conservative world bounds overlap it, excluding hidden and overlay nodes and honouring the same layer and ignore filters as rays. Hits carry node id, name, centre distance and box, and sort by distance then node id so the tuple is deterministic. The bounds walk is factored into `_scene_meshes`, which `raycast_scene` now shares instead of repeating the transform and overlap logic. `--describe` reports `capabilities.scene_overlap` and the package exports the three names.
- **Consequences**: One scene now answers both ray and area queries from a single bounds rule. A sphere of radius 1.5 at the origin returns the cube at x=1 and the penetrating cube at x=1.9 but not the one at x=6; touching counts for the AABB overlap helper as it always has, while the sphere helper keeps its existing strict penetration rule. A hidden node, an overlay viewmodel, an excluded layer or an ignored id never participates, and ties (`a` and `b` both at distance 1.0) resolve by id. `tests/test_overlap.py` pins sphere and box coverage, filters, ordering, misses, validation, immutability, reports and discovery; `tests/test_picking.py` still passes against the shared bounds walk. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene overlaps.

### ADR-238: Bilinear rectangular 2D blend spaces

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: The engine had a 1D blend space for one scalar parameter, but Unity and Unreal author locomotion on a two-parameter plane such as speed and direction. Games would otherwise nest 1D spaces or hand-blend four poses, and the state machine's blend space slot is 1D only. A full Delaunay-weighted 2D space would add triangulation risk for little gain; a rectangular grid gives exact, testable weights.
- **Decision**: Add `BlendSample2D(clip, x, y)` and `BlendSpace2D(samples)` to `keystone.animation_blend`. The samples must cover a complete rectangular grid: coordinates are unique, the unique sorted X and Y axes must multiply to the sample count, and every combination must exist; anything else raises with the missing coordinate or the grid shape. Samples are stored in canonical x-major, y-minor order, so documents and reports are deterministic. `sample(x, y, time)` clamps each parameter to its axis, finds the surrounding cell and blends the four corner poses: X within each row, then Y between the rows, using the existing `blend_poses`. A 1xN, Nx1 or single-sample space degenerates cleanly. `to_dict`/`from_dict` use schema 1 with strict unknown-field rejection, and `report()` summarizes axes, clips, anchors and duration. `--describe` reports `capabilities.animation_blend_2d` and the package exports both classes.
- **Consequences**: A 2x2 grid with values 0/10/20/30 at the corners returns 15 in the centre, 5 and 10 on the edges, clamps to 0 or 30 outside, and a 3x2 grid returns 6.5 at (1.5, 0.5), so bilinear weights are exact and deterministic. An incomplete 3-of-4 grid is rejected with "complete rectangular grid" rather than silently weighting the wrong samples, and duplicate anchors are rejected before they can shadow each other. Canonically ordered samples make `to_dict` round-trip field-identical and reports stable for AI diffs. The restriction to rectangles is explicit: arbitrary sample placement would need a triangulated space, which can be added later without changing this document format. `tests/test_animation_blend2d.py` pins axes, corners, centre, edges, clamping, degenerate grids, local cells, determinism, duration, round trips, reports, grid rejection, validation and discovery. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene blends in 2D.

### ADR-239: Deterministic SplitMix64 random streams

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: Games need randomness, and this engine promises replays, stable hashes and deterministic captures. Python's `random` module is stable in practice but is not a cross-version contract, and a single global sequence makes one subsystem's extra draw shift every other subsystem, so a save cannot resume mid-run. The engine already seeds `random.Random` internally for particles, noise and bot policies, but exposed no deterministic stream to games.
- **Decision**: Add `keystone.rng` with `RandomStream` and `RandomStreamState`. The generator is SplitMix64 with the fixed gamma and mixing constants, a 64-bit masked state, an inclusive unbiased `randint` (rejection sampling), `random()` from the top 53 bits, `uniform`, `choice`, `shuffled` (Fisher-Yates returning a new tuple) and `fork(label)`, which consumes one draw and hashes the label with SHA-256 into a child seed. `snapshot()` returns an immutable seed/state record and `from_snapshot` restores it, rejecting unknown fields, wrong schemas and non-integer state. Seeds may be any integer and are masked; booleans are rejected because they would silently mean 0 or 1. `--describe` reports `capabilities.deterministic_random` and the package exports both classes.
- **Consequences**: Seed 0 reproduces the published SplitMix64 vector `e220a8397b1dcdaf`, `6e789e6aa1b965f4`, `06c45d188009454f`, and seed 12345 reproduces `22118258a9d111a0`, `346edce5f713f8ed`, `1e9a57bc80e6721d`, so the stream is pinned by data rather than by a claim. Equal seeds repeat and different seeds diverge; `randint(3, 5)` stays inclusive; `uniform` rejects reversed or non-finite bounds; `shuffled` leaves its input untouched and returns a permutation; forking twice from one state yields different children because the parent advances, while two fresh parents with the same label agree; and restoring a snapshot after five draws continues the exact sequence. The game-visible benefit is that a save can persist the stream, a replay can re-derive it, and independent systems can fork labelled streams instead of sharing draw order. `tests/test_rng.py` pins reference vectors, ranges, validation, forks and snapshots; the canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene draws from a public stream.

### ADR-240: Animation states that drive a two-parameter blend space

- **Date**: 2026-11-11
- **Status**: Accepted
- **Context**: ADR-238 added `BlendSpace2D` but nothing could consume it: `AnimationState` held a `BlendSpace1D` with one parameter and sampled it through the controller's pose provider. A 2D space would otherwise be library-only, so locomotion on speed and strafe still needed game code outside the state machine.
- **Decision**: Extend `AnimationState` with `blend_space2d: BlendSpace2D | None` and `blend_parameters: tuple[str, str]`, defaulting to `("speed", "strafe")`. A state may hold at most one space kind; setting both raises. The two parameter names must be non-blank and exactly two. `_sync_pose_provider` installs a sampler that reads both live machine parameters and calls `BlendSpace2D.sample(x, y, moment)`; the 1D path is unchanged. Documents add `blend_space2d` and a `blend_parameters` list and reject documents that carry both spaces; `report()` exposes the 2D report and the parameter pair. `--describe` reports `capabilities.animation_state_blend_2d`. The bundled editor preview action remains 1D; a 2D preview is a later UI change.
- **Consequences**: A single state now samples the 2x2 grid from live parameters: at (0.5, 0.5) the pose is 15, changing speed to 1.0 gives 10, and adding strafe 1.0 gives 30; a trigger transition out of the 2D state still fires and swaps to the idle clip at 5. Documents round-trip with axes and parameters intact, and a document carrying both space kinds is rejected rather than silently choosing one. The one-space rule keeps the pose provider unambiguous. `tests/test_animation_state_blend2d.py` pins sampling, live parameter changes, transitions, the one-space rule, parameter validation, document round trips and rejection, reports and discovery; the existing 1D state tests still pass. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene drives this state.

### ADR-241: A 2D blend-space preview in the editor API

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: ADR-240 let animation states drive a `BlendSpace2D`, but the editor could only preview a 1D space: `preview_blend_space` took one `parameter`. A person or an AI authoring locomotion on speed and strafe could not scrub the 2D grid or see the resulting pose in the live scene, so the feature was reachable from code but not from the authoring surface.
- **Decision**: Add the `preview_blend_space2d` editor action and register it in `EDITOR_ACTIONS`. The payload is a schema-1 2D blend-space document plus finite `x`, `y` and non-negative `time`, with an optional boolean `record` (default true). The session samples the grid, applies the pose through `_apply_history` when recording (so undo works) or directly when not, and stores `blend_space2d_preview` with the coordinates, time, updated ids, record flag and the space report; every action resets that field like the other preview records. The editor document exposes `blend_space2d_preview`, `--describe` reports `capabilities.animation_preview_blend_2d`, and the README endpoint table now documents `/api/editor` and both preview actions.
- **Consequences**: A 2x2 grid with corner values 0/2/4/6 previews 3.0 on `cube-0` at (0.5, 0.5), records one undo step, and an unrecorded preview at (1.0, 1.0) applies 6.0 without adding history. NaN x, infinite y and negative time are rejected as 400 problems before any pose is applied, and the preview report carries the X/Y axes so an AI can verify the grid it sent. The action list is discoverable from the schema and the live preview is visible in `/api/editor`, closing the gap left open by ADR-240. `tests/test_web.py` pins the action registration, capability, sampled pose, undo recording, unrecorded path and three invalid payloads. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because previews are not part of the headless frame.

### ADR-242: Pure seek, arrive and separation steering

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: Navigation produced routes and `PathFollower` produced a wish velocity, but nothing kept several agents on those routes from walking through each other. Unity's NavMeshAgent avoidance and Unreal's Detour crowd are local steering layers; the engine had only physics pushout, which is collision response after the fact and does not shape a wish velocity. A full reciprocal velocity obstacle solver would be a large, hard-to-verify step.
- **Decision**: Add `keystone.steering` with a frozen `Agent` (position, optional velocity, radius, max speed), `seek(position, target, max_speed)`, `arrive(position, target, max_speed, slow_radius)`, `separation(position, neighbours, radius, strength=, margin=)`, `steer(agent, wish, neighbours=, separation_weight=, margin=)` and `steering_report(agent, wish)`. Separation sums a repulsion for every neighbour inside `radius + neighbour radius + margin`, falling off quadratically to zero at the limit; coincident neighbours contribute nothing because there is no deterministic direction. `steer` skips the agent itself by identity, adds weighted separation to the wish and clamps to the agent's max speed. Nothing integrates time or holds hidden state, so the game keeps collision response and integration. `--describe` reports `capabilities.steering` and the package exports all six names.
- **Consequences**: `seek` at (0,0,0) toward (3,0,4) at speed 2 gives (1.2, 0, 1.6); `arrive` inside a slow radius scales linearly and stops exactly at the target; a neighbour at 0.5 with radii 0.5/0.5 pushes away, while a coincident or out-of-range neighbour contributes nothing; `steer` adds avoidance to a wish and clamps a 6-unit wish to 2, and passing the agent in its own neighbour list is a no-op by identity. The module composes with `PathFollower`: take the follower's wish, pass it through `steer` with nearby agents, then hand the result to `CharacterController`. Determinism is structural: pure sums over a caller-provided iteration order, no RNG or time. `tests/test_steering.py` pins seek, arrive, separation, blending, identity, clamps, validation, reports and discovery. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene steers.

### ADR-243: Immutable tile maps as level geometry and collision

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: The engine had a scene graph, physics and navigation, but a grid level still had to be assembled by hand: one node per wall, one mesh per cell, and a separately maintained collider list. Navigation authoring already treats blockers as cell-aligned data and the editor is cell-friendly, so a tile map is the missing authored form: one document, one merged mesh, exact per-cell collision boxes.
- **Decision**: Add `keystone.tilemap` with an immutable `TileMap` (width, height, tile size, origin, solid cells, floor/wall colors and one wall height), `with_cell()` copies, `cell_center()`, `is_solid()`, `colliders()` returning one world `AABB` per solid cell in x-major order, `mesh()` merging a floor quad per free cell and a wall box per solid cell through `MeshBuilder`, `to_dict`/`from_dict` schema 1 with strict unknown-field and cell validation, and `tilemap_report()` with counts and world bounds. The package exports `TileMap` and `tilemap_report`, and `--describe` reports `capabilities.tilemap`.
- **Consequences**: A level is one document and one node: a 2x1 map with one wall renders as one mesh with 28 vertices and 14 triangles (one floor quad plus one wall box), faces the floor upward, spans exactly the wall height, and yields one collider per solid cell. Obstacles are already in the form physics, `scene_boxes` and `grid_from_boxes` consume, so collision and navigation derive from the same cells rather than a second list. Colors are validated to 0..1 at construction, malformed documents are rejected instead of guessed, and x-major sorting makes documents and colliders deterministic for diffs. `tests/test_tilemap.py` pins cell math, collider geometry and order, immutability, mesh counts/normals/bounds, a physics ray against the colliders, document round trips and rejections, reports and discovery. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene uses a tile map.

### ADR-244: Tile-map inspection and building through the editor API

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: ADR-243 made `TileMap` a document with colliders and a merged mesh, but the authoring surface could not touch it: a person or an AI had to construct the map in Python and assign the mesh to a node. The editor already accepts JSON documents and records undo steps, so a tile map should be inspectable and applicable without leaving the API.
- **Decision**: Add two editor actions, registered in `EDITOR_ACTIONS`. `inspect_tilemap` parses a schema-1 `tilemap` document and returns `tilemap_report` in the editor document under `tilemap`. `build_tilemap` additionally requires a non-blank `node` id or name, resolves a scene node, computes `tiles.mesh()`, and assigns it through `_apply_history`, so the change is undoable; it reports `tilemap_build` with the node id, vertex count, triangle count, collider count and the map report. Both preview fields reset at the start of every editor action like the other one-shot results. The web schema gains examples and field lists for both actions, the editor document exposes `tilemap` and `tilemap_build`, README and ARCHITECTURE document the actions, and no new capability flag is needed because `capabilities.tilemap` already describes the feature.
- **Consequences**: A 3x2 map with one wall reports `solid = 1`, `free = 5` and bounds max `[3, 2, 2]`; building it on `cube-0` yields 44 vertices, 22 triangles and one collider, and adds exactly one undo step. A missing node or a malformed document is a 400 problem before any scene change, so a typo cannot leave a half-built level. The map remains immutable; the editor assigns a built mesh rather than mutating the document, which keeps repeated builds deterministic. `tests/test_web.py` pins action registration, inspection counts, the build result, undo accounting and both error paths. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because editor actions are not part of the headless frame.

### ADR-245: Optional Reinhard and ACES tonemapping in the post grade

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: The post grade had a fixed exposure and vignette but no tonemap, so bright emissive or specular values clipped to white instead of rolling off, and the roadmap still listed the full post chain as remaining. A full chain also includes anti-aliasing, which needs its own pass; tonemapping is the part that fits the existing single-pass grade.
- **Decision**: Add `PostSettings.tone` with values `none`, `reinhard` and `aces` (default `none`), validated in `__post_init__`. The standard, sprite and sky fragment shaders gain an `apply_tone` function and a `u_post_tone` uniform; the grade applies exposure, then tone, then vignette and the sRGB conversion. The renderer maps the setting in `_tone_code`, threads it through `_apply_post`, the sky and sprite passes, and reports `post_tone` in `last_stats`. Snapshots save and restore the tone, the editor's `set_scene` accepts `environment.tone` and `scene_settings_document` reports it, the web scene export includes it, scene export schema becomes 3 and editor schema 60. `--describe` reports `capabilities.post_tonemap`.
- **Consequences**: A surface with emissive 0.8 at the default exposure renders brighter with `none` than with `reinhard`, and `aces` differs from both, so the three modes are distinguishable in a frame report and a capture diff. Disabling post ignores the tone entirely, so the flag still means "no grade". The default keeps every existing frame byte-identical, which the canonical 772cac hash and 4899-byte PNG confirm. Snapshots without a tone load as `none`, and an unknown tone is rejected at construction, in the editor action and when loading a snapshot, instead of silently falling back. The shaders keep one implementation per pass rather than a post-processing FBO, because the engine already grades per fragment; a later FXAA pass can sit after this without changing the setting. `tests/test_post.py` pins settings validation and round trips, `set_scene`, the discovery flag, and rendered brightness for all three modes plus the disabled case.

### ADR-246: Configurable post exposure and vignette

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: ADR-245 made the tonemap configurable, but the two other grade controls stayed compile-time constants (`POST_EXPOSURE = 1.12`, `POST_VIGNETTE = 0.28`). A game cannot tune brightness or corner falloff per scene, and an AI cannot diff a grade setting because it is not in any document.
- **Decision**: Add `PostSettings.exposure` and `PostSettings.vignette`, validated as a finite non-negative float and a value in [0, 1] respectively, defaulting to the existing constants. The renderer's `_apply_post`, sky and sprite passes read the scene's values, and `last_stats` reports `post_exposure` and `post_vignette` beside `post_tone`. Snapshots save and restore both with the old defaults, `scene_settings_document` and the web scene export include them, `set_scene` accepts `environment.exposure`/`vignette` with range checks, and scene export schema becomes 4 and editor schema 61. The CPU `grade_color` already accepted exposure and strength parameters, so it needed no signature change.
- **Consequences**: Exposure 2.0 renders brighter than 1.0 on the same surface, and vignette 1.0 darkens the corner to black while 0.0 leaves it at the graded background; both values appear in renderer stats, so a frame report distinguishes them. Defaults keep the canonical frame byte-identical (772cac hash, 4899-byte PNG). Snapshots without the fields load the defaults, and negative or out-of-range values are rejected at construction, in `set_scene` and through the `PostSettings` constructor during load, so a malformed document cannot silently clamp. `tests/test_post.py` pins defaults against the grade constants, validation, snapshot round trips and legacy defaults, `set_scene`, rendered brightness and corner darkening, and the stats fields.

### ADR-247: Opt-in full-screen FXAA as the post chain's anti-aliasing step

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: The post chain had exposure, vignette and tonemapping but no anti-aliasing, which was the last roadmap item. Geometry edges were hard aliased at any resolution. The renderer already had a full-resolution color FBO for bloom diffusion and a full-screen triangle helper, so FXAA needed no new pass architecture beyond one more program and one FBO when bloom is off.
- **Decision**: Add `PostSettings.anti_alias` with values `none` and `fxaa` (default `none`). The renderer gains `_run_fxaa(source)`, which binds the default framebuffer, samples the source FBO with a luma-edge FXAA shader (`FXAA_FRAGMENT`) and draws the existing full-screen triangle. Rendering now takes the FBO path when bloom or FXAA is on: the scene renders into `_bloom_scene`; with bloom, the composite goes into a new `_post_fbo` when FXAA follows, then FXAA resolves to the default framebuffer; without bloom, FXAA samples `_bloom_scene` directly. `_run_bloom_chain` takes an optional target so the composite can write to `_post_fbo` instead of the screen. `_post_fbo` is created, resized and released with the other color FBOs. Stats report `post_aa`, snapshots save the mode, `scene_settings_document` and the web export include it, `set_scene` accepts `environment.anti_alias` with mode validation, scene export schema becomes 5 and editor schema 62, and `--describe` reports `capabilities.post_fxaa`.
- **Consequences**: A rotated cube against the sky produces different pixels with `fxaa` than with `none`, while a uniform background frame is byte-identical, which pins both the effect and its no-op behavior. The default `none` leaves the direct render path untouched, so the canonical 772cac hash and 4899-byte PNG are unchanged. Bloom plus FXAA composites correctly because the bloom composite targets `_post_fbo` before the resolve; bloom without FXAA still composites straight to the screen. Unknown modes are rejected at construction, in `set_scene` and when loading a snapshot. FXAA is luma-based rather than a multisample buffer, so it antialiases silhouettes and high-contrast edges but not sub-pixel geometry; MSAA remains a separate future option. `tests/test_post.py` pins settings, snapshot round trips and legacy defaults, `set_scene` acceptance and rejection, the discovery flag, the silhouette pixel change and the uniform-frame no-op.

### ADR-248: Nav-grid inspection and baking through the editor API

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: ADR-232 and ADR-233 made nav grids derivable from scene bounds and persistable as schema-1 documents, but the authoring surface could not reach them: an AI or person had to run Python to bake a grid or validate one. Tile maps had just gained inspect/build actions, so navigation was the inconsistent gap.
- **Decision**: Add two editor actions registered in `EDITOR_ACTIONS`. `inspect_navgrid` parses a schema-1 `navgrid` document with `NavGrid.from_dict` and reports width, height, blocked and free counts under `navgrid`. `bake_navgrid` requires positive width and height, accepts optional `cell_size`, `clearance`, `origin` (three numbers or null) and `layer`, calls `scene_boxes(scene, layer=...)` and `grid_from_boxes`, and reports counts plus the settings, box count and the resulting schema-1 `document` under `navgrid_bake`. Both one-shot fields reset at the start of every editor action like the other preview results. The web schema gains examples and field lists, the editor document exposes `navgrid` and `navgrid_bake`, README and ARCHITECTURE mention both actions, and no new capability flag is needed because `capabilities.nav_authoring` and `capabilities.pathfinding` already describe the feature.
- **Consequences**: A six-by-six bake around a CubeDemo scene with 0.25 clearance reports at least one blocked cell and at least one contributing box, and the returned document round-trips through `NavGrid.from_dict` with the same blocked count, so an AI can persist exactly what it measured. An inspect of a 4x3 document with one blocked cell reports one blocked and eleven free. Invalid width, a two-element origin, a blank layer and negative clearance are 400 problems before any result is recorded. Baking never mutates the scene, so it adds no undo step; the document is the artefact. `tests/test_web.py` pins action registration, counts, the baked document round trip and four invalid payloads. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because editor actions are not part of the headless frame.

### ADR-249: Route preview through the editor API

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: ADR-248 let the editor bake and inspect nav grids, but the authoring loop stopped before the payoff: asking for a route. An AI could produce navigation data and still not verify that a start and goal connect around the level's walls without leaving the API.
- **Decision**: Add the `route_navgrid` editor action, registered in `EDITOR_ACTIONS`. It takes a schema-1 `navgrid`, `start` and `goal` as `[x, y]` integer pairs, optional boolean `diagonal` (default false) and `smooth` (default true), runs `find_path`, and computes `smooth_path` over a found route. The editor document exposes `navgrid_route` with the path report, the raw route, the smoothed route, the diagonal flag and the smooth flag. Bad cells, out-of-bounds or blocked starts and non-boolean flags are 400 problems before a result is recorded; an unreachable goal returns `found: false` with empty routes rather than an error. The web schema gains an example and field lists, and README, ARCHITECTURE and CHANGELOG document the action.
- **Consequences**: A 5x3 grid with a wall at (2,1) routes from (0,1) to (4,1) around the wall, and smoothing reduces the staircase to endpoints while preserving both ends. A 5x5 diagonal route costs four sqrt(2) steps, matching `find_path`'s cost model; a fully walled column returns `found: false` and an empty smoothed route instead of a 400. This closes the authoring chain bake -> inspect -> route in the same JSON surface, so an AI can prove connectivity before shipping a level. `tests/test_web.py` pins registration, the blocked-wall route, diagonal cost, the unreachable case and five invalid payloads. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because editor actions are not part of the headless frame.

### ADR-250: A composed NavAgent over the navigation stack

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: Every navigation piece existed separately: A*, smoothing, cell-to-world points, waypoint following, steering and `CharacterController`. A game still had to wire them in the right order, convert the body's world position back to a start cell, keep the follower in sync, and decide when to replan. Unity's NavMeshAgent is exactly that composition, and the missing wiring is what makes the pieces feel like parts rather than a feature.
- **Decision**: Add `keystone.nav_agent` with `NavAgent(grid, controller, body, *, cell_size, origin, height, speed, arrive_radius, diagonal, smooth, separation_weight)` and `nav_agent_report`. Construction validates all types and ranges. `set_goal(cell)` derives the start cell from the body's XZ position, plans with `find_path`, smooths unless disabled, converts cells through `grid_path_points` at the configured height, and installs a fresh `PathFollower`; a blocked start, blocked or outside goal raises, while an unreachable goal clears the plan and returns False. `replan()` recomputes to the current goal. `step(dt, obstacles, neighbours)` validates dt, advances the follower by the body's reported position, optionally converts neighbouring agents into steering bodies and clamps the wish velocity, steps the controller, clears the goal on arrival, and returns a status-1 report with goal, plan flag, position, velocity, ground state and waypoint progress. `--describe` reports `capabilities.nav_agent` and the package exports both names.
- **Consequences**: A six-by-six grid with a four-cell wall lets an agent start at cell (0,1), walk to (5,1) around the wall, stop within the arrive radius of the goal, and report ground contact; a goal to its own cell finishes on the first step; an unreachable goal yields `plan_found: false` and no waypoints; and a nearby neighbour changes the horizontal advance compared with no neighbour, while separation weight zero leaves the straight-line step unchanged. The agent deliberately owns a `CharacterBody` rather than a scene node, so a game can bind the node's transform from the report and keep rendering and navigation decoupled. Replanning is explicit because a grid swap is a game decision, not a per-frame cost. `tests/test_nav_agent.py` pins planning, unreachable and invalid goals, blocked starts, replanning, validation, a full wall detour, immediate arrival, step validation, neighbour avoidance, zero-separation behaviour, reports and discovery. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene runs an agent.

### ADR-251: Trace a nav agent through the editor API

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: ADR-249 let the editor route on a grid, but a route is not a traversal: an AI could see a legal path and still not know whether an agent with a controller, smoothing and arrival radius actually reaches the goal under a frame budget. The nav agent from ADR-250 made that answerable, but only from Python.
- **Decision**: Add the `trace_navgrid` editor action, registered in `EDITOR_ACTIONS`. It takes a schema-1 grid, integer start and goal cells, optional finite `cell_size`, `origin`, `height`, `speed` and `dt`, and a positive integer `frames` capped at 100000. It builds a fresh `CharacterBody` at the start cell centre, a `NavAgent` with a default `CharacterController`, and a large floor AABB, then steps until done or the budget is exhausted, reporting `found`, `steps`, `reached` and the final `nav_agent_report`. An unreachable goal reports `found: false` and zero steps without running the body. Non-finite numbers, malformed cells, zero speed or dt, a blocked start and an out-of-range frame count are 400 problems. The editor document exposes `navgrid_trace`; the web schema, README, ARCHITECTURE and CHANGELOG document the action.
- **Consequences**: The 5x3 wall grid traces from (0,1) to (4,1) and reports `reached: true`, positive steps, a final x beyond 4.2 and ground contact; the walled column reports `found: false` and zero steps. Because the trace is ephemeral, it never mutates the scene, writes no undo step and cannot leave a half-driven agent behind. Height defaults to 0.95 so the default body starts just above the floor rather than overlapping it, which keeps the first step free of ejection. The action closes the authoring chain at the level of behaviour: bake, inspect, route, and now walk. `tests/test_web.py` pins registration, the successful trace, the unreachable trace and six invalid payloads. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because editor actions are not part of the headless frame.

### ADR-252: Textured HUD images

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: The human UI could draw colored quads, bitmap text and wrapped paragraphs, but no images: inventory icons, portraits, minimaps and textured panels were impossible without leaving the canvas. The 3D renderer already had `TextureData` and `GpuTexture`, and the UI renderer had a single color-only program, so the missing piece was a textured quad path with its own UV and filtering rules.
- **Decision**: Add `Canvas.image(x, y, width, height, texture, color=WHITE, u0, v0, u1, v1)` plus a frozen `ImageElement`. The canvas validates the texture, finite geometry, four-channel color and a non-empty UV subrect, clips the destination rectangle to the canvas and adjusts the UVs proportionally, and drops fully outside images. `UiRenderer` gains a second program with position, UV and color attributes, a separate VAO/VBO, and a private `GpuTexture` cache configured with clamp-to-edge and linear filtering without mipmaps, so UI sampling never wraps at UV seams and never inherits the 3D repeat/mipmap policy. Images draw after colored primitives and text, image-only canvases are supported, zero-alpha images are skipped, and the cache and buffers are released with the renderer. `--describe` reports `capabilities.ui_images`; README, ARCHITECTURE and CHANGELOG document the call.
- **Consequences**: A solid 2x2 red texture fills its rect; a 1x2 red-over-blue texture keeps its top row at the top and bottom row at the bottom; a half-width UV subrect selects the blue half; an image drawn over a colored rect wins; zero alpha and empty canvases draw nothing; and an image partly outside the canvas is clipped with shifted UVs. Sampling follows the caller's viewport, which `Engine` already sets to the canvas size before drawing UI; tests set the same viewport because the hidden context enforces a 120-pixel minimum width. The separate cache leaves 3D texture wrapping untouched, and the engine overlay does not use images, so the canonical `--simulate` hash and the 4899-byte reference PNG are unchanged. `tests/test_ui_images.py` pins canvas recording, clipping, UV adjustment, validation, solid rendering, vertical orientation, subrect selection, draw order, alpha and image-only canvases.

### ADR-253: Root-motion extraction and in-place poses

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: Clips animate nodes, including a root that often carries the motion of a walking or turning character. The engine could sample and blend poses, but a game that wanted animation-driven movement had to find the root track, sample two times, subtract positions and invert rotations itself. Unity and Unreal both expose root motion as a first-class clip feature, and the missing piece was a pure, tested delta.
- **Decision**: Add `keystone.root_motion` with `RootMotion(position, rotation)`, `extract_root_motion(clip, node_id, start, end=None, *, planar=False)`, `in_place_pose(pose, node_id, reference=None)` and `root_motion_report`. Extraction samples the clip at both times (tracks clamp past the keys), validates a non-blank node that the clip animates, subtracts positions, optionally zeroes Y for grounded motion, and computes `end * inverse(start)` as a normalized quaternion. `RootMotion` normalizes its rotation, exposes `yaw` through the standard quaternion formula, and validates finiteness. `in_place_pose` returns a copy of a pose with the root reset to a reference transform (identity by default), leaving other nodes and the input untouched. `--describe` reports `capabilities.root_motion` and the package exports all four names.
- **Consequences**: A clip whose root moves two units forward reports `(0, 0, 2)` over the full range and `(0, 0, 1)` over its middle half; a quarter-turn clip reports `yaw = pi/2` and rotating its delta forward gives -X in the engine's right-handed frame; planar mode drops vertical motion; an empty interval is identity; and a missing node or reversed/negative/non-finite time raises instead of silently reporting zero. `in_place_pose` resets position and rotation while keeping other nodes and the original mapping, so a game can drive a body from the delta and play the stripped pose on the visual root. The module stays character-agnostic: it returns values, not controller calls. `tests/test_root_motion.py` pins deltas, subranges, planar mode, yaw, identity, clamping, validation, in-place baking, references, reports, immutability and discovery. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene uses root motion.

### ADR-254: A looping root-motion player

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: ADR-253 added root-motion extraction, but it was inert: a game still had to own a clip clock, sample the pose at the right times, and compose the delta correctly when the clip loops. The shared `AnimationController` owns blending, events and state providers, so threading a root delta through it would either duplicate its timing logic or refactor core playback. A walk cycle is the common case, and its seam is exactly where a naive previous-to-current delta breaks.
- **Decision**: Add `RootMotionPlayer` to `keystone.root_motion`. It owns one clip's clock, a positive speed, a loop flag and planar mode, validates that the node exists in the clip, and exposes `advance(dt)` returning the clip pose at the new time plus the root delta consumed. For non-loop playback it clamps at the duration and reports `done`; for looping playback it splits the interval at the seam, composing the tail of the old cycle, whole cycles and the head of the new one, with optional planar Y removal throughout. A distance spanning more than 1000 cycles raises instead of looping unboundedly. `reset()` rewinds, `report(motion)` emits a schema-1 summary with clip, node, time, looped, done and the motion report, `--describe` reports `capabilities.root_motion_player`, and the package exports the class.
- **Consequences**: Four quarter-second steps of a one-second, two-unit walk report 0.5 each and end at the last key; a loop wrap at 0.9 plus 0.2 reports 0.4 of motion while the pose returns to the 0.2 phase; a 2.5-second step from phase 0.9 reports 5.0 (the correct distance for 2.5 seconds of a two-units-per-second clip across three seams); a quarter-turn clip reports an 18-degree composed yaw across a wrap; and non-loop playback clamps and returns identity afterwards. Because movement and presentation stay separate, a game can apply the delta to a body or `NavAgent` and play the stripped pose with `in_place_pose`, while blending and state machines remain on `AnimationController`. `tests/test_root_motion_player.py` pins per-step deltas, wraps, multi-wrap counting, rotation composition, clamping and done, planar mode, speed scaling, reset, validation, reports and discovery. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene uses the player.

### ADR-255: A root-motion body over the character controller

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: ADR-254 made a clip produce a continuous root delta, but nothing spent it. A game still had to divide the delta by `dt`, feed a controller, accumulate yaw, strip the root from the pose and keep all of that consistent with collisions. Unity and Unreal apply root motion to a character for you; this is that last metre.
- **Decision**: Add `keystone.root_motion_body` with `RootMotionBody(clip, node_id, controller, body, *, speed, loop, planar)` and `root_motion_body_report`. Each `step(dt, colliders)` advances the player, converts the planar delta into a wish velocity (`delta / dt` on X and Z), steps the `CharacterController`, accumulates `motion.rotation * rotation` as the body's facing, and returns `in_place_pose(pose, node_id)` plus the delta. `dt` must be finite and positive; collider validation is delegated to the controller. `reset()` rewinds the clip, yaw, last pose and last motion. Planar mode is the default because a grounded controller owns vertical motion; `planar=False` is documented for clips whose vertical movement the game handles. `yaw` and `done` proxy the accumulated rotation and player state, `--describe` reports `capabilities.root_motion_body`, and the package exports both names.
- **Consequences**: A two-units-per-second walk moves a gravity-free body one unit in half a second, composes to four units across four half-second steps and keeps the root at identity in the returned pose while the arm animates. A quarter-turn clip accumulates 90 degrees over four quarter steps with no translation. A wall stops the body short of its face without teleporting through it because the controller owns resolution. Non-loop playback finishes exactly at the duration and later steps return identity motion, and reset rewinds yaw and completion. The split keeps presentation and physics separate: the game places a container node at the body position and yaw, plays the in-place pose under it, and still owns jump, stairs and platform velocity through the controller. `tests/test_root_motion_body.py` pins translation, loop composition, yaw, walls, in-place poses, completion, planar mode, reset, reports, validation and discovery. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene drives a body.

### ADR-256: Presenting a root-motion body on scene nodes

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: ADR-255 moved a character body and returned an in-place pose, but a game still had to place a container node at the body's position and yaw, preserve its scale, and apply the pose to the animated children. Every root-motion game repeats that wiring, and getting it wrong produces a body that moves while its visual lags or a scaled character that snaps to unit scale.
- **Decision**: Add `keystone.root_motion_presenter` with `RootMotionPresenter(rig, container)` and `root_motion_presenter_report`. Construction validates the rig and container and syncs the container immediately. `sync()` writes the body position and accumulated yaw while preserving the container's scale. `step(scene, dt, colliders)` advances the rig, syncs, applies the in-place pose with `apply_pose`, and records the updated node ids. The report exposes the container id or name, body position, yaw, sorted updated ids and the motion summary. Nodes missing from the scene are not updated and do not appear in the report. `--describe` reports `capabilities.root_motion_presenter` and the package exports both names.
- **Consequences**: A two-unit walk moves the container one unit in half a second, keeps the animated root at local identity and lets the arm animate; a quarter-turn clip rotates the container 90 degrees; `sync()` alone never advances the clip; a pre-scaled container keeps its scale while following; a wall stops the container through the controller; and a pose whose child nodes are absent yields an empty updated list. The local pose under a moving container is the standard way to separate gameplay motion from presentation, and keeping scale on the container lets one authored character size survive code-driven movement. The presenter does not blend or own state machines, so it composes with the existing animation controller instead of replacing it. `tests/test_root_motion_presenter.py` pins container following, turning, sync without advancing, scale preservation, reports, walls, missing nodes, validation and discovery. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene uses the presenter.

### ADR-257: Pixel lines and rectangular frames on the UI canvas

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: The HUD could draw rectangles, text, images and layout widgets, but no lines: a minimap route, a compass needle, a crosshair or a debug outline had to be composed from many `rect` calls in game code, and a box outline was four manual rects. Text is bitmap, so a pixel line matches the display style.
- **Decision**: Add `Canvas.line(x0, y0, x1, y1, color, thickness=1)` and `Canvas.frame(x, y, width, height, color, thickness=1)`. Lines run integer Bresenham between rounded endpoints and stamp one square brush of `thickness` per point through the existing clipped `_add`, so they preserve draw order, clip at the canvas edge and flatten into the same quads as everything else. Frames draw four clipped sides with the side thickness capped by the box size. Both validate finite coordinates and a positive integer thickness; frames reject non-positive sizes. The pixel brushes overlap rather than expanding the quad count, which keeps the vertex stream small for thick lines. `--describe` reports `capabilities.ui_shapes`, and README, ARCHITECTURE and CHANGELOG document the calls.
- **Consequences**: A horizontal six-pixel line records six one-pixel quads in draw order; a diagonal line advances both axes; a thickness-three line keeps six quads but each is a three-pixel brush; a zero-length line draws one point; lines outside the canvas clip through `_add`; and a frame records four sides, overlapping corners for thick outlines, and disappears entirely when outside. Because lines reuse `_add` and the quad stream, there is no new renderer program, draw order stays correct and the canonical frame is untouched. `tests/test_ui_shapes.py` pins line rasterisation, diagonals, thickness, zero length, clipping, vertex counts, frames, clipping/outside behaviour, validation and discovery. The engine overlay does not draw lines, so the canonical `--simulate` hash and the 4899-byte reference PNG are unchanged.

### ADR-258: Deterministic trauma-based camera shake

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: The engine has first-person camera controls and a camera rig, but impact feedback had no engine primitive. Games either hand-rolled a sine feed with global mutable phase, which is hard to reproduce, or skipped shake. Unity and Unreal both ship deterministic shake/impulse tools, and the engine's determinism goal makes seeded noise the natural fit.
- **Decision**: Add `keystone.camera_shake` with `CameraShake`, a frozen `ShakeOffset(position, yaw, pitch)` and `shake_report`. Trauma accumulates and clamps to one, decays linearly at a configurable rate per second, and samples as `trauma^2` times a fixed sum of two sines per channel over seeded phases drawn once from `RandomStream`. Position, yaw and pitch have independent amplitude controls; a zero frequency, decay, amplitude or negative value is rejected, as are non-finite trauma and dt. The module never mutates a camera; a game owns the pose and adds the offset. `--describe` reports `capabilities.camera_shake` and the package exports all three names.
- **Consequences**: Zero trauma yields exactly zero offsets, same-seed instances agree and different seeds diverge, added trauma clamps to one and decays by the rate times dt until zero, larger amplitudes scale the offset while rotation-only shake leaves position zero, and reset clears time and trauma. Because phases are drawn once and sampling is pure, replays and captures reproduce the same shake without storing per-frame noise state. Composing with `CameraRig` or direct camera control stays explicit: the game reads an offset, applies it, and discards it next frame. `tests/test_camera_shake.py` pins zero output, determinism, seed divergence, clamping/decay, amplitudes, rotation, reset, validation, reports, immutability and discovery. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene shakes.

### ADR-259: A shaker that composes without mutating the camera

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: ADR-258 gave the engine a deterministic shake offset, but a game still had to add it to the camera, decide whether the translation is world or camera-relative, clamp the pitch, and restore the base pose next frame. Mutating the camera in place would also corrupt the pose that input, collision and the camera rig depend on.
- **Decision**: Add `keystone.camera_shaker` with `CameraShaker(camera, shake, *, local=False)` and `camera_shaker_report`. `add` and `update` proxy the shake; `pose()` samples once, adds yaw and pitch to the base, adds the sampled position in world space or along the base camera's right/up/forward axes when `local` is true, and constructs a new `PerspectiveCamera` with the base lens settings, so the base instance is never touched. The report exposes the local flag, base position/yaw/pitch, composed pose and the shake summary. Validation covers the camera, shake and local flag types and negative dt; `--describe` reports `capabilities.camera_shaker` and the package exports both names.
- **Consequences**: Zero trauma returns a pose equal to the base, so a game can always render `pose()`; adding trauma moves the composed position and angles while the base camera keeps its exact values, and decay to zero restores the base pose. Local mode maps the sampled translation through the base basis, so a turned camera shakes along its own axes rather than world axes, while world mode adds the offset directly. Pitch clamping comes from `PerspectiveCamera` rather than duplicated logic. A game composes look input, collision and the camera rig on the base, then renders the shaker's pose, which keeps shake out of gameplay state and replays. `tests/test_camera_shaker.py` pins base equality at zero, base immutability, offset presence, both spaces, decay, reports, validation and discovery. The canonical `--simulate` hash and the 4899-byte reference PNG are unaffected because no built-in scene shakes.

### ADR-260: A versioned persistence store with recovery policy

- **Date**: 2026-11-12
- **Status**: Accepted
- **Context**: `serialization` provided atomic JSON with a `.bak` copy, but every game still had to write schema migration, corrupt-file quarantine, backup fallback and cross-process locking itself. The improvement report's F11 recorded a shooter profile store carrying exactly that policy plus tests, which is evidence the failure modes matter and that duplicating them per game is risk.
- **Decision**: Add `keystone.persistence` with `VersionedStore(path, *, schema, default, migrations=None, validate=None, stale_lock_seconds=30.0)` and `LoadResult`. The document is `{"schema": int, "data": mapping}`. Loading refuses a future schema or a missing migration step without touching the file, migrates older schemas through every registered step, normalizes through `validate`, quarantines corrupt or invalid documents into `quarantine/`, then tries the `.bak` before returning a fresh default. A missing file returns the default directly. Saving normalizes first, takes an advisory `path.lock` created with `O_EXCL`, reclaims it when older than the stale timeout, writes through `write_json_atomic`, and returns False when another writer holds a live lock. `--describe` reports `capabilities.persistence` and the package exports both names.
- **Consequences**: A fresh store yields a default that is copied per load; save/load round-trips; a corrupt main file is moved aside and the previous save comes back from `.bak` with `source: "backup"` and `quarantined: true`; a corrupt file without a backup yields the default and quarantines; schema 0 migrates through three steps and reports `migrated: true` while leaving the source file untouched until an explicit save; schema 9 and a missing step are refused with `unsupported: true` and no quarantine; a validation failure during load recovers from backup, while a validation failure during save raises before any write. A live lock makes save return False, a 60-second-old lock is reclaimed and removed. Migrations and validation are user callbacks; a raising callback is treated as corrupt only for the standard value/type/key failures, so genuine programmer errors outside that set still surface. `tests/test_persistence.py` pins all of these plus malformed wrappers, constructor validation and discovery.

### ADR-261: Deterministic cinematic camera paths
- **Date**: 2026-11-17
- **Status**: Accepted
- **Context**: The engine could shake a camera and attach overlay content, but it could not move a camera along authored timed keys: cutscenes, capture intros and AI evidence routes had to own a clock and duplicate spline and slerp code per game, with no guarantee that two runs sampled the same pose.
- **Decision**: Add keystone.camera_path with CameraKey(time, position, rotation, fov_y), CameraPose (forward, yaw, pitch, to_camera), CameraPath and CameraPathPlayer plus two reports. Keys start at time 0 with strictly increasing finite times; position follows a non-uniform Catmull-Rom spline, rotation slerps and the lens interpolates linearly. A looping path declares a duration beyond its last key so the spare span is the return leg from the last key to the first; tangents wrap across the seam, giving continuous position and velocity without a repeated key. Sampling wraps when looping and clamps otherwise. The player owns a clock with a positive speed, advance, seek and reset, clamps one-shot playback and exposes done; to_camera returns a new PerspectiveCamera and reuses only the base near/far, so shake, rigs and game pose ownership still compose. `--describe` reports capabilities.camera_path and camera_path_player; reports are schema 1 and JSON-safe.
- **Consequences**: A two-key path is linear; a bent three-key path matches the Catmull-Rom value; a quarter-turn key yields a 45-degree midpoint heading; lens keys interpolate; the loop seam stays continuous in position and velocity; open paths clamp and looping players wrap; speed, seek, reset and done behave; non-finite values, bad quats, out-of-range lenses, unsorted keys, missing loop durations and bad speeds are rejected; reports round-trip and discovery advertises both flags. No built-in scene uses a path, so the canonical --simulate hash and the 4899-byte reference PNG are unchanged. tests/test_camera_path.py pins all of it.

### ADR-262: Camera path documents and a .kpath library
- **Date**: 2026-11-17
- **Status**: Accepted
- **Context**: Camera paths existed only in memory: a tool or AI client could not save an authored cutscene move, hand it to another run, or recover a deleted route, so every project would rebuild path files and their validation.
- **Decision**: Add a schema-1 camera path document in keystone.camera_path: camera_path_to_dict writes schema, loop, keys (time, position, rotation as engine-order [x, y, z, w], fov_y) and a duration only for looping paths; camera_path_from_dict refuses unsupported schemas, unknown top-level or per-key fields, malformed number lists, non-finite values, bool times and a duration that contradicts the loop flag, and defaults an omitted rotation to identity and an omitted lens to 60 degrees. Add keystone.camera_path_library with CameraPathLibrary and CameraPathEntry over one directory of .kpath files: save, load, rename, duplicate, delete through the shared library trash, restore, per-entry summaries with duration, key count, loop and error, and stable listing order; names use the shared portable alphabet so a name cannot escape the directory, and writes are atomic without a .bak because a path is authored source, not a save game. --describe reports capabilities.camera_path_library.
- **Consequences**: One-shot and looping paths round-trip exactly, including sample poses; a minimal key defaults rotation and lens; schema 2, booleans as schema, unknown fields, bad lengths, booleans, infinities, out-of-range lenses and loop/duration disagreement are rejected; the library writes and reloads, lists entries in file-name order, reports corrupt, unsupported and invalid-name files per entry without failing the listing, refuses payload and name misuse before creating directories, and recovers deleted entries from trash without overwriting a live name. No built-in scene uses a path, so the canonical --simulate hash and the 4899-byte reference PNG are unchanged. tests/test_camera_path_library.py pins all of it.

### ADR-263: Camera path library in the editor API
- **Date**: 2026-11-17
- **Status**: Accepted
- **Context**: Camera paths could be saved to .kpath files from Python, but the editor and AI clients could not list, save, delete, restore or preview them, so the newest camera asset type stopped at the console boundary while clips, machines, materials and scenes were all authorable through /api/editor.
- **Decision**: Add save_camera_path, delete_camera_path, restore_camera_path and preview_camera_path and bump editor schema to 63. GameSession takes a camera_path_dir and builds a CameraPathLibrary, exposed in the editor document as camera_paths, trash.camera_paths, camera_path_preview and workspace.camera_path_dir; the CLI adds --camera-path-dir (default for --project: DIR/paths) and the serve/create_server factories pass it through. save_camera_path validates the schema-1 document through camera_path_from_dict before writing, restore answers 400 on a live-name collision, and preview_camera_path accepts a library name or an inline document (not both) plus a non-negative finite time, samples the pose and stores camera_path_preview with source, time, position, rotation, fov, yaw, pitch and the full path report. The missing-library failure names --camera-path-dir in its fix hint. The web schema lists examples and required fields for every new action and records schema 63.
- **Consequences**: Saving a path writes intro.kpath and reports key count, duration and loop state; a library preview samples the expected midpoint pose without adding an undo entry; an inline looping document previews at the wrapped time; delete moves the entry to trash and preview then answers 404; restore returns the entry and a repeated restore answers 404; a colliding restore answers 400; a malformed or non-object path, name-and-path preview, negative time and non-numeric time all answer 400; a session without the library answers 400 with --camera-path-dir in the fix. Every editor action still has a schema example and required-field list, so the coverage test passes. No scene, snapshot or render code changes, so the canonical --simulate hash and the 4899-byte reference PNG are unchanged. tests/test_web.py pins the lifecycle, validation and collision paths.

### ADR-264: Camera path editing in the console
- **Date**: 2026-11-18
- **Status**: Accepted
- **Context**: The editor API could save, delete, restore and preview camera paths, but a human had no way to load a saved document for editing or to see a sampled path pose in the viewport, unlike clips and state machines that already had console panels.
- **Decision**: Add the load_camera_path editor action (editor schema 64), returning camera_path_document with the entry name and its normalized schema-1 document, and expose it in the editor document. Add a console camera path panel with a document textarea, a library name input backed by a key/duration datalist, a preview time, and Load/Preview/Save/Delete/Restore buttons plus a state readout; Preview sends preview_camera_path and moves the scene view camera to the sampled pose by deriving an orbit bookmark from the pose position, yaw and pitch, so the console shows the authored camera at that moment without touching the scene, play state or undo history.
- **Consequences**: Loading a saved path fills the textarea with the normalized document (an omitted rotation becomes identity and an omitted lens 60 degrees); a blank or missing name answers 400 or 404; a session without the library answers 400 naming --camera-path-dir for both save and load; preview uses the name when present and the inline document otherwise, and the console switches to Scene view and applies the matching camera bookmark. Every editor action keeps a schema example and required-field list so the coverage test passes, and the static console test pins the new control ids and handler names. No scene, snapshot or render code changes, so the canonical --simulate hash and the 4899-byte reference PNG are unchanged.

### ADR-265: Authoring camera path keys from a live view
- **Date**: 2026-11-18
- **Status**: Accepted
- **Context**: Camera paths could be saved, previewed and loaded, but every key had to be typed as JSON with a quaternion, unlike animation clips that capture the current transform. Previewing a path also marked the scene dirty even though it never touches the scene, so the console reported unsaved changes after a read-only look.
- **Decision**: Add CameraKey.from_view(time, position, yaw, pitch, fov_y) and CameraKey.from_camera(time, camera), the inverse of CameraPose yaw/pitch, clamping pitch like PerspectiveCamera; add camera_key_from_dict and use it in camera_path_from_dict so one key parses through one validator. Add pure insert_camera_key(path or None, key, epsilon) and remove_camera_key(path, time, epsilon): insert starts a one-shot path when the first key lands at time 0, sorts keys, replaces within epsilon at the existing time so float noise cannot unanchor the first key, and refuses a looping key at or past the duration; remove deletes by time, returns removed 0 for a miss, and refuses to empty the path or drop the key at time 0. Editor schema 65 adds set_camera_path_key and remove_camera_path_key: set captures the scene camera when pose is omitted, or takes a pose with position plus a rotation quaternion or yaw/pitch plus optional fov_y, saves the library, reports camera_path_key (action, name, time, source, keys, replaced, removed, duration, loop) and refreshes camera_path_document; remove behaves the same without a pose. Add preview_camera_path, set_camera_path_key and remove_camera_path_key to the scene-neutral action set so library edits cannot mark the scene dirty. The console adds Set key from view and Remove key, sending the orbit camera position and yaw/pitch with the scene camera lens, and a key/removal readout.
- **Consequences**: A key captured from a camera samples back to the same yaw, pitch, position and lens; a bent key document round-trips; inserting sorts keys, replaces near-duplicates at the existing time, and respects loop durations; removing keeps one-shot durations and loop shape but refuses to unanchor or empty a path; editor set/remove author intro.kpath, report replaced and removed counts, refresh the document and reset it after another action; a new path at t>0, a pose without position, both rotation and yaw/pitch, unknown pose keys, boolean times and a missing library all answer 400 with a targeted fix; a missing path on remove answers 404; save, preview, key set and key removal keep scene_dirty false while a transform sets it. No scene, snapshot or render code changes, so the canonical --simulate hash and the 4899-byte reference PNG are unchanged. tests/test_camera_path.py and tests/test_web.py pin the helpers, actions and the dirty-state regression.

### ADR-266: Rename and duplicate camera paths from the editor
- **Date**: 2026-11-18
- **Status**: Accepted
- **Context**: CameraPathLibrary has supported rename and duplicate since it shipped, and state machines expose both through the editor API, but camera paths could only be renamed or copied by saving a fresh JSON document by hand; a cutscene fork therefore cost a manual rewrite of the whole path.
- **Decision**: Add rename_camera_path and duplicate_camera_path (editor schema 66), each taking a library name and a new_name and delegating to CameraPathLibrary.rename/duplicate so name validation, collision refusal and traversal guards stay in one place. A live target is mapped to 400 with a choose-another-name fix, a missing source to the existing 404 mapping, an identical duplicate to 400 with a choose-a-different-new_name fix, and an unchanged rename is a successful no-op. Both actions reload the resulting entry and refresh camera_path_document under its new name, keeping the console editing the moved or copied path. The console adds a New name input with Rename and Duplicate buttons next to the existing path controls, and the web schema carries an example and required-field list for both actions.
- **Consequences**: Renaming moves intro.kpath to opening.kpath, leaves the old file absent, lists only the new name and returns the document under it; renaming to the same name succeeds; duplicating writes opening-copy.kpath with content equal to the source and lists both entries in name order; a live target answers 400, an identical duplicate answers 400 naming the duplicate target, a missing source answers 404, a blank new_name and a traversal attempt answer 400 without writing outside the library, and a session without the library answers 400 naming --camera-path-dir. Every editor action keeps a schema example, so the coverage test passes, and the static console test pins the new ids and handler names. No scene, snapshot or render code changes, so the canonical --simulate hash and the 4899-byte reference PNG are unchanged. tests/test_web.py pins the lifecycle and validation paths.

### ADR-267: Play camera paths in the console
- **Date**: 2026-11-18
- **Status**: Accepted
- **Context**: The console could sample a single camera path pose and move the scene view camera to it, but an authored cutscene move could not be watched; animation clips already had a Play preview button, so a camera path required manual scrubbing through time values.
- **Decision**: Add a Play path/Pause path toggle to the console camera path panel. It reuses preview_camera_path, which already samples arbitrary times, so no editor action or schema changes. Playback mirrors the proven animation preview loop: a capped 33ms timer with a busy guard, elapsed time clamped to 0.2s per tick, and a per-tick preview request that re-applies the sampled pose through the existing camera bookmark helper. Looping paths wrap by their reported duration; one-shot paths advance to the duration, apply the final pose and stop; any editor action stops playback through the same stop hook that halts animation preview. The path state readout was extracted into renderCameraPathState so ticks can refresh it without re-rendering the hierarchy or overwriting the path JSON editor.
- **Consequences**: Play advances the time input and moves the scene view camera along the spline; Pause freezes the time and label; a two-key two-second path reaches time 2 and stops with the end pose applied; a looping path wraps instead of stopping; a missing name or invalid inline document surfaces the API's 400 through the shared error path; every editor action halts playback and resets the label. No server, schema, scene, snapshot or render code changes, so the canonical --simulate hash and the 4899-byte reference PNG are unchanged. The static console test pins the button id and the playback handler names.

### ADR-268: Camera paths drive deterministic capture routes
- **Date**: 2026-11-18
- **Status**: Accepted
- **Context**: Camera paths and capture routes are both engine strengths, but they could not compose: an authored cutscene move had no way to become an evidence artifact, and every game rebuilding per-frame staging would also repeat the 1/60 step convention and the near/far handling.
- **Decision**: Add camera_path_route(path, *, frames, name='camera-path', checkpoints=(), step=1/60) to evidence.py. It validates the path type and a positive finite step, delegates frame, name, ordering and bounds rules to Route, and builds a stage that samples the path at (frame - 1) * step and assigns pose.to_camera(scene.camera), which keeps the scene camera's near/far range while taking orientation, position and fov from the path. CameraPath.sample already wraps a looping path and clamps a one-shot path at its duration, so route length controls whether the move loops or holds. Without explicit checkpoints the route captures one final frame, the common case for a move; custom checkpoints pass through unchanged. The helper is exported from the package and documented in the evidence section of the AI guide.
- **Consequences**: A two-key path routed over 121 frames stages x=0 at frame 1, x=5 at frame 61, x=10 at frame 121 and holds x=10 past the duration while near/far stay 0.5 and 250; a looping path with a 3-second duration stages x=10 at frame 121, x=0 at frame 181 and an in-range x at frame 151; the default checkpoint is the final frame and custom names and checkpoints pass through; a non-CameraPath, a non-numeric step, a zero, negative, NaN or infinite step, a zero frame count, a past checkpoint, a duplicate label and a blank name are all refused with the existing Route or helper messages. A real headless capture of the route writes first and last images whose sha256 differ, proving the camera actually moved. No scene, snapshot or render path changed, so the canonical --simulate hash and the 4899-byte reference PNG are unchanged. tests/test_evidence.py pins the helper.

### ADR-269: Blend camera poses for cutscene transitions
- **Date**: 2026-11-18
- **Status**: Accepted
- **Context**: Cutscenes need smooth moves between two authored camera states, but the engine could only snap: camera paths interpolate between keys and CameraShaker composes offsets, yet nothing blended one pose into another. The camera-path evidence route also shipped without a discovery flag, so AI clients could not see it from --describe.
- **Decision**: Add CameraPose.blend(other, factor), which validates a CameraPose target and a finite factor in [0, 1], lerps position and vertical fov, and slerps the normalized orientations through Quat.slerp, which already flips a mirrored target onto the shortest arc. The result is a new frozen CameraPose, so the source pose is never mutated and the blend composes with CameraPose.to_camera, CameraShaker and camera paths. Add capabilities.camera_pose_blend and the previously missing capabilities.camera_path_route so --describe names both the blend primitive and the camera-path evidence route.
- **Consequences**: A blend at 0 returns the start pose exactly and at 1 the target; the midpoint of a 90-degree heading change is 45 degrees with the position and lens halfway; a mirrored quaternion target blends without spinning the long way; factors that are negative, above one, NaN, infinite or boolean and a non-pose target are refused; a blended pose builds a camera that keeps the base near/far while the source pose and its lens stay unchanged. --describe reports both new flags and the existing camera path flags. No scene, snapshot, render or console code changed, so the canonical --simulate hash and the 4899-byte reference PNG are unchanged. tests/test_camera_path.py and tests/test_evidence.py pin the blend and the discovery flags.

### ADR-270: Scrub camera paths on a console timeline
- **Date**: 2026-11-18
- **Status**: Accepted
- **Context**: The animation panel has a timeline slider, but camera paths only took a typed preview time, so reviewing a move meant repeated typing and the authored duration was invisible in the panel.
- **Decision**: Add a camera-path timeline range input that mirrors the animation scrub. Its maximum comes from camera_path_preview.path.duration once a preview exists, and its value follows the preview time. Dragging stops playback and writes the slider value into the preview time field; releasing previews that time through the existing preview_camera_path action, which also moves the scene view camera. Playback updates the slider with the clock so the three controls stay in sync. No editor action, schema, or server change is needed because preview_camera_path already samples arbitrary times.
- **Consequences**: Previewing a two-second path sets the slider maximum to 2; scrubbing to 1 and releasing previews the midpoint pose and readout; dragging stops an active playback; a missing name or invalid inline document surfaces the API's 400 through the shared preview path; before any preview the slider spans one second so it stays usable. No scene, snapshot or render code changes, so the canonical --simulate hash and the 4899-byte reference PNG are unchanged. The static console test pins the slider id and the sync handler.

### ADR-271: Pin the canonical simulation hash in tests
- **Date**: 2026-11-18
- **Status**: Accepted
- **Context**: Every delivery cites the 120-frame CubeDemo hash as evidence, but only manual CLI runs checked it; the test suite proved run-to-run determinism and left cross-change drift to review. The architecture table also still carried a stale basic Replay row and the README roadmap called the already-shipped post chain remaining work.
- **Decision**: Pin the canonical hash 772cac5232a0947b8f6d1914a5cf0cde as a commented constant in tests/test_headless.py and assert the 120-frame run returns it, so accidental simulation drift fails the ordinary test gate. Document the pin in the architecture testing note, remove the duplicate basic Replay row so the table names the CommandLog-based Replay implementation once, and rewrite the README roadmap sentence to say the post chain shipped after v0.45.0.
- **Consequences**: The full suite now fails if the canonical simulation hash changes, with the comment directing an intentional change to the constant and changelog. The architecture table lists Replay once. Cold-start readers of the roadmap no longer see a finished feature listed as remaining. No production code, scene, snapshot, render, console or API surface changed, so the canonical hash and the 4899-byte reference PNG stay exactly as pinned. The new test costs about 40ms, well inside the unit budget.

### ADR-272: Gate the documented canonical commands
- **Date**: 2026-11-18
- **Status**: Accepted
- **Context**: The kit warned that four agent-facing documented commands were not covered by any gate: describe, verify-determinism, expect-hash and headless rendering. Only manual runs and the unit tests touched them, so a broken CLI flag could ship under a green check.
- **Decision**: Add four project gates in .aikit/project.json: describe runs --describe; determinism runs --verify-determinism --frames 120; golden_hash runs --simulate --frames 120 --expect-hash with the same 772cac5232a0947b8f6d1914a5cf0cde constant pinned by tests/test_headless.py; headless renders one 64x48 no-UI frame to .git/keystone-gate-frame.png so the worktree stays clean while the documented CLI render path is exercised. The commands were each run manually first and exit 0; the whole set adds about three seconds. No production code changes.
- **Consequences**: aikit check keystone runs 10 gates: the original six plus describe, determinism, golden_hash and headless, all passing. The advisory list falls from ten to zero once the change is committed; the only intermediate warning was the expected uncommitted-change notice. A broken contract export, non-deterministic run, canonical hash drift or headless render failure now fails check directly rather than surviving on a manual review. The headless gate writes only inside .git and does not dirty the tree. The test suite still pins the same hash, so intentional simulation changes update one constant and one gate command together. The reference PNG used by manual evidence checks is untouched.

### ADR-273: Unify manifest asset registration policy for attach and validate
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: validate_project copied the game's already-attached assets into a fresh registry, then import_project_assets registered the same manifest ids again without replace=True, so every project with assets failed validation and export_project rejected it. The two-step test stayed green because its fixture declared no assets.
- **Decision**: import_project_assets takes a keyword-only replace flag, default False; attach keeps the duplicate-rejecting default and validate passes replace=True to refresh the copied records. import_project_asset (singular editor path) is unchanged.
- **Consequences**: Asset-bearing projects validate and export; the existing two-step test now uses an asset-bearing fixture and genuinely guards the collision. Intra-manifest duplicate ids are still rejected on the attach path; validate's clone still reports broken assets through its error loop.

### ADR-274: Cross-process determinism and honest evidence diffs
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: evidence._delta checked bool after bool.real had already converted True/False to 1/0, so boolean comparisons produced numeric deltas. verify_determinism ran both passes in one interpreter with a shared PYTHONHASHSEED, so hash-order dependence between sessions was invisible. The frame-report hash includes the image path but only internal ADRs recorded that.
- **Decision**: Reject bool on raw _delta inputs before extracting .real; add verify_determinism_across_processes(target, args, seeds) that spawns sys.executable with PYTHONHASHSEED in a copied env and compares JSON hashes; document the in-process limit and the artifact-path hash in README and AI_GUIDE.
- **Consequences**: Evidence diffs honour the boolean contract, replay guarantees can be checked across sessions, and the new helper is an integration-tier API with timeout and isolated environments. It is additive: verify_determinism and assert_deterministic keep their signatures and fast in-process behaviour.

### ADR-275: Structured errors and game-supplied pause-menu actions
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The CLI blamed the game factory for every pre-start failure, so a corrupt data file was reported with factory advice. PauseMenu items were fixed to RESUME/HIDE HUD/QUIT and apply_ui_action returned False for anything else, forcing games to bind RESTART to a raw key.
- **Decision**: Add KeystoneError(why, fix) in keystone.errors and let _start_failure_hint defer to it. Add an optional duck-typed game ui_actions() hook; Engine collects its MenuItem/2-tuple/3-tuple entries once at construction and appends them to DEFAULT_ITEMS, and apply_ui_action calls a game item's handler after the four built-ins.
- **Consequences**: Loaders can name the real cause and games can extend the pause menu without new required GameModule methods. Built-in actions keep precedence; existing menus and games are unchanged when no hook is present.

### ADR-276: Machine-diffable schema impact report
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: A consumer pinning EDITOR_SCHEMA_VERSION broke four times in under fifteen hours as camera-path actions were added. The versioning was correct but there was no generated data showing which actions or commits a pin change spans.
- **Decision**: Add keystone.schema_diff, which reads literal assignments from schema.py across git history and produces records of (version, previous, commit, date, added/removed actions); expose it as the schema --diff FROM TO subcommand and test the four historical bumps 63 to 66.
- **Consequences**: Consumers can update pins from a JSON report, a bump without an accurate table fails the contract test, and the diff range is exclusive of FROM and inclusive of TO so it reports exactly the bumps a pinned consumer must absorb. No existing schema version changes.

### ADR-277: Opt-in full-state replay hash
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The public GameModule snapshot is a progress record that deliberately omits RNG state, spawn queue, controller velocity and enemy cooldowns, so hash equality over snapshots cannot prove a replay reproduces the state that drives the simulation.
- **Decision**: Add keystone.testing.STATE_SECTIONS, state_hash(state), full_state_hash(game) and assert_full_state_deterministic. A game opts in by exposing full_state() with the four sections; only those sections are canonicalised and hashed, and presentation-only fields are ignored. snapshot() and existing hashes are unchanged.
- **Consequences**: Games gain a stronger, opt-in replay proof without breaking public snapshot pins. A missing section or an unencodable value fails loudly with Why:/Fix:, and a divergent full state raises AssertionError.

### ADR-278: Pin web dispatch order before splitting the monoliths
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: web/server.py and web/editor.py are 22 percent of the engine in two modules, but a resource split can silently reorder path dispatch and change 404/405 behaviour.
- **Decision**: Introduce ordered GET_ROUTES and POST_ROUTES tables, derive GET_PATHS from them, make ConsoleHandler consume the tables, and pin the exact order with a regression test.
- **Consequences**: Route order is an explicit, tested contract before any handler moves. The 121 web tests stay green, and later resource modules must preserve the table order rather than relying on source layout.

### ADR-279: Extract the scene inspector resource
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The /api/inspector handler is a self-contained scene-report resource inside the 3,616-line web/server.py, and a monolithic move would exceed the UI diff budget and hide a behaviour regression.
- **Decision**: Add keystone.web.scene_routes with SceneRoutesMixin and the unchanged inspector implementation plus its _enabled helper, as a first resource module. Wire it into GameSession in a following commit.
- **Consequences**: The resource is reviewable in isolation; the mixin has no server imports so no cycle is introduced. The 121 web tests remain the behaviour gate for the move.

### ADR-280: Extract the asset inventory resource
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The asset inventory and payload helpers are a cohesive resource inside the 3,338-line web/editor.py, but moving them together with their call-site rewiring exceeds the UI diff budget for one reviewed step.
- **Decision**: Add keystone.web.asset_routes with the unchanged texture-preview, asset-metadata, asset_entries, payload-id and payload helpers, then re-export them from editor.py in a following commit.
- **Consequences**: The asset resource is reviewable in isolation and adds no cycle: it imports only geometry, texture, prefab and png helpers. All 121 web tests remain the behaviour gate.

### ADR-281: Extract the camera-path authoring resource
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The camera-path actions and their pose validation are a cohesive resource inside the 3,516-line web/server.py, and a combined move would exceed the UI diff budget.
- **Decision**: Add keystone.web.camera_path_routes with the camera-key helper and a CameraPathRoutesMixin.camera_path_action method, then wire it into editor_action in a following commit.
- **Consequences**: The resource is reviewable in isolation; WebProblem is imported lazily inside the method to avoid a server import cycle. All 121 web tests remain the behaviour gate.

### ADR-282: Extract the project manifest resource
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The startup-scene and build actions are a cohesive project-manifest resource inside the 3,269-line web/server.py and need their own reviewable module.
- **Decision**: Add keystone.web.project_routes with ProjectRoutesMixin.project_action for set_startup_scene and build_project; wire it into editor_action in a following commit.
- **Consequences**: The project resource is isolated without a server import cycle: WebProblem is injected by the caller. All 121 web tests remain the behaviour gate.

### ADR-283: Extract asset-management actions
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The import, reload, forget and usage-report actions are a cohesive resource inside the 3,175-line web/server.py and need their own reviewable module.
- **Decision**: Add keystone.web.asset_actions_routes with AssetActionsRoutesMixin.asset_action and wire it into editor_action in a following commit; WebProblem is injected by the caller.
- **Consequences**: The resource is isolated without a server import cycle, and all 121 web tests remain the behaviour gate.

### ADR-284: Extract the animation-key resource
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The animation keyframe helpers are a cohesive resource inside the 3,195-line web/editor.py and need their own reviewable module.
- **Decision**: Add keystone.web.animation_routes with the keyframe validators and set/remove/count helpers, then re-export the three public helpers from editor.py in a following commit.
- **Consequences**: The resource is isolated without a cycle; a local finite-array validator avoids importing editor.py back. All 121 web tests remain the behaviour gate.

### ADR-285: Extract prefab-override path and field helpers
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The prefab override path resolution and field-copy helpers are a self-contained part of the 3,057-line web/editor.py and depend only on Node and Transform.
- **Decision**: Add keystone.web.prefab_override_routes with _node_path, _follow_path and _copy_node_field, and have editor.py import them for the remaining override resolution and apply/revert functions.
- **Consequences**: The override resource is isolated without an editor import cycle; all 121 web tests remain the behaviour gate. The larger baseline/capture/apply override functions remain in editor.py for a later slice.

### ADR-286: Extract the scene-group resource
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The scene-group clone, add, unload and save helpers are a cohesive part of the 2,985-line web/editor.py and need their own reviewable module.
- **Decision**: Add keystone.web.scene_group_routes with the scene-group helpers, then re-export the four public names from editor.py in a following commit.
- **Consequences**: The resource is isolated without an editor import cycle; all 121 web tests remain the behaviour gate.

### ADR-287: Extract the selection resource
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The selection resolution, property/transform setters and summary helpers are a cohesive part of the 2,799-line web/editor.py and need their own reviewable module.
- **Decision**: Add keystone.web.selection_routes with the selection helpers and re-export the public setters and summary from editor.py; editor helpers are imported lazily inside the two setters to avoid a module import cycle.
- **Consequences**: The resource is isolated while preserving the public editor API; all 121 web tests remain the behaviour gate.

### ADR-288: Extract the scene history resource
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The bounded undo/redo history class is a cohesive part of the 2,691-line web/editor.py and needs its own reviewable module.
- **Decision**: Add keystone.web.history_routes with EditorHistory and its entry type; inject the snapshot helpers from editor.py after import to avoid a module cycle.
- **Consequences**: The history resource is isolated while preserving the editor import path; all 121 web tests remain the behaviour gate.

### ADR-289: Extract prefab override apply helpers
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The override capture/apply helpers are a cohesive part of the 2,594-line web/editor.py and need their own reviewable module.
- **Decision**: Add keystone.web.prefab_apply_routes with the capture, apply and baseline-field helpers; inject editor helpers as public names to avoid a module cycle.
- **Consequences**: The resource is isolated while preserving the editor import path; all 121 web tests remain the behaviour gate.

### ADR-290: Extract prefab override document and verdict helpers
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The override document, refresh and apply/revert functions are a cohesive part of the 2,423-line web/editor.py and need their own module.
- **Decision**: Add keystone.web.prefab_verdict_routes with the override document, refresh and verdict helpers; inject lookup/apply helpers from editor.py after import to avoid a module cycle.
- **Consequences**: The resource is isolated while preserving the editor import path; all 121 web tests remain the behaviour gate.

### ADR-291: Extract transform math helpers
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The parent-inverse and group-transform math helpers are a cohesive part of the 2,181-line web/editor.py and need their own module.
- **Decision**: Add keystone.web.transform_math_routes with the pure transform math helpers and have the remaining selection transform code import them.
- **Consequences**: The resource is isolated without an editor import cycle; all 121 web tests remain the behaviour gate.

### ADR-292: Extract scene settings validation helpers
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The scene-settings validation and document helpers are a cohesive part of the 2,037-line web/editor.py and need their own module.
- **Decision**: Add keystone.web.scene_settings_routes with the finite-array, transform, camera and scene-settings document helpers, then rewire editor.py in a following commit.
- **Consequences**: The resource is isolated without a cycle; all 121 web tests remain the behaviour gate.

### ADR-293: Extract the set_scene mutation helper
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The set_scene mutation helper is a 290-line function inside web/editor.py and needs its own reviewable module.
- **Decision**: Add keystone.web.scene_mutation_routes with set_scene and a compact environment-key constant, importing validation helpers from scene_settings_routes.
- **Consequences**: The mutation resource is isolated without a cycle; all 121 web tests remain the behaviour gate.

### ADR-294: Extract the node authoring resource
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The node create/edit/component helpers are a cohesive 241-line part of web/editor.py and need their own module.
- **Decision**: Add keystone.web.node_authoring_routes with the node authoring helpers; inject prefab_instance_roots from editor.py to avoid a cycle.
- **Consequences**: The resource is isolated while preserving the editor import path; all 121 web tests remain the behaviour gate.

### ADR-295: Extract component schema and node snapshot helpers
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The component-schema and node-snapshot helpers are a cohesive part of web/editor.py and need their own module.
- **Decision**: Add keystone.web.component_snapshot_routes with the schema description, payload clearing/counting/rebinding and node snapshot helpers.
- **Consequences**: The resource is isolated without a cycle; all 121 web tests remain the behaviour gate.

### ADR-296: Extract scene snapshot and history label helpers
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The scene snapshot/restore and history label helpers are a cohesive part of web/editor.py and need their own module.
- **Decision**: Add keystone.web.scene_history_routes with those helpers, reusing node snapshot primitives from component_snapshot_routes.
- **Consequences**: The resource is isolated without a cycle; all 121 web tests remain the behaviour gate.

### ADR-297: Extract prefab save and instance authoring helpers
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The prefab save/insert/revert/apply helpers are a cohesive part of web/editor.py and need their own module.
- **Decision**: Add keystone.web.prefab_instance_routes with those helpers; inject seed_instance_baselines from editor.py after import.
- **Consequences**: The resource is isolated without a cycle; all 121 web tests remain the behaviour gate.

### ADR-298: Extract prefab baseline helpers
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The prefab baseline and override-id helpers are a cohesive part of web/editor.py and need their own module.
- **Decision**: Add keystone.web.prefab_baseline_routes with those helpers; inject prefab_instance_roots from editor.py after import.
- **Consequences**: The resource is isolated without a cycle; all 121 web tests remain the behaviour gate.

### ADR-299: Extract editor document builders
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The editor hierarchy document builders are a cohesive part of web/editor.py and need their own module.
- **Decision**: Add keystone.web.editor_document_routes with the component/node/editor document builders.
- **Consequences**: The resource is isolated without a cycle; all 121 web tests remain the behaviour gate.

### ADR-300: Extract selection edit actions
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The selection transform/toggle/delete functions are a cohesive part of web/editor.py and need their own module.
- **Decision**: Add keystone.web.selection_edit_routes with those functions; inject lookup and math helpers from editor.py after import.
- **Consequences**: The resource is isolated without a cycle; all 121 web tests remain the behaviour gate.

### ADR-301: Extract asset reload and scene validation helpers
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The last two editor.py helpers are a cohesive part of the module and need their own resources.
- **Decision**: Add keystone.web.asset_reload_routes and keystone.web.scene_validation_routes.
- **Consequences**: All editor.py resources are now extracted; all 121 web tests remain the behaviour gate.

### ADR-302: Extract state machine editor actions
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The state-machine action branches are a cohesive part of the large GameSession.editor_action chain and need their own mixin.
- **Decision**: Add keystone.web.state_machine_routes with StateMachineRoutesMixin; WebProblem and scene are passed by the caller.
- **Consequences**: The resource is isolated without a cycle; all 121 web tests remain the behaviour gate.

### ADR-303: Extract material editor actions
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The material action branches are a cohesive part of the large editor_action chain and need their own mixin.
- **Decision**: Add keystone.web.material_routes with MaterialRoutesMixin; WebProblem and scene passed by caller, find_node injected.
- **Consequences**: Resource isolated without cycle; all 121 web tests remain the behaviour gate.

### ADR-304: Extract scene library editor actions
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The scene-library action branches are a cohesive part of the large editor_action chain and need their own mixin.
- **Decision**: Add keystone.web.scene_library_routes with SceneLibraryRoutesMixin; WebProblem and scene passed by caller, find_node injected.
- **Consequences**: Resource isolated without cycle; all 121 web tests remain the behaviour gate.

### ADR-305: Extract animation library editor actions
- **Date**: 2026-11-19
- **Status**: Accepted
- **Context**: The animation-library branches are a cohesive part of editor_action and need their own mixin.
- **Decision**: Add keystone.web.animation_library_routes with AnimationLibraryRoutesMixin; WebProblem/scene passed, find_node injected.
- **Consequences**: Resource isolated without cycle; 121 web tests remain the behaviour gate.

### ADR-306: Extract prefab library editor actions
- **Date**: 2026-11-20
- **Status**: Accepted
- **Context**: The prefab-library branches are a cohesive part of editor_action and need their own mixin.
- **Decision**: Add keystone.web.prefab_library_routes with PrefabLibraryRoutesMixin; WebProblem and scene passed, find_node injected.
- **Consequences**: Resource isolated without cycle; 121 web tests remain the behaviour gate.

### ADR-307: Extract tilemap and navgrid editor actions
- **Date**: 2026-11-20
- **Status**: Accepted
- **Context**: The tilemap/navgrid branches are a cohesive part of editor_action and need their own mixin.
- **Decision**: Add keystone.web.navigation_routes with NavigationRoutesMixin; WebProblem and scene passed by caller.
- **Consequences**: Resource isolated without cycle; 121 web tests remain the behaviour gate.

### ADR-308: Extract play-mode editor actions
- **Date**: 2026-11-20
- **Status**: Accepted
- **Context**: The play-mode branches are a cohesive part of editor_action and need their own mixin.
- **Decision**: Add keystone.web.play_mode_routes with PlayModeRoutesMixin; scene passed by caller.
- **Consequences**: Resource isolated without cycle; 121 web tests remain the behaviour gate.

### ADR-309: Extract preview editor actions
- **Date**: 2026-11-20
- **Status**: Accepted
- **Context**: The animation/blend preview branches are a cohesive part of editor_action and need their own mixin.
- **Decision**: Add keystone.web.preview_routes with PreviewRoutesMixin; WebProblem and scene passed by caller.
- **Consequences**: Resource isolated without cycle; 121 web tests remain the behaviour gate.

### ADR-310: Extract node editing editor actions
- **Date**: 2026-11-20
- **Status**: Accepted
- **Context**: The node-editing branches are a cohesive part of editor_action and need their own mixin.
- **Decision**: Add keystone.web.node_edit_routes with NodeEditRoutesMixin; WebProblem/scene passed, lookup and lock helpers injected.
- **Consequences**: Resource isolated without cycle; 121 web tests remain the behaviour gate.

### ADR-311: Restore the Rust verification baseline and persistent editor deltas
- **Date**: 2026-11-25
- **Status**: Accepted
- **Context**: The project gate still invoked the removed Python package, its README and tree documented deleted Python paths, three Rust files carried UTF-8 BOMs, and the debug editor transition test exceeded its ten-second budget because every add cloned the full scene.
- **Decision**: Make Cargo the canonical test/build contract, pin the observed Rust trace hash, describe the CLI as the current UI surface, repair encoding and timeout hygiene, and replace whole-scene editor clones with a bounded persistent scene-delta chain that materializes on read. Keep all existing editor event semantics and assertions.
- **Consequences**: The project gate now exercises the shipped Rust engine and release build. The editor regression drops from about 9.90 seconds to 0.25 seconds for seven tests, including 2,000 immutable additions, delta compaction and undo checks. Existing opaque rendering and simulation behavior remain unchanged; the Rust module map stays in RUST.md while the generated AST map indexes the remaining Python verifier.

### ADR-312: Add backward-compatible authored material opacity
- **Date**: 2026-11-25
- **Status**: Accepted
- **Context**: Transparent surfaces could not be authored or persisted: Material had no opacity field, scene and material-library JSON dropped alpha, material graphs could not express it, content digests ignored it, and glTF import discarded baseColorFactor alpha and alphaMode.
- **Decision**: Add Material.opacity with a validating with_opacity builder while preserving Material::new. Serialize opacity only when it differs from the legacy opaque value, default missing values to 1, include non-opaque values in content digests, expose opacity in material graphs/library entries/report schema, and map glTF OPAQUE, BLEND and MASK to validated opacity.
- **Consequences**: Existing opaque JSON payloads, schema-1 files, parity vectors and the default material digest remain unchanged. Transparent materials round-trip with distinct content identities; invalid opacity and unsupported glTF alpha modes fail at the boundary. Rendering consumption is a separate milestone, so this commit does not claim that GPU or CPU pixels already blend transparency.

### ADR-313: Render authored transparency in the deterministic software path
- **Date**: 2026-11-25
- **Status**: Accepted
- **Context**: Material opacity was persisted but both Engine capture and gpu::Renderer still rasterized every mesh as opaque, so transparent materials had no visible effect and hierarchy order could not express layered transparency.
- **Decision**: Add validated integer-alpha triangle blending that tests opaque depth without writing transparent depth. Collect visible meshes with world matrices, render all opaque draws first, sort transparent draws far-to-near by camera distance with hierarchy order as the deterministic tie-breaker, and share that path between Engine capture and gpu::Renderer. Keep the existing opaque rasterization branch and simulation state unchanged.
- **Consequences**: Transparent materials now affect CPU-rendered pixels, zero opacity is invisible, opaque geometry blocks transparent geometry behind it, and reversing hierarchy order does not change non-tied transparent layers. Six pixel-level integration tests pass and the full default suite stays green. Sorting is per mesh rather than per triangle, so intersecting transparent meshes remain a documented limitation; optional wgpu pipelines still require separate opacity forwarding.

### ADR-314: Gate the Rust CLI with dogfooding and align device documentation
- **Date**: 2026-11-25
- **Status**: Accepted
- **Context**: Keystone had no project-owned dogfood lane, and GPU_PARITY, RUST and CHANGELOG still described the removed Python package or denied the now-implemented wgpu/shader/audio/window tiers. Transparency documentation also needed to distinguish the deterministic CPU path from optional hardware pipelines.
- **Decision**: Add tests/dogfood.rs as a project gate. It runs the real binary with closed stdin, exercises describe, deterministic simulation and headless PNG output in a temporary directory, compares fresh-process traces, and checks hostile input for Why/Fix diagnostics. Correct the Rust dependency, version, device-tier and transparency documentation without claiming wgpu opacity support.
- **Consequences**: Every project check now includes golden-path and hostile-input CLI evidence in addition to unit/integration tests. Documentation names the current Cargo/Rust architecture and optional features accurately. The dogfood suite creates no repository artifacts and leaves simulation hashes and rendering behavior unchanged.

### ADR-315: Measure wgpu draw time before synchronous readback
- **Date**: 2026-11-25
- **Status**: Accepted
- **Context**: The full-feature suite failed five 1080p paths even though 320x240 passed. gpu_time_ms submitted its end timestamp only after the render closure returned, but each closure blocks on texture readback and CPU pixel conversion, so the reported GPU interval included host-side work and queue idle time. A host-delay regression also showed the public helper accepted uninstrumented closures.
- **Decision**: Create a per-measurement timestamp scope and have every device render method write both timestamps inside its render pass, around the draw commands. Apply the queue timestamp period, resolve and map only after rendering, reject closures that never emit both timestamps, and serialize concurrent measurements. Keep the 16.67 ms median/p90 assertion unchanged.
- **Consequences**: The full `cargo test --quiet --features full` suite passes, including all eight paths at 1080p and 320x240; the isolated 1080p medians range from 0.003 ms to 0.254 ms. Two new contracts prove host delay after submission does not enter GPU time and uninstrumented closures fail. This changes gpu_time_ms measurement semantics and documentation, not rendered pixels or simulation state.

### ADR-316: Forward authored opacity through wgpu unlit and lit scene paths
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: Material opacity was authored and CPU-rendered, but wgpu scene/lit shaders forced alpha 1 and their pipelines disabled blending. Multi-node draws also reused one uniform offset, so the last node's color could leak into earlier draws.
- **Decision**: Add a second alpha-blended pipeline with depth writes disabled, forward Material.opacity through lit WGSL color alpha, partition visible nodes into opaque and far-to-near transparent lists, and use aligned dynamic uniform offsets for every scene/lit draw. Keep opaque draws on the existing pipeline and leave PBR, content and shadowed GPU paths explicitly out of scope.
- **Consequences**: Four hardware tests pass: unlit and lit transparency are order-independent, zero opacity is invisible, invalid opacity is rejected, and adjacent opaque nodes retain distinct uniforms. Existing GPU device tests and timestamp budgets stay green. Transparent sorting remains per mesh, so intersecting transparent meshes remain a documented limitation.

### ADR-317: Forward opacity through the wgpu PBR scene path
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: PBR was the flagship remaining opaque GPU scene path. Its 128-float uniform block had an unused exposure.w component, and render_scene_pbr already used aligned dynamic offsets, so transparency could be added without a layout migration.
- **Decision**: Add validated Surface.opacity defaulting to 1, derive it from Material, pack it into PbrUniforms slot 59, return it from the PBR WGSL fragment, and partition PBR nodes into opaque and far-to-near transparent draws using the existing blended no-depth-write pipeline. Preserve Surface::new, PbrUniforms::new and the 128-float pack length.
- **Consequences**: Offline PBR parity now pins default/transparent/invalid opacity and the reserved slot. A fifth hardware test proves far PBR layers contribute through alpha with order-independent output. Existing PBR tests and opaque pixels remain compatible; content and shadowed wgpu paths are still explicitly opaque.

### ADR-318: Add transparency to textured-content and shadowed wgpu paths
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: Unlit, lit and PBR wgpu paths already forwarded opacity, but content and shadowed renders still forced alpha 1. Content also used one merged 8-float opaque batch, so per-node transparency required a separate geometry path rather than changing established opaque pixels.
- **Decision**: Keep the original content opaque shader/buffer layout unchanged and add a separate 9-float transparent batch with material opacity multiplied by texture alpha. Sort transparent content nodes far-to-near, draw them with alpha blending and no depth writes, and add equivalent blended hard/soft shadowed pipelines that consume color alpha. Validate opacity before encoding and skip zero-opacity nodes.
- **Consequences**: Eight hardware opacity contracts pass across all wgpu scene paths, including order-independent content/shadow blending and zero/invalid opacity. The existing authored-content visibility/animation test and GPU timestamp budgets remain green. Content transforms stay out of this change to preserve its established local-space batch behavior; intersecting transparent meshes remain a per-mesh sorting limitation.

### ADR-319: Add deterministic friction and revolute joints
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: The rigid-body solver handled normal contact impulses but had no surface friction, angular velocity or mechanism constraints, so sliding and connected bodies could not be modeled deterministically.
- **Decision**: Add optional PhysicsBody friction defaulting to zero and apply Coulomb tangential impulses capped by the normal impulse. Add AngularVelocity and RevoluteJoint components; solve joints after contacts in entity order by aligning anchors, cancelling relative anchor velocity and removing relative angular velocity perpendicular to the hinge axis. Use shape-derived isotropic inertia and report solved joints.
- **Consequences**: Eight integration tests cover friction cancellation/limits/energy, invalid coefficients, anchor convergence, static anchors, relative velocity locking, axial spin preservation, determinism and invalid axes. Existing constructors and frictionless behavior remain compatible. The solver does not yet integrate orientation or model full inertia tensors, so revolute behavior is a constrained point-mass approximation.

### ADR-320: Integrate rigid-body orientation and world-space revolute joints
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: Revolute joints constrained local-space anchors and a fixed local axis while AngularVelocity never changed body orientation, so rotating mechanisms remained a point-mass approximation.
- **Decision**: Add an Orientation quaternion component, integrate finite dynamic-body angular velocity with normalized quaternion multiplication each fixed step, and solve revolute constraints using orientation-rotated anchor offsets and hinge axes. Missing orientation defaults to identity for compatibility; invalid orientation is skipped rather than silently normalized.
- **Consequences**: Five new tests cover deterministic 180-degree rotation, static/zero-spin stability, world-space anchor alignment, body-rotated hinge axes and invalid-orientation rejection. Existing friction/joint tests remain green. Full inertia tensors and orientation-aware collision response remain future work.

### ADR-321: Add deterministic netcode protocol and lockstep transport
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: Keystone had only an editor HTTP JSON API and no game-network packet format, UDP adapter or deterministic multiplayer command scheduler, so remote simulation could not share the engine's fixed-step replay contract.
- **Decision**: Add a std-only netcode module with a versioned CRC32-checked binary Packet format, bounded payloads, nonblocking UdpTransport and a LockstepServer that assembles ticks only from complete registered-client input sets. Reject conflicting duplicates, late/future ticks, unknown clients and oversized queues; keep prediction, interpolation and reconnection explicitly out of scope.
- **Consequences**: Six integration tests cover every packet variant, corruption/truncation/version/size rejection, deterministic client ordering, duplicate/conflict handling, queue horizons, client removal and real loopback UDP exchange. Single-player simulation and existing hashes remain unchanged.

### ADR-322: Add bounded authoritative snapshot replication
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: Keystone could exchange opaque Snapshot packets but had no typed state codec, retained client history, deterministic interpolation, initial synchronization or per-client reliable-delivery tracking, so packet loss and jitter prevented authoritative multiplayer rendering.
- **Decision**: Add netcode::replication with finite f64 snapshot payloads inside the existing Packet::Snapshot format, bounded out-of-order SnapshotHistory interpolation, SnapshotClient packet ingestion, and ReplicationServer publication with late-client initial snapshots, independent unacknowledged sets, contiguous acknowledgement frontiers and explicit oldest-first retransmission. Servers require increasing ticks from zero; histories and delivery sets expire together.
- **Consequences**: Twelve integration contracts cover payload limits and finite-value validation, out-of-order history, gaps and shape mismatch, late registration, deterministic interpolation, per-client acknowledgements, retransmission, eviction, client limits and real loopback UDP snapshot/Ack exchange. The existing packet wire format and single-player hashes remain unchanged; prediction, entity delta compression, authentication and reconnection remain future work.

### ADR-323: Add deterministic client prediction and reconciliation
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: Snapshot replication corrected clients only after authority arrived, leaving local input visually delayed and providing no deterministic way to replay unacknowledged commands after a correction or resend inputs lost over UDP.
- **Decision**: Add netcode::prediction with a pure game-supplied Predictor trait and PredictionClient. Each accepted input predicts exactly one tick, emits an existing Packet::Input with monotonic sequence, and remains in a bounded tick-ordered history. Newer authoritative snapshots transactionally replay all unconfirmed inputs; stale snapshots are ignored, duplicates are idempotent and conflicts or invalid transitions fail without mutation. Pending inputs are exposed in tick order for redundant resend.
- **Consequences**: Eight integration contracts cover ordered packet generation, deterministic two-client replay, stale/duplicate/conflicting authority, server-ahead snaps, bounded horizons, tick exhaustion, invalid predictor output, transactional submit/replay failures, shape changes, oversized payloads and pending-input resend. Existing packet formats and single-player hashes remain unchanged; visual correction smoothing, server input authentication and reconnection remain future work.

### ADR-324: Derive rigid-body inertia tensors from collision shapes
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: PhysicsBody used one scalar inverse inertia for all shapes and angular impulses, so solid boxes behaved isotropically and revolute constraints ignored orientation-dependent inertia.
- **Decision**: Expose local inertia diagonals for solid spheres and boxes, reject non-finite or non-invertible dynamic inertia at construction, and apply inverse inertia as R * D^-1 * R^T using normalized body orientation. Revolute joints now solve perpendicular relative angular velocity in a deterministic orthonormal hinge basis with the combined world-space inverse inertia; anchor angular impulses use the same tensor. Existing contact and friction solvers remain unchanged.
- **Consequences**: Seven integration contracts pin sphere/box formulas, zero static inertia, overflow rejection, rotated inverse inertia, invalid inputs, anisotropic hinge cancellation and deterministic replay. Existing friction, joint and orientation contracts remain green. Contact impulses are still center/linear and box narrowphase remains AABB-based, so orientation-aware collision geometry and angular contact response remain future work.

### ADR-325: Add orientation-aware primitive narrowphase
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: Collider::Box geometry ignored Orientation and used world-axis overlaps, so rotated boxes produced false contacts, sphere/box normals ignored local faces, and invalid orientations were silently treated as identity.
- **Decision**: Convert sphere/box relative positions into normalized box-local space, clamp to half extents and rotate the separation normal back to world space with a deterministic nearest-face fallback for contained centers. Replace box/box AABB overlap with deterministic 15-axis SAT over both face-axis sets and normalized edge cross products, selecting the minimum overlap and orienting it from A to B. Missing orientation remains identity; invalid orientation skips oriented narrowphase. Identity boxes retain positive-axis tie breaking and the existing solver remains unchanged.
- **Consequences**: Six integration contracts cover thin rotated face normals in both pair orders, AABB-false-positive separation, minimum-SAT separation direction, identity tie-breaking and invalid-orientation rejection. Existing physics unit, friction, orientation and inertia contracts remain green. Contact response is still center/linear with one normal rather than a multi-manifold angular contact solver.

### ADR-326: Apply angular response at deterministic contact points
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: Normal contact impulses used only center-relative linear velocity and inverse mass, so off-center collisions could not spin bodies and ignored rotational effective mass even though world inertia tensors were available.
- **Decision**: Extend private narrowphase results with a deterministic point: sphere surface toward the other body, sphere/box surface along the corrected normal, and the midpoint of oriented-box support points with orthogonal support ties centered. Solve normal closing speed at that point using inverse mass plus both lever-arm/world-inertia terms, then apply equal and opposite linear and angular impulses. Static bodies contribute zero inverse inertia and receive no spin. Keep positional correction, pair ordering and the verified linear Coulomb friction calculation unchanged.
- **Consequences**: Five integration contracts cover off-center spin and zero contact normal speed, static-body torque invariance, centered no-spin behavior, kinetic-energy non-injection and deterministic replay. Existing physics unit, friction, orientation, inertia and oriented-narrowphase contracts remain green. The solver still uses one point per pair, no persistent manifold and no angular friction impulse.

### ADR-327: Add revolute motors and signed angular limits
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: Revolute joints constrained anchors and perpendicular spin but could not drive mechanisms or enforce an authored hinge range, and the solver had no fixed-step axial actuator path.
- **Decision**: Add optional validated RevoluteMotor and RevoluteLimits configuration to RevoluteJoint without changing default behavior. Motors target relative angular velocity with impulses capped by max_torque * fixed dt. Limits use signed relative quaternion swing in [-PI, PI], recover outside the range with bounded speed, cancel outward boundary velocity and run after the motor so hard limits win. Both use the combined world-space inverse inertia along the hinge axis.
- **Consequences**: Eight integration contracts cover configuration validation, target reaching, torque/dt caps, dynamic-body sharing, upper/lower recovery, boundary override and deterministic replay. Existing joint, orientation and inertia contracts remain green. Limits are single-turn signed ranges; persistent multi-turn state, joint springs and break thresholds remain future work.

### ADR-328: Add revolute springs and breakable joints
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: Revolute joints could be motor-driven and range-limited but had no passive angular return or destructive failure path for authored mechanisms.
- **Decision**: Add optional validated RevoluteSpring target/stiffness/damping/max-torque configuration and a break_torque threshold. Springs use wrapped signed angle error and relative angular damping, clamp torque, and apply an axial impulse through world inverse inertia. Anchor, hinge, motor, spring and limit impulses are checked as impulse magnitude divided by fixed dt; exceeding break torque removes only the RevoluteJoint component before applying that breaking impulse. Defaults remain inert.
- **Consequences**: Eight integration contracts cover validation, angle return, damping, torque caps, spring and motor overload removal, sub-threshold integrity and deterministic replay. Existing motor, limit and joint contracts remain green. Break load is per-step rather than accumulated fatigue, and springs/limits remain single-turn signed configurations.

### ADR-329: Add deterministic prediction correction smoothing
- **Date**: 2026-11-26
- **Status**: Accepted
- **Context**: Prediction reconciled authoritative snapshots instantly, causing visible state snapping even though the simulation timeline was deterministic.
- **Decision**: Add optional PredictionClient smoothing. On reconciliation, store the render-only difference between the previous predicted state and the replayed state; render_state applies that correction to the new predicted values, and decay_correction multiplies it by an explicit [0, 1] factor. Default zero smoothing preserves instant snap and never changes confirmed state, predicted simulation or input history.
- **Consequences**: Five integration contracts cover factor validation, unchanged default behavior, visible correction decay, zero smoothing and deterministic replay across clients. Existing prediction contracts remain green. Smoothing is render-only and has no wall-clock component.

### ADR-330: Add deterministic reconnect sessions
- **Date**: 2026-11-27
- **Status**: Accepted
- **Context**: Netcode could welcome new clients and assemble lockstep ticks but had no way to preserve identity, reject ahead-of-server resumes or expire abandoned sessions after transport loss.
- **Decision**: Bump the binary protocol to version 2 and add checksummed Resume/Resumed packet variants. Add a bounded SessionRegistry with deterministic splitmix reconnect tokens, simulation-tick leases, heartbeat extension, monotonic server tick tracking and acknowledged-tick resume. Unknown or expired tokens return no session, client-ahead ticks fail, and registry/token maps stay capped. Tokens are stable identifiers rather than cryptographic authentication.
- **Consequences**: Eight integration contracts cover packet round trips, deterministic identity, acknowledged-tick resume, unknown/expired/ahead rejection, heartbeat extension, capacity/configuration bounds, token determinism and real loopback Resume/Resumed exchange. Existing netcode, replication and prediction contracts remain green. Authenticated matchmaking and snapshot-based resynchronization remain future work.

### ADR-331: Rebuild retained snapshots during reconnect
- **Date**: 2026-11-27
- **Status**: Accepted
- **Context**: Reconnect tickets exposed acknowledged and server ticks, but clients had no transactional way to reconstruct the missing authoritative range or verify continuity before resuming.
- **Decision**: Add ReplicationServer::resync_snapshots for an inclusive bounded retained range. It validates client identity and horizon, builds every packet before mutating delivery state, rejects missing retained ticks without partial delivery, and marks rebuilt packets unacknowledged. Add SnapshotClient::missing_ticks for bounded inclusive gap detection over retained history.
- **Consequences**: Five integration contracts cover ordered rebuild and delivery tracking, transactional missing-tick rejection, horizon/unknown-client validation, client gap detection and reconnect-ticket-to-snapshot continuity. Existing replication and reconnect suites remain green. Full state resynchronization still depends on the retained numeric snapshot history.

### ADR-332: Add deterministic sparse snapshot deltas
- **Date**: 2026-11-27
- **Status**: Accepted
- **Context**: Authoritative snapshots encoded every numeric value on every tick, wasting payload capacity and bandwidth when world state changes sparsely.
- **Decision**: Bump the network protocol to version 3 and add a distinct checksummed SnapshotDelta packet. Delta payloads carry a base tick, value count and sorted unique sparse index/f64 changes. SnapshotCompressor emits a delta only when it is strictly smaller than the full snapshot, otherwise sends the existing full Snapshot packet. SnapshotClient reconstructs deltas only from retained matching bases and validates tick progress, shape, bounds, finiteness and ordering.
- **Consequences**: Nine integration contracts cover sparse and zero-change deltas, full fallback including oversized sparse encodings, shape changes, tick ordering, packet round trips, malformed payloads, base validation, missing bases and loopback UDP reconstruction. Existing raw snapshot, replication, reconnect and resync contracts remain green. Deltas preserve exact f64 bits rather than quantizing state.

### ADR-333: Integrate per-client compression into replication delivery
- **Date**: 2026-11-27
- **Status**: Accepted
- **Context**: Protocol-v3 delta encoding existed, but ReplicationServer still created one full packet for every client, so authoritative traffic did not benefit from sparse snapshots.
- **Decision**: Add opt-in ReplicationServer::with_compression. Each ClientDelivery owns an independent SnapshotCompressor. Initial and late-join packets establish that client's baseline; subsequent publish calls emit SnapshotDelta only when smaller. Reconnect resync deliberately sends full packets and rebuilds the compressor baseline through the resent range. Default full delivery and full retransmission remain unchanged.
- **Consequences**: Five integration contracts cover unchanged default delivery, sparse server output, late-registration baselines, full resync reset and compressor isolation across client removal/rejoin. Existing delta, replication and resync suites remain green. Retained history and acknowledgements continue to store exact full snapshots.

### ADR-334: Authenticate network packets with HMAC-SHA256
- **Date**: 2026-11-27
- **Status**: Accepted
- **Context**: CRC-protected packets detect corruption but do not prove sender identity and can be replayed by an on-path or hostile client.
- **Decision**: Add an optional std-only HMAC-SHA256 wrapper around framed packets. Sealed frames carry a key id, monotonic sequence, inner packet and 32-byte tag authenticating the complete signed header and inner packet. Receivers verify key id, frame bounds, constant-time tag equality and a bounded 64-sequence replay window before decoding the original packet. Add authenticated raw UDP send/receive methods and a wrapper transport without changing unauthenticated protocol frames.
- **Consequences**: Six integration contracts pin the standard HMAC vector, sealed round trips, tampered/wrong-key/unknown-key rejection, replay and stale-sequence rejection, bounded replay state and loopback authenticated UDP. Existing netcode suites remain green. Key distribution and authenticated matchmaking remain future work.

### ADR-335: Add opt-in angular contact friction
- **Date**: 2026-11-27
- **Status**: Accepted
- **Context**: Normal contact impulses already used rotational effective mass, but tangential friction only changed linear velocity, so surface contact could not spin bodies.
- **Decision**: Add PhysicsBody::with_angular_friction with a default coefficient of zero. During contact resolution, optionally damp contact-point tangential velocity with an impulse whose effective mass includes both linear inverse mass and world inverse inertia at each lever arm, clamped by the angular coefficient times the normal impulse. Static bodies contribute zero inverse inertia and receive no spin. Existing linear Coulomb friction remains unchanged.
- **Consequences**: Five integration contracts cover coefficient validation, spin generation, contact-slip reduction, static-body invariance, energy non-injection and deterministic replay. Existing friction, angular contact and joint suites remain green. The solver still uses one contact point per pair and friction is not a persistent warm-started manifold.

### ADR-336: Warm-start contacts with a bounded persistent cache
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Contact impulses were recomputed from scratch every tick, so resting contacts converged slowly and sank more between steps.
- **Decision**: Add ContactCache, a bounded deterministic resource keyed by sorted entity pairs. Each active contact applies its cached accumulated normal impulse before solving, clamps the new accumulated impulse non-negative, stores the result, and prunes pairs that separate. Friction caps use the accumulated normal impulse. The solver still creates one contact point per pair and keeps stable entity-ordered iteration.
- **Consequences**: Five integration contracts cover sorted accumulation, warm-start convergence, separation expiry, operation without a preinserted cache and deterministic replay. Existing friction, angular contact, oriented collision, inertia and joint suites remain green. Clipped multi-point manifolds and accumulated friction remain future work.

### ADR-337: Add deterministic editor transform snapping
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Visual authoring tools had no shared, repeatable policy for alignment to translation grids, angle steps and scale increments.
- **Decision**: Add a pure editor_snapping module with validated SnapSettings and snapped transform helpers. Steps are finite positive JSON-configurable values; translation and scale round to the nearest step, Euler degrees snap then wrap into [0, 360), and negative zero is normalized. The module does not mutate scenes, rendering state or replay.
- **Consequences**: Six integration contracts cover step validation, deterministic rounding, rotation wrapping, non-finite rejection, complete snapped transforms and JSON round trips. Existing engine suites remain unchanged. Runtime editor route integration is future work.

### ADR-338: Add deterministic content bundle manifests
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Production packaging lacked a reproducible, path-safe manifest capable of detecting changed assets before export.
- **Decision**: Add a content_bundle module that canonicalizes relative paths under the project root, rejects traversal and absolute paths, caps file size, sorts entries by path and records per-file FNV-1a digests. JSON manifests round-trip with strict version validation and verify compares the manifest against current files.
- **Consequences**: Five integration contracts cover deterministic ordering, tamper detection, path safety, size bounds and JSON validation. Existing content and engine suites remain unchanged. Archive creation and compression are future work.

### ADR-339: Derive session-specific authentication keys
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Packets are authenticated with a shared key, but reconnect sessions need a deterministic per-session key derivable by server and client without transmitting the master secret.
- **Decision**: Add SessionKeyAuthority, which uses HMAC-SHA256 with a domain-separated canonical encoding of client id, seed, start tick, server tick and session token. Clients derive the same key from Welcome or Resumed packets; non-handshake packets are rejected.
- **Consequences**: Four integration contracts cover determinism, session specificity, packet-derived equality and PacketAuth interoperability. Existing reconnect and authentication suites remain green. Master-secret rotation and authenticated matchmaking remain future work.

### ADR-340: Use symmetric Jacobi box face manifolds
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: A Gauss-Seidel multi-point manifold changed angular response for existing off-center contacts, so face patches need a solver that preserves symmetry.
- **Decision**: Generate four deterministic clipped points only for tangentially aligned box face contacts. Compute all normal impulses from the frozen pre-solve state with a Jacobi effective mass, aggregate their impulses into the existing pair cache, and apply summed linear and angular impulses once. Off-center and edge contacts remain single-point.
- **Consequences**: Four integration contracts cover point count, zero induced spin, aggregated warm start and deterministic replay. Existing angular-contact, cache, constraint and oriented-collision suites remain green. Persistent per-point manifolds and friction warm starting remain future work.

### ADR-341: Persist content manifests atomically
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Bundle manifests could be produced in memory but export pipelines needed crash-safe, byte-stable files.
- **Decision**: Add ContentBundle::write and read. Writes serialize pretty JSON deterministically to a unique temporary file, flush and fsync it, rename atomically, and best-effort fsync the parent directory. Reads parse strictly and reject malformed or unsupported manifests.
- **Consequences**: Three integration contracts cover byte-stable round trips, absence of temporary files and malformed input rejection. Existing content bundle tests remain green. Archive payload generation remains future work.

### ADR-342: Integrate snapping into editor node events
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Pure snapping helpers were not reachable from the live editor API, so authored node transforms could not be aligned deterministically through /api/node.
- **Decision**: Accept an optional snap object on editor node add/update payloads. Parse it strictly with SnapSettings, snap position, quaternion angle and scale before creating the EditorEvent, and leave payloads without snap unchanged. Invalid snap settings reject the request before committing.
- **Consequences**: Four integration contracts cover snapped node add/update, default compatibility, invalid-setting rejection and undo of snapped changes. Existing editor and snapping suites remain green.

### ADR-343: Add batched editor transform operations
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: The editor could update one node at a time but lacked selection-wide translate, rotate and scale with a single undo step.
- **Decision**: Add EditorEvent::UpdateNodes and a /api/transform POST route that validates all target ids before mutation, applies translate/rotate/scale to their transforms, optionally snaps results, and records one inverse/forward history entry for the whole batch.
- **Consequences**: Four integration contracts cover selection translation with snapping, scale/rotation, undo/redo continuity and invalid-operation rejection. Existing editor and snapping suites remain green.

### ADR-344: Add collision-free editor duplication
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: The editor could transform selections but had no deterministic way to duplicate authored subtrees without ID collisions.
- **Decision**: Add batched AddNodes/RemoveNodes events and a node duplicate action that clones selected subtrees, remaps every descendant ID deterministically, retries root suffixes on collision, and records one history entry for the batch.
- **Consequences**: Four integration contracts cover subtree remapping, atomic undo/redo, repeated collision avoidance and invalid-id rejection. Existing editor suites remain green.

### ADR-345: Add batched editor deletion
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: The editor could delete one node at a time but lacked atomic deletion of a whole selection.
- **Decision**: Add a node delete action that accepts explicit ids or the current selection, validates them through the existing RemoveNodes core event, and records one history entry. Root and unknown ids reject before commit.
- **Consequences**: Four integration contracts cover atomic deletion, undo/redo, explicit ids overriding selection and invalid-id rejection. Existing duplication and transform suites remain green.

### ADR-346: Add safe editor node reparenting
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Scene authoring lacked hierarchy edits; rebuilding entire scenes to move nodes would break persistent-delta efficiency and undo granularity.
- **Decision**: Add a Reparent core event that removes a node from its current parent and inserts it under the requested parent, rejecting root children, missing nodes and descendant cycles. Record inverse parent id for one-step undo.
- **Consequences**: Four integration contracts cover hierarchy movement, undo/redo, root/cycle/missing-id rejection and returning nodes to root. Existing editor suites remain green.

### ADR-347: Add deterministic content archive export
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Export pipelines need a single portable artifact combining the bundle manifest and asset bytes without host-specific metadata.
- **Decision**: Add KSAR1, a length-prefixed binary archive whose entry order follows the sorted ContentBundle manifest. Export produces deterministic bytes and atomic file writes; extraction recreates files under the destination after rejecting absolute or non-normal paths and validating manifest consistency.
- **Consequences**: Four integration contracts cover byte stability, manifest-aware restore, atomic writes and traversal rejection. Existing bundle tests remain green. Compression and signing remain future work.

### ADR-348: Verify archive payload digests before extraction
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: KSAR1 extraction verified structure and paths but could write corrupted payload bytes whose manifest digests no longer matched.
- **Decision**: Add ContentArchive::verify and require every extracted payload to match its manifest length and deterministic FNV-1a digest before any destination file is written. Extraction reuses the same validation path.
- **Consequences**: Four integration contracts cover fresh archive acceptance, tampered payload rejection, no partial writes on tamper and truncation detection. Existing archive tests remain green. Compression and signature authentication remain future work.

### ADR-349: Add deterministic stereo audio voices
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: The audio layer could synthesize and mix mono clips with bus and distance gains but could not place sounds in a stereo field or shape amplitude over time.
- **Decision**: Add audio_voice with an equal-power cosine/sine pan law, integer-sample ADSR ramps, validated stereo clip JSON and a bounded deterministic stereo mixdown. All parameters are validated before allocation and mixed output is clamped.
- **Consequences**: Four integration contracts cover hard/center panning, envelope ramp endpoints and rejection of overlong stages, deterministic stereo mixing and JSON round-trip. Existing audio and parity suites remain green.

### ADR-350: Place positional sources in stereo
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Spatial audio applied distance attenuation and bus gains but still produced a mono mix, so source direction was inaudible.
- **Decision**: Add audio_spatial_stereo, which normalizes a source's listener-relative X offset by its far distance, clamps it to [-1, 1], pans the clip with the equal-power law and mixes all sources into a deterministic stereo clip. Distance attenuation and bus gains are reused unchanged.
- **Consequences**: Four integration contracts cover pan direction, deterministic stereo placement, silence beyond the far radius and report/bus validation. Existing spatial audio and audio voice suites remain green.

### ADR-351: Add deterministic replication interest filtering
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Replication delivered every authored entity to every client; large worlds need server-side relevancy without changing delivery guarantees.
- **Decision**: Add netcode::interest with a validated entity-major InterestPolicy and a per-client InterestManager that selects entities by viewer distance, hysteresis and always-relevant ids, then projects whole entity blocks in stable ascending order. ReplicationServer enables it opt-in and applies the same filtered view to initial sync, publish, resync and retransmission.
- **Consequences**: Five integration contracts cover policy validation, stable per-client views, hysteresis retention, distinct server deliveries and unchanged default replication. Existing netcode suites remain green.

### ADR-352: Expose deterministic interest change events
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Interest filtering selected entities but gave clients no signal for when a remote proxy should be created or destroyed.
- **Decision**: Track a reported entity set per client and diff it against each filtered snapshot into sorted entered/left vectors. Events are drain-once, hysteresis-aware via the existing retained set, and scoped per client.
- **Consequences**: Four integration contracts cover initial enters, sorted leave/enter transitions, hysteresis suppression and per-client drain isolation. Existing interest and replication suites remain green.

### ADR-353: Add deterministic rigid-body raycasts
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Scene picking used AABBs only, so queries did not respect the oriented colliders the physics solver uses.
- **Decision**: Add PhysicsRay and PhysicsRayHit to physics_world with ray/sphere and slab-based ray/oriented-box intersection in body-local space. Queries are read-only over the ECS world, return surface point and world normal, support an entity ignore set, and sort all hits by distance then entity id.
- **Consequences**: Five integration contracts cover nearest sphere hits, rotated box extents, ignore sets, sorted all-hits and invalid-ray rejection. Existing physics suites remain green.

### ADR-354: Add deterministic rigid-body overlap queries
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Trigger-style checks had only AABB scene overlap; rigid-body colliders supported raycasts but not point or sphere containment tests.
- **Decision**: Add overlap_point and overlap_sphere to physics_world. Queries are read-only over the ECS world, transform into box-local space through the conjugate orientation for oriented boxes, honour an entity ignore set and return entity ids sorted by id.
- **Consequences**: Four integration contracts cover point containment, touching sphere boundaries, rotated boxes and ignore sets plus input validation. Existing raycast and physics suites remain green.

### ADR-355: Add deterministic audio resampling
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: The mixer rejected clips with different sample rates and the audio layer had no resampling primitive.
- **Decision**: Add resample and resample_mix to audio_voice. Resampling uses integer-scaled source positions with linear interpolation chosen so the first and last frames map exactly to the source endpoints; cross-rate mixing aligns every voice to the first clip's rate before the existing deterministic mix.
- **Consequences**: Four integration contracts cover up/down sampling, endpoint preservation, deterministic cross-rate mixes and invalid rates. Existing stereo and spatial audio suites remain green.

### ADR-356: Add deterministic archive compression
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: KSAR1 archives stored every asset raw; ADR-347 left compression as future work.
- **Decision**: Add export_compressed producing KSAR2 with deterministic run-length encoding per asset and a raw flag when RLE is not smaller. Decoding auto-detects KSAR1/KSAR2, validates entry flags and RLE output length against the manifest digest before verification or extraction.
- **Consequences**: Four integration contracts cover byte stability and size reduction, extraction with digest verification, tamper rejection and KSAR1 compatibility with malformed-flag rejection. Existing archive suites remain green. Authentication remains future work.

### ADR-357: Sign exported content archives
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Archive digests detect corruption but an attacker can rewrite both payload and manifest; ADR-356 left signing as future work.
- **Decision**: Add export_signed producing KSAR3: a KSAR2 archive with its magic changed and a trailing HMAC-SHA256 tag over all preceding bytes using the existing deterministic netcode auth primitive. verify_with_key and extract_with_key authenticate the tag before decoding or writing files; key-less APIs reject KSAR3.
- **Consequences**: Four integration contracts cover byte stability, correct-key verification and extraction, wrong-key and tamper rejection before writes, and truncation handling. KSAR1/KSAR2 behavior is unchanged.

### ADR-358: Add directional spatial-audio cones
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Positional sources attenuated only by distance, so emitters were audible equally in every direction.
- **Decision**: Add an opt-in cone builder to SoundSource with a normalized forward vector, inner/outer half-angles and outer gain. Cone gain uses cosine thresholds with linear interpolation between the inner and outer boundaries and feeds both spatial_mix and spatial_stereo_mix plus their JSON reports.
- **Consequences**: Four integration contracts cover inside/outside/interpolated gains, parameter validation, mono and stereo attenuation and report fields. Existing spatial audio suites remain green.

### ADR-359: Add eased keyframe interpolation
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Animation tracks accepted only linear and step interpolation, so authored motion could not express the eased cubic curves expected of a general-purpose engine.
- **Decision**: Add `ease-in`, `ease-out` and `ease-in-out` interpolation modes to `Track::new`, remapping the linear key factor with `t^2`, `t(2-t)` and smoothstep `t^2(3-2t)` before lerping or slerping. Linear and step behavior is unchanged and unknown modes remain rejected.
- **Consequences**: Five failing-first contracts pin exact factor curves, clamped endpoints, monotonic sampling, quaternion slerp easing, rejection of unknown modes and JSON round trips. Existing animation suites remain green.

### ADR-360: Consolidate integration tests and unify build profiles
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Keystone had 71 top-level `tests/*.rs` binaries and no `[profile.test]` tuning, which broke AIKit's resource-discipline gate and inflated O(N) link time.
- **Decision**: Move every test into `tests/suite/` behind a single `tests/all.rs` harness, add unified `[profile.dev]`/`[profile.test]` with `debug = 0` and `opt-level = 2` for dependencies, and point the `dogfood` gate at `cargo test --test all dogfood`.
- **Consequences**: All 682 tests still pass in one binary; hygiene, guidelines, secrets, test, mechanics, describe, determinism, golden_hash, headless, release and dogfood gates all pass.

### ADR-361: Add deterministic two-bone inverse kinematics
- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Keystone could only sample authored keyframes; inverse kinematics, a standard Unity/Unreal rigging feature, was absent entirely.
- **Decision**: Add an `ik` module with a law-of-cosines two-bone solver, pole-vector bend plane with a deterministic collinear fallback, reach and joint-limit clamping that preserves bone lengths, a `LimbIkConstraint` that rewrites animation poses with bone-space rotations, state-machine constraint application and an `Engine::solve_limb_ik` scene entry point.
- **Consequences**: Eight failing-first integration contracts plus two module tests pin angles, segment lengths, pole determinism, clamps, validation, pose rewrites and both wiring paths; existing animation state machines and JSON stay unchanged because constraints default to empty.

### ADR-362: Add polygon navmesh and perception-driven behavior
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Navigation only supported grid A* and behavior trees read a bare boolean map, so agents had no polygon routing, line of sight, sight cones or hearing.
- **Decision**: Add a `navmesh` module (convex polygon validation, shared-edge adjacency, deterministic A* with total-float ordering and string-pulled LOS smoothing) and a `perception` module (sight cone, hearing radius, optional navmesh occlusion, named blackboard facts). Route navmesh paths into the existing `PathFollower` via `navigation::navmesh_route`/`navmesh_path_follower`, and feed perception into selectors via `BehaviorTree::tick_blackboard`/`tick_perception`.
- **Consequences**: Seven failing-first integration contracts plus two module tests pin geometry validation, LOS across internal edges, route visibility, cone/range/hearing, occlusion, selector decisions and follower wiring; grid A*, the original tick API and all existing JSON documents remain unchanged.

### ADR-363: Add deterministic texture and material authoring
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: The engine could decode RGBA PNGs but had no mipmap generation, atlas packing, validated material slots or RGBA export, blocking repeatable production content builds.
- **Decision**: Add a `texture_authoring` module with premultiplied-alpha box-filtered mip chains, name-sorted shelf atlas packing with UV rectangles, a fixed vocabulary of validated material slots and stored-deflate RGBA PNG export. Extend `png` with `encode_rgba8`/`save_rgba8`, add `TextureServer` to the asset server, and expose `content_pipeline::load_texture_content` that loads PNGs through handles before authoring.
- **Consequences**: Six failing-first integration contracts plus two module tests pin mip dimensions and hashes, alpha halos, atlas determinism, PNG round trips, slot validation, handle states and pipeline failure reporting; existing RGB8 export and mesh loading are unchanged.

### ADR-364: Add deterministic cascade shadows and SSAO post-processing
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Renderer depth was the largest remaining gap: the frame graph had no ambient occlusion or cascade shadow stage, and the GPU path had no deferred post-processing entry point.
- **Decision**: Add a `deferred_render` core with practical cascade splits, per-cascade light-space projections and a seeded hemisphere SSAO kernel that darkens pixels from a depth buffer. Extend `Framebuffer` with read/write depth, add default-disabled `cascade` and `ssao` frame-graph stages behind `execute_with_deferred`, and add a feature-gated `WgpuDevice::render_scene_deferred` that applies the same cascade-aware depth and SSAO core to GPU readback frames.
- **Consequences**: Five failing-first default contracts plus two module tests pin split continuity, kernel determinism, pixel effects and graph wiring; a hardware test pins GPU determinism. New passes are opt-in, so all existing captures, golden hashes and replay traces stay unchanged.

### ADR-365: Add a deterministic G-buffer deferred renderer
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Shading still happened during rasterization, so light count and post-processing were limited; the renderer lacked the packed albedo/normal/depth targets used by deferred engines.
- **Decision**: Add a `gbuffer` module with depth-tested albedo/normal/depth buffers, mesh rasterization and an ambient-plus-directional deferred lighting pass. Add opt-in `gbuffer` and `deferred` frame-graph stages, two WGSL shaders (MRT geometry + fullscreen lighting) validated by naga, and `WgpuDevice::render_scene_gbuffer` which renders into two colour targets plus depth and resolves them in a separate lighting pass.
- **Consequences**: Four failing-first default contracts plus two module tests pin depth testing, rasterized attributes, lighting response and graph gating; naga validation and a hardware determinism test cover the WGSL path. Opaque geometry is in scope; transparent meshes stay on the forward path and the new passes remain opt-in.

### ADR-366: Add deterministic lightmapping and GI probes
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Deferred shading had only direct light; a Unreal/Unity-style static GI bake with probe irradiance and occlusion was missing.
- **Decision**: Add a `lightmapping` module with a validated probe grid, deterministic Fibonacci-sphere sampling, ray-box occlusion, baked irradiance probes and a trilinearly sampled RGBA lightmap atlas exported as PNG. Extend `gbuffer::deferred_lighting_gi` with a per-pixel indirect term and add `content_pipeline::bake_scene_lightmap` that bakes, exports and reports in one call.
- **Consequences**: Six failing-first contracts plus two module tests pin grid validation, ray occlusion, bake reproducibility, atlas PNG round trips, trilinear sampling, GI brightening and pipeline export; direct-only shading is unchanged because its GI closure returns zero.

### ADR-367: Add weighted-blended order-independent transparency
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: The G-buffer path could only shade opaque geometry; transparent meshes were sorted per mesh and excluded from deferred lighting.
- **Decision**: Add a `transparent_oit` module accumulating weighted colour plus revealage with stable (row, column, depth) ordering, expose `gbuffer::composite_transparent_oit`, add an opt-in frame-graph `oit` stage, and add two naga-validated WGSL shaders with `WgpuDevice::render_scene_oit` MRT accumulation and fullscreen resolve over the opaque frame.
- **Consequences**: Five failing-first default contracts plus two module tests pin validation, order independence, blend math and graph gating; naga validation and a hardware determinism test cover the WGSL path. The stage is default-disabled, so existing captures and golden hashes stay unchanged.

### ADR-368: Add deterministic visual-editor authoring
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: The editor API had selection and undo/redo but no viewport camera, transform-gizmo projection or inspector status, so authoring was purely document-based.
- **Decision**: Add an `editor_authoring` core with a validated orbit `ViewportCamera` (world-to-screen projection and view rays), three gizmo modes with projected axis handles, and an `EditorStatusSnapshot`. Extend `EditorState` with viewport/gizmo routes and status in its report, add `/api/viewport` and `/api/gizmo` web routes, and let `Engine` own an editor session with viewport, gizmo and status methods.
- **Consequences**: Six failing-first contracts plus two module tests pin camera validation, projection determinism, gizmo axes, status, stateful routes, web route exposure and engine wiring; existing editor documents and scene schemas are unchanged.

### ADR-369: Render and pick gizmos in the windowed editor surface
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: EditorSurface tracked panels and selection while NativeWindow and WgpuDevice could not draw or hit-test transform handles.
- **Decision**: Add an `editor_gizmo_render` core that expands projected axis segments into coloured quads and picks the nearest axis with stable ties. Extend `EditorSurface` with viewport/gizmo mirror state, mesh projection, pointer picking and status in its report; let `NativeWindow::pick` translate window pointer coordinates; add a naga-validated WGSL gizmo shader and `WgpuDevice::render_editor_gizmos` with a cleared-frame path for empty meshes.
- **Consequences**: Three failing-first default contracts plus two module tests pin mesh geometry and picking; native-window, naga and hardware tests cover the feature-gated path. The surface mirror never mutates the authoritative scene.

### ADR-370: Add inspector, timeline and asset-browser widgets
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: The windowed surface had viewport and gizmos but no inspector fields, animation timeline or asset browser, so editing still required raw JSON routes.
- **Decision**: Add an `editor_widgets` core producing deterministic inspector rows, timeline playhead/ticks/tracks and sorted asset cards with pointer picking, plus quad geometry for the overlay pass. Extend `EditorSurface` with widget state/methods/report, add `/api/inspector`, `/api/timeline` and `/api/asset-browser` routes in editor state and web routes, and render the widget mesh through `WgpuDevice::render_editor_widgets`.
- **Consequences**: Five failing-first contracts plus two module tests pin layout, scrub, sorting, picking, routes and state reports; a hardware test covers deterministic GPU output. The historical route-count parity assertion is updated explicitly from 30 to 33 for the three new routes.

### ADR-371: Add a deterministic production content cook pipeline
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Content sources were loaded ad hoc; there was no dependency graph, source digest tracking, incremental rebuild report or bundled cooked export for production-scale assets.
- **Decision**: Add a `content_build` module with an ordered dependency graph (cycle detection), SHA-256 source digests, a cook pass that rebuilds changed sources and their dependents, and a length-prefixed deterministic bundle. Extend `content_pipeline::cook_project_content` to write cooked bytes plus a JSON manifest, and add `CookedServer` to the typed asset server.
- **Consequences**: Six failing-first contracts plus two module tests pin graph ordering, cycles, incremental rebuilds, manifest and bundle determinism, output files and cooked handle resolution. Sources are only read, never mutated.

### ADR-372: Add a normalised production asset importer
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: glTF import, LOD streaming and skinning existed as separate pieces with no unified material/skin/animation normalisation or production benchmark.
- **Decision**: Add a `production_assets` module importing glTF-like JSON and a deterministic ASCII FBX subset into one scene with validated materials, skins, animation tracks and sorted dependency ids. Provide dependency-aware streaming plans, a repeatable import benchmark with measured median duration, `content_pipeline::import_production_asset` and an `ImportedServer` typed asset server.
- **Consequences**: Five failing-first contracts plus two module tests pin material/skin/animation fields, format parity, stream budgets, benchmark shape and server wiring; a GPU-feature hardware benchmark reports the measured median. Importers only read sources.

### ADR-373: Add real-time priority streaming with eviction feedback
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: LOD streaming resolved by distance alone and the asset server had no admission budget or eviction feedback for real-time frame decisions.
- **Decision**: Add a `priority_stream` module with validated requests, resident/byte policies, stable priority admission, lowest-priority eviction and explicit eviction reasons. Feed LOD groups into it with distance-derived priority, drive per-asset lifecycle states through the existing StreamState core, and add a `StreamingServer` shell that loads admitted handles and unloads evicted ones.
- **Consequences**: Five failing-first contracts plus two module tests pin admission order, priority protection, byte budgets, LOD wiring, feedback stability and server pump behaviour. A lower-priority request can never evict a higher-priority resident; eviction only releases handles, never source files.

### ADR-374: Add a deterministic binary FBX importer
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Production DCC tools export binary FBX, but Keystone only read glTF JSON and an ASCII FBX subset.
- **Decision**: Add an `fbx_binary` module implementing a deterministic FBX 7.x node subset (string, integer, real and real-array properties) with a writer and parser for normalized materials, skins and animations. Detect binary FBX by header magic in `content_pipeline::import_production_asset` and keep ASCII/glTF paths unchanged.
- **Consequences**: Four failing-first contracts plus two module tests pin byte-stable round trips, glTF and ASCII report parity, corrupt-file rejection and magic detection. Node offsets are computed as absolute file positions; the parser is read-only and the writer is explicit.

### ADR-375: Import binary FBX mesh geometry
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: The binary FBX subset carried materials, skins and animations but no mesh geometry, so DCC meshes still required OBJ/glTF conversion.
- **Decision**: Add `ImportedMesh` with validated positions, normals, UVs, indices, material slots and blend-shape channels, plus `MeshData` conversion. Extend `ImportedScene` with meshes, parse ASCII FBX mesh sections, and serialize/parse a Meshes node in the binary FBX subset.
- **Consequences**: Five failing-first contracts plus existing module tests pin byte-stable geometry round trips, OBJ and glTF mesh parity, ASCII mesh sections and validation. Existing scenes keep empty mesh lists; importers remain read-only.

### ADR-376: Add deterministic platform cook targets
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Content builds produced one generic bundle with no target metadata, launcher or per-platform path convention for Windows, Linux or Web delivery.
- **Decision**: Add `Platform`, `PlatformTarget`, `PackagedFile` and `PlatformPackage` to `content_build`, producing byte-stable `KSPKG1` packages with per-platform paths, launchers, digests and an embedded manifest. Web targets generate a deterministic `index.html`. Add `content_pipeline::cook_platform_bundle` to write files, manifest and binary package into an output directory.
- **Consequences**: Five failing-first contracts pin target validation, byte determinism, cross-platform differences, launcher metadata and pipeline writes. Package writes are explicit and never modify cooked sources.

### ADR-377: Import embedded FBX textures and material slots
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Binary FBX import carried materials but no image payloads, so DCC textures still needed external files and could not reach the material graph.
- **Decision**: Add an `embedded_textures` module with validated PNG images, data-URI encode/decode, RGBA8 decoding and material texture slots. Extend the binary FBX subset with blob properties, Textures and TextureSlots nodes, add both lists to `ImportedScene`, and add `content_pipeline::decode_embedded_textures`.
- **Consequences**: Five failing-first contracts pin image/slot validation, data-URI round trips, byte-stable FBX embedding, glTF embedded-texture parity and pipeline decoding. Importers remain read-only and only PNG images are accepted.

### ADR-378: Add real platform launchers and launch verification
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Platform packages named a launcher but carried no executable payload, so a cooked bundle could not be integrity-checked or actually launched.
- **Decision**: Add a `platform_launch` module producing deterministic Windows (`run.cmd`), Linux (`run.sh`) and Web (`index.html`) launcher payloads with SHA-256 digests and structural verification. Embed the payload in every platform package with manifest metadata, and add `verify_package_launch` plus `content_pipeline::verify_bundle_launch` to check packaged bytes on disk.
- **Consequences**: Five failing-first contracts pin launcher byte stability, integrity rejection, package integration and on-disk verification; a Windows-host test actually executes the generated cmd launcher. Launchers are written only to explicit output directories.

### ADR-379: Add a deterministic node-graph visual editor layer
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Editor state had panels, gizmos and widgets but no node graph, graph undo/redo, property widgets for core resources or deferred viewport preview wiring.
- **Decision**: Add a `node_graph_editor` module with validated nodes/edges, snapshot undo/redo, property rows for transforms, materials and lights, and nearest-node drag-drop resolution. Mirror the graph into `EditorState` and `EditorSurface`, expose `/api/node-graph` routes, and add `WgpuDevice::render_node_graph_preview` over the existing wgpu G-buffer/deferred path.
- **Consequences**: Five failing-first contracts plus two module tests pin graph operations, history, property rows, drag-drop and routes; a hardware test verifies deterministic viewport screenshot bytes. Graph edits are snapshots and never mutate the scene directly.

### ADR-380: Add interactive pointer editing in the live window
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: The node graph was editable only through JSON routes; the winit surface could render and hit-test gizmos but could not select, drag, connect or edit graph nodes.
- **Decision**: Add an `editor_interaction` module with pointer phases/buttons, nearest-node hit testing, output-port detection, drag offsets, edge creation on release and undoable property edits. Extend graph nodes with property maps and MoveNode/SetProperty edits; mirror interaction state into `EditorState` and `EditorSurface`, add `/api/editor-interaction` routes and `NativeWindow::dispatch_pointer` for host events.
- **Consequences**: Five failing-first contracts plus two module tests pin gestures, undo, property edits and reports; a winit hardware test dispatches a real window pointer event into the surface. Each completed gesture is one undoable graph edit.

### ADR-381: Emit deterministic native launcher binaries
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Platform launchers were cmd/shell/HTML payloads, not native executables, so packaged builds lacked a real binary artifact.
- **Decision**: Add a `native_binary` module that emits fixed x86-64 PE32+ and ELF64 launcher bytes with a tiny exit-0 stub, no linker and zero timestamps. Verify headers, entry point and digest in `verify_native`, embed the executable in Windows/Linux packages with manifest digests, verify it with `verify_package_native`, and add `write_and_probe` that writes and actually executes the binary.
- **Consequences**: Six failing-first contracts pin header validity, byte stability, corruption rejection, package integration and a real Windows host execution with exit code 0. Web packages intentionally have no native executable.

### ADR-382: Package the fully linked Keystone engine executable
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Platform packages carried a minimal launcher stub, not the actual linked Keystone engine binary produced by the project's release build.
- **Decision**: Add an `engine_build` module that runs the project's cargo release build with a bounded timeout, locates the host-target binary, copies it into a package directory and records its SHA-256. Add `verify_engine_binary` (PE/ELF magic, size, digest) and `launch_engine` (captured stdout/stderr), plus `content_pipeline::package_engine_executable` to write an engine manifest.
- **Consequences**: Four failing-first contracts verify the descriptor, the ~1 MB linked binary, its digest, package manifest and real launches with `--help`/`--version`. Nested cargo uses the warm target directory; timeouts bound both build and launch.

### ADR-383: Cross-compile the linked engine for Windows and Linux
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Engine packaging produced only the host binary, but shipped builds need both Windows PE and Linux ELF engine executables.
- **Decision**: Add `CrossTarget` (windows-gnu and linux-musl triples), `CrossBuild`, `build_cross`, `verify_cross`, `launch_cross` and `build_cross_matrix` to `engine_build`. Linux builds use the self-contained musl target with rust-lld and static CRT. `content_pipeline::package_cross_engine` writes per-target manifests and copies both linked binaries.
- **Consequences**: Five failing-first contracts verify both real linked binaries, their magic/digests, host-appropriate launch (host target executes; foreign target reports not launchable) and pipeline manifests. Cross builds are target-specific; host launch never attempts a foreign executable.

### ADR-384: Draw retained-mode editor GUI widgets
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Editor widget state existed as descriptors but the winit/wgpu surface drew only gizmos and a scene preview, with no visible inspector, timeline tracks or asset cards.
- **Decision**: Add a `gui_widgets` module that lays out inspector fields, asset cards, timeline tracks and a playhead into bounded screen rectangles, converts them to coloured quads through the gizmo mesh path, and hit-tests the topmost widget. Extend `EditorSurface` with a retained GUI frame and add `WgpuDevice::render_editor_gui` for the overlay.
- **Consequences**: Three failing-first layout/picking contracts plus a real GPU screenshot contract verify deterministic bounds, mesh geometry, picking and non-black pixels. The GUI is a visual view of editor state and never mutates scene data.

### ADR-385: Add archetype/chunk ECS storage
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: The ECS used sparse-set columns and system views but lacked the dense archetype/chunk layout and per-component change ticks of production engines.
- **Decision**: Add an `archetype_ecs` module with registered component strides, archetypes grouped by component set, fixed 256-row chunks, swap-removal on transitions, per-component change ticks, deterministic chunk partitioning across workers, a pure parallel map and a measured benchmark. Mirror ECS `Position` components into the archetype store from the engine runtime without changing the sparse-set World.
- **Consequences**: Six failing-first contracts pin archetype grouping, values/ticks, transitions, disjoint parallel partitions, serial-parallel equality, benchmark shape and engine sync. Chunk work is pure and deterministic; the existing schedule is unchanged.

### ADR-386: Add spatial world partitioning and dependency streaming
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Priority streaming admitted assets by priority but had no spatial partition, cell dependencies or throughput measurement for large scenes.
- **Decision**: Add a `world_streaming` module with a deterministic grid partition of scene nodes, range queries by focus, dependency-aware admission under resident/byte budgets, per-frame streaming reports and a measured throughput benchmark. Mirror it into the engine runtime and update it each tick from the scene camera.
- **Consequences**: Five failing-first contracts pin partition determinism, range queries, focus/budget admission, dependency ordering, benchmark shape and engine reports; a GPU-feature hardware benchmark records assets/sec. Streaming decisions never mutate scene sources.

### ADR-387: Add clustered many-light shading with GI probes
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: The deferred path shaded one directional light and sampled baked GI separately, with no scalable many-light culling.
- **Decision**: Add a `clustered_lighting` module with bounded point lights, a world-space cluster grid, deterministic sphere/box culling, cluster-aware point shading with baked GI probe sampling and a measured culling benchmark. Add `WgpuDevice::render_clustered_scene` to composite clustered light energy over the existing wgpu G-buffer pass.
- **Consequences**: Four failing-first contracts pin grid bounds, culling determinism, light/GI pixel response and benchmark shape; a hardware screenshot asserts deterministic pixels that change with light count. Shading is pure and never mutates scene or probe data.

### ADR-388: Cull clustered lights on the GPU with a compute shader
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: `render_clustered_scene` culled lights on the CPU before compositing them over the G-buffer, so the cluster lists did not come from GPU work.
- **Decision**: Add a WGSL `@compute @workgroup_size(64)` shader with storage buffers for lights, cluster bounds, atomic per-cluster counters and bounded light-index lists. Dispatch one invocation per cluster from `WgpuDevice::cull_clusters_gpu`, read the lists back, and use those GPU-produced lists in `render_clustered_scene`. Keep the CPU cull as the deterministic reference.
- **Consequences**: Five failing-first contracts pin WGSL storage/atomic structure, GPU-CPU list equivalence, repeat-dispatch determinism, empty-light behaviour and light-count-dependent hardware pixels. Culling buffers are rebuilt and zeroed per dispatch; scene and probe data are never mutated.

### ADR-389: Shade clustered deferred lighting entirely on the GPU
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: `render_clustered_scene` used GPU culling but still composited light energy on the CPU over a readback of the G-buffer result.
- **Decision**: Extract the G-buffer geometry pass into a reusable helper and add a WGSL fullscreen fragment shader that reads the albedo, normal and depth textures plus the compute shader's light, count and index storage buffers directly. Baked GI is supplied as a per-tile storage buffer. Remove the CPU composite from `render_clustered_scene`.
- **Consequences**: Two failing-first contracts pin shader bindings and hardware behaviour: depth-tested background stays black, light count changes lit pixels, and renders are deterministic. Existing clustered culling and screenshot contracts continue to pass. No scene or probe data is mutated.

### ADR-390: Add a deterministic visual-scripting runtime
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: The editor had scene-authoring node graphs but no executable, serializable gameplay graph or fixed-step interpreter.
- **Decision**: Add a `visual_script` module with serializable graphs (input/const/arithmetic/compare/branch/delay/output nodes), a deterministic topological fixed-step interpreter with cycle validation and blackboard state, and a reversible editor that converts the graph into retained-mode `GuiWidget`s. Extend `GuiKind` with script node/link kinds, own the editor in `EditorSurface`, and advance the interpreter once per engine tick.
- **Consequences**: Seven failing-first contracts pin JSON round-trip, deterministic replay, cycle rejection, branch/delay semantics, reversible edits, widget hit-testing and engine tick wiring; a hardware contract draws the script graph through the existing wgpu GUI overlay. Runtime state never mutates graph sources.

### ADR-391: Add a deterministic animation state-graph runtime
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: `AnimationStateMachine` could evaluate transitions and blend spaces but there was no serializable editor-facing controller graph or fixed-step driver advanced by the engine loop.
- **Decision**: Add an `anim_state_graph` module that wraps existing clips, states and transitions in a serializable controller graph with editor positions, a fixed-step `AnimStateRuntime` that advances the machine and records trace/pose reports, and a reversible `AnimStateEditor` that draws states and transitions through the shared visual-script widget kinds. Own the runtime in `Engine` and the editor in `EditorSurface`.
- **Consequences**: Six failing-first contracts pin JSON round-trip, machine construction, deterministic replay, parameter-driven transitions, editor undo/widget picking and engine tick wiring; a hardware contract draws the controller graph through the wgpu overlay. Runtime evaluation never mutates graph sources.

### ADR-392: Add deterministic asset hot reload
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Asset cooking and priority streaming existed but there was no deterministic content-hash watcher that invalidated dependent assets or refreshed the editor asset browser.
- **Decision**: Add an `asset_hot_reload` module using the existing BLAKE2b-128 hash to compare supplied asset content maps, emit sorted added/modified/removed events and transitively invalidate assets whose declared dependencies changed. Rebuild `AssetCard`s through the existing asset-browser layout and push them into `WidgetFrame` from `EditorSurface`. Expose the watcher on `Engine`.
- **Consequences**: Six failing-first contracts pin change detection, transitive invalidation, removals, browser cards and editor/engine wiring; a hardware contract draws the refreshed browser through the wgpu overlay. Scans are pure over supplied content maps and never mutate source assets.

### ADR-393: Integrate the spatial grid into fixed-step physics
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Colliders, rigid bodies, a fixed-step integrator and a sequential-impulse solver already existed in `physics_world`, but `overlapping_pairs` scanned every body pair while the deterministic `SpatialGrid` broadphase was unused by the solver.
- **Decision**: Replace the brute-force pair scan with `broadphase_pairs`, which builds a spatial grid from ECS positions, narrows candidates by AABB overlap and applies the identical bounding-sphere reach test, returning pairs sorted by entity id. Expose the helper publicly, add a brute-force reference and a measured `benchmark_broadphase`, and surface `PhysicsReport` through `Engine::physics_report()`.
- **Consequences**: Four failing-first contracts pin grid/brute-force equivalence, six-step replay determinism, benchmark shape and engine physics counters. Existing physics tests and the 895-test suite remain green; the solver sees the same pairs in the same order.

### ADR-394: Add a variant-aware multi-document content workflow
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Prefab and scene documents could be serialized, and asset cards could be laid out, but there were no named document variants and no undo/redo spanning multiple open documents.
- **Decision**: Add an `editor_content_workflow` module with serializable `ContentDocument`s carrying named path-based variants and a `ContentDocumentWorkspace` holding a single snapshot history for edits across all open documents. Variants patch node fields through deterministic slash paths; the workspace rebuilds asset-browser cards from open documents and `EditorSurface` exposes `refresh_content_browser()`.
- **Consequences**: Six failing-first contracts pin variant resolution and round-trip, invalid path rejection, cross-document undo/redo, workspace persistence and browser wiring; a hardware contract renders the browser cards through the wgpu overlay. Snapshots are owned copies and never mutate source assets.

### ADR-395: Capture reflection probes and convolve IBL in the WGSL PBR path
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Baked irradiance probes supplied diffuse GI only; the WGSL PBR renderer had no captured reflection cubemaps or roughness-dependent image-based lighting.
- **Decision**: Add a `reflection_probe` module with serializable probes and six-face RGBA cubemaps, deterministic analytic environment capture with AABB occlusion, and roughness convolution. Add `pbr_ibl.wgsl` and `WgpuDevice::render_scene_pbr_ibl`, which uploads the cubemap as a wgpu cube texture and samples it for diffuse and specular IBL inside the Cook-Torrance PBR shader.
- **Consequences**: Three failing-first contracts pin probe/cubemap round-trip, capture determinism and roughness-dependent convolution; a hardware contract proves identical repeated renders and different pixels for bright versus dark probes. The full GPU-feature suite passes (one flaky timing outlier passed on retry).

### ADR-396: Add an authoritative fixed-step networking runtime
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: `netcode` provided snapshots, deltas, prediction and lockstep primitives, but no single runtime advanced authority, predicted client inputs, reconciled and serialized its state for replay.
- **Decision**: Add a `net_runtime` module with an authoritative `NetSimulation`, a `StepPredictor` shared by server and client, and `NetRuntime` pairing `PredictionClient` with authority. Each step predicts, advances authority, reconciles and counts divergence. Runtime state serializes to JSON and rebuilds the client from confirmed snapshots and pending input packets.
- **Consequences**: Five failing-first contracts pin deterministic steps, zero-divergence reconciliation, serialized replay, snapshot-for-snapshot replay equality and invalid-input rejection. Two module tests pin input decoding and the predictor. No networking primitive was duplicated.

### ADR-397: Add a serializable editor workspace layout and keybindings
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: `EditorSurface` held a fixed panel list and the GUI widget layer had no dock layout serialization or keyboard command dispatch.
- **Decision**: Add an `editor_workspace` module with dockable `PanelDock` entries, a serializable `WorkspaceLayout` that renders bounded `GuiWidget` rectangles, normalized `CommandDispatcher` keybindings with a dispatch history, and an `EditorWorkspace` pairing both. Add `EditorPanel::from_str`, own the workspace in `EditorSurface`, and expose `rebuild_workspace_gui()` and `dispatch_key()`.
- **Consequences**: Five failing-first contracts pin layout round-trip, bounded/pickable rects, command dispatch order, workspace wiring and surface integration; a hardware contract renders the layout through the wgpu overlay. Two module tests pin key normalization and the default panel count.

### ADR-398: Route winit OS events into editor commands and widget picking
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: `NativeWindow` could open a winit window and expose manual pointer helpers, but there was no event loop translating OS keyboard and pointer events into keybinding dispatch or GUI picking.
- **Decision**: Add a `winit_event_router` module mapping winit `KeyCode`, modifier state and `MouseButton` into canonical binding keys and pointer buttons. Add `EditorSurface::route_key`, `route_pointer` and `route_resize`, and implement `NativeWindow::run` to drive them from `WindowEvent::KeyboardInput`, `ModifiersChanged`, `CursorMoved`, `MouseInput`, `Resized`, `CloseRequested` and `RedrawRequested`.
- **Consequences**: Five default contracts pin key/pointer/resize routing and surface state; one window-feature contract checks real winit key and mouse types. The event loop records the last command, hovered widget and resize state, and never mutates scene data.

### ADR-399: Add deterministic virtual-texture streaming and GPU sampling
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Asset and world streaming existed but there was no virtual-texture feedback page table, serialized cache state or GPU-side virtual sampling.
- **Decision**: Add a `virtual_texture` module with screen-space derivative feedback, mip/page selection, a bounded deterministic LRU page cache with JSON state, a physical atlas builder and CPU virtual sampling. Add `virtual_texture.wgsl` and `WgpuDevice::render_virtual_texture`, which uploads a page-table storage buffer and samples the atlas through it in a fullscreen pass.
- **Consequences**: Four default contracts pin feedback deduplication, mip selection, LRU replay and byte-exact virtual sampling; a hardware contract proves deterministic pixels and page-table-dependent differences. Cache snapshots are owned copies and never mutate source textures.

### ADR-400: Add GPU compute particle simulation
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: The CPU particle system produced deterministic emitters and fixed-step state but had no compute-driven integration or hardware rendering proof.
- **Decision**: Add a `gpu_particles` module with serializable emitters, splitmix-seeded deterministic spawning and a fixed-step CPU mirror of GPU state. Add `particles_compute.wgsl` and `particles_render.wgsl` plus `WgpuDevice::simulate_and_render_particles`, which uploads particle slots to a storage buffer, dispatches one integration invocation per slot, reads back live state and draws quads from the same buffer.
- **Consequences**: Two failing-first contracts pin emitter/world replay and seed-dependent state; a hardware contract proves byte-identical repeats, non-black pixels and seed-dependent differences. Emitter snapshots are owned copies and never mutate scene data.

### ADR-401: Add GPU-driven hierarchical-Z occlusion culling
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Frustum culling existed but there was no hierarchical-Z depth buffer or GPU compute visibility pass for occlusion culling.
- **Decision**: Add an `hiz_culling` module with serializable cull settings, min-reduced HiZ mip levels, projected object bounds and deterministic CPU cull decisions. Add `hiz_cull.wgsl` and `hiz_draw.wgsl` plus `WgpuDevice::render_hiz_culled`, which uploads an HiZ level as an R32Float texture, writes visibility through a compute pass and draws only visible objects. Expose the culler on `Engine` with `hiz_report()`.
- **Consequences**: Three default contracts pin settings/result round-trip, hierarchy replay and engine wiring; a hardware contract proves identical repeats and occluder-dependent pixels. Decisions are pure over owned snapshots and never mutate scene data.

### ADR-402: Generate indirect draw commands on the GPU
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: HiZ visibility was read back to the host and used for a direct instanced draw, so draw command generation still depended on CPU work.
- **Decision**: Add an `indirect_draw` module with serializable settings, draw args and a deterministic CPU reference compaction. Add `indirect_args.wgsl`, which atomically compacts visible object indices into a draw list and increments the instance count of an indirect argument buffer, plus `indirect_draw.wgsl` and `WgpuDevice::render_indirect_culled`, which issues `draw_indirect` from those GPU-generated args.
- **Consequences**: Two default contracts pin settings/command round-trip and deterministic bounded compaction; a hardware contract proves the GPU-written instance count and draw list, byte-identical repeats, and pixel differences as visibility changes. wgpu names its indirect execution API `draw_indirect`.

### ADR-403: Add GPU-driven terrain clipmap streaming
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: A generic LOD module existed but there was no terrain clipmap with camera-driven tile LOD selection, serialized settings or GPU rendering.
- **Decision**: Add a `terrain_clipmap` module with serializable settings/frames, an analytic height field, deterministic camera-distance LOD selection and full clipmap frame construction. Add `clipmap_lod.wgsl` to select LODs in compute, `clipmap_render.wgsl` to draw height-displaced tiles, and `WgpuDevice::render_clipmap`. Engine owns default clipmap settings and exposes `clipmap_report()`.
- **Consequences**: Three default contracts pin settings/frame round-trip, camera-dependent LOD replay and engine wiring; a hardware contract proves identical repeats and camera-dependent LODs and pixels. Settings and frames are owned serializable snapshots.

### ADR-404: Add a deterministic fixed-step character motor
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: The existing AABB character controller handled sweeping, slopes and steps but had no capsule collider, jump timing, serialized tuning or engine runtime state.
- **Decision**: Add a `character_motor` module wrapping that controller with a capsule collider, serializable tuning and state, coyote-time and jump-buffer handling, and capsule bottom-sphere ground detection. Ground surfaces below the capsule feet are excluded from horizontal sweep colliders. Engine owns a default motor and exposes `character_report()`.
- **Consequences**: Four failing-first contracts pin tuning/collider round-trip, jump/ground replay, low-step traversal versus tall-step blocking and engine wiring; two module tests pin defaults and invalid steps. Motor snapshots are owned copies and never mutate scenes.

### ADR-405: Add deterministic animation retargeting
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Animation clips and state graphs existed but there were no serializable skeleton mappings or fixed-step target pose evaluation.
- **Decision**: Add an `animation_retarget` module with serializable `BoneMapping` and `RetargetProfile` plus a `RetargetRuntime` that samples an existing source clip each fixed step and maps translated/rotated/scaled poses onto target bone names. Engine owns the profile and runtime, advances the runtime with its fixed clock and exposes `retarget_report()`.
- **Consequences**: Three failing-first contracts pin profile round-trip, deterministic scaled pose replay and engine tick wiring; one module test covers defaults. Empty source clips are guarded so engine ticks remain safe. Snapshots are owned copies and never mutate source clips.

### ADR-406: Add a fixed-step behavior-tree AI runtime
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Behavior trees already evaluated pure facts deterministically but had no stateful fixed-step runtime, serialized blackboard or editor graph editing through the widget layer.
- **Decision**: Add a `behavior_runtime` module with a stateful `BehaviorRuntime` wrapping the existing tree, a JSON-serializable blackboard and recorded status/actions, and a reversible `BehaviorEditor` that lays tree nodes out as retained widgets. Engine advances the runtime on its fixed clock; `EditorSurface` owns the editor with `rebuild_behavior_gui()` and `pick_behavior_gui()`.
- **Consequences**: Five default contracts pin runtime replay, tree JSON compatibility, editor undo/redo, widget picking and engine wiring; a hardware contract renders the graph through the wgpu overlay. Two module tests pin defaults and node validation. Editor history owns tree copies and runtime evaluation never mutates source trees.

### ADR-407: Add a deterministic gameplay ability and effect system
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: No ability definitions, cooldown/resource state or fixed-step effect execution existed in the engine.
- **Decision**: Add a `gameplay_abilities` module with serializable ability definitions, effect specs (damage/heal/buff/debuff), a fixed-step `AbilityRuntime` tracking cooldowns, mana/health/power attributes and timed effects, and a reversible `AbilityEditor` laying definitions/effects out as retained widgets. Engine advances the runtime on its clock; `EditorSurface` exposes `rebuild_ability_gui()` and `pick_ability_gui()`.
- **Consequences**: Five default contracts pin definition round-trip, cast/cooldown/effect replay, editor undo/redo and engine wiring; a hardware contract renders the graph through the wgpu overlay. Two module tests pin effect-kind parsing and editor validation. Runtime snapshots are owned copies and never mutate definitions.

### ADR-408: Add GPU-driven virtual shadow maps
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Directional shadow maps existed but there was no virtual atlas with compute light culling or replayable page assignments.
- **Decision**: Add a `virtual_shadow` module with serializable settings, bounded lights and deterministic caster-to-light page assignments. Add `vsm_cull.wgsl` to count casters per light into a storage buffer, `vsm_depth.wgsl` to rasterize casters into an R32Float atlas, and `vsm_apply.wgsl` to sample the atlas and shade the frame. Add `WgpuDevice::render_virtual_shadows` and engine `virtual_shadow_report()`.
- **Consequences**: Two default contracts pin settings/assignment replay and engine wiring; a hardware contract proves deterministic caster counts and caster-dependent shadowed pixels. One module test pins light-count validation. Snapshots are owned copies and never mutate scene data.

### ADR-409: Add deterministic terrain material splatting
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Terrain clipmaps and PBR texturing existed but there was no layered material splat document, fixed-step mask evaluation or GPU blending path.
- **Decision**: Add a `terrain_splat` module with serializable layers/documents, deterministic height/slope weight masks evaluated per fixed step, a blended CPU sample API, and a reversible editor that refreshes asset-browser cards. Add `terrain_splat.wgsl` and `WgpuDevice::render_terrain_splat`, which uploads the mask and layer parameters and blends them into a shaded fullscreen image. Engine advances the runtime; `EditorSurface` exposes `refresh_splat_browser()`.
- **Consequences**: Five default contracts pin document round-trip, mask replay/blending, editor undo/browser, surface wiring and engine report; a hardware contract proves deterministic pixels and layer-color dependence. Two module tests pin invalid steps and editor reporting. Snapshots are owned copies and never mutate layer documents.

### ADR-410: Add a deterministic ocean surface with inverse-FFT waves
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: No water subsystem existed with a wave spectrum, replayable height field or GPU-rendered surface.
- **Decision**: Add an `ocean_surface` module with serializable spectrum settings and a fixed-step inverse radix-2 FFT synthesis of an evolving complex spectrum. Add `ocean_surface.wgsl` and `WgpuDevice::render_ocean`, which uploads R32Float heights and shades them with normal-derived fresnel/diffuse/specular PBR. Engine advances the runtime and exposes `ocean_report()`.
- **Consequences**: Three default contracts pin settings round-trip, deterministic FFT replay and engine wiring; a hardware contract proves identical repeats and amplitude-dependent pixels. Two module tests pin the FFT kernel and invalid steps. Runtime snapshots are owned copies and never mutate settings.

### ADR-411: Add a versioned save-game slot store
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Atomic JSON file IO existed but there was no save slot format with checksums, schema versions or forward migration.
- **Decision**: Add a `save_game` module with BLAKE2b-128 checksummed slots, schema versioning, corruption detection on load, deterministic sorted slot ordering and in-place migration of legacy schema-1 payloads. Engine owns a store and exposes `save_report()`.
- **Consequences**: Four failing-first contracts pin slot round-trip/corruption, migration, replay and engine wiring; two module tests pin blank labels and corrupt-slot rejection. Stores are owned snapshots and never write to disk unless exported through the existing atomic IO helpers.

### ADR-412: Add a deterministic decal projection system
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: No decal subsystem existed with serialized definitions, fixed-step lifetimes or GPU projection.
- **Decision**: Add a `decal_system` module with serializable definitions, replayable emission/aging and normalized projection parameters. Add `decal_project.wgsl` and `WgpuDevice::render_decals`, which blends active decals in a fullscreen pass. Engine owns a runtime and exposes `decal_report()`.
- **Consequences**: Three default contracts pin definition round-trip, lifetime replay and engine wiring; a hardware contract proves emitted decals change pixels. Two module tests pin invalid steps and lifetime bounds. Runtime snapshots are owned copies and never mutate definitions.

### ADR-413: Add hierarchical gameplay tags
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Abilities, AI and state filtering had no shared hierarchical tag registry or serialized query format.
- **Decision**: Add a `gameplay_tags` module with a sorted dotted-path registry, parent validation, child lookup, serialized `GameplayTagQuery` requirements/exclusions and parent-aware matching. Engine owns a default registry and exposes `tag_report()`.
- **Consequences**: Three failing-first contracts pin hierarchy/serialization, query matching and engine wiring; two module tests pin orphan-parent rejection and empty queries. Registries and queries are owned serializable snapshots.

### ADR-414: Add deterministic volumetric fog
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: No volumetric atmosphere subsystem with serialized settings, density integration or GPU compositing existed.
- **Decision**: Add a `volumetric_fog` module with serializable settings and a fixed-step analytic density integral mirrored in replayable state. Add `fog_integrate.wgsl` to integrate density in compute into a storage buffer, `fog_composite.wgsl` to composite the field, and `WgpuDevice::render_volumetric_fog`. Engine advances the runtime and exposes `fog_report()`.
- **Consequences**: Three default contracts pin settings round-trip/density replay and engine wiring; a hardware contract proves deterministic pixels and density dependence. Two module tests pin invalid steps and range validation. Runtime snapshots are owned copies.

### ADR-415: Add a deterministic gameplay event bus
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Abilities, AI and UI had no shared ordered event delivery with serialized subscriptions or replayable logs.
- **Decision**: Add an `event_bus` module with sorted deterministic subscriptions, fixed-step event logging, ordered subscriber lists, replay-safe JSON serialization and tick-based draining. Engine owns a bus and exposes `event_report()`.
- **Consequences**: Three failing-first contracts pin delivery order, replay and engine wiring; two module tests pin unsubscribed events and duplicate subscriptions. Bus snapshots are owned copies.

### ADR-416: Add deterministic screen-space reflections
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Reflection probes existed but there was no screen-space reflection pass with serialized settings or deterministic ray results.
- **Decision**: Add a `screen_space_reflections` module with serializable settings and fixed-step analytic ray results mirrored in replayable state. Add `ssr_trace.wgsl` to compute reflection hits into a storage buffer, `ssr_composite.wgsl` to blend them, and `WgpuDevice::render_ssr`. Engine advances the runtime and exposes `ssr_report()`.
- **Consequences**: Three default contracts pin settings round-trip/ray replay and engine wiring; a hardware contract proves deterministic pixels and intensity dependence. Two module tests pin invalid steps and cutoff ranges. Runtime snapshots are owned copies.

### ADR-417: Add deterministic screen-space contact shadows
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Virtual shadow maps handled large-scale shadows but there was no screen-space contact shading with serialized settings or GPU compositing.
- **Decision**: Add a `screen_space_contact_shadows` module with serializable settings and fixed-step analytic occlusion mirrored in replayable state. Add `contact_shadows.wgsl` to compute occlusion into a storage buffer, `contact_composite.wgsl` to darken the shaded frame, and `WgpuDevice::render_contact_shadows`. Engine advances the runtime and exposes `contact_shadow_report()`.
- **Consequences**: Three default contracts pin settings round-trip/occlusion replay and engine wiring; a hardware contract proves deterministic pixels and intensity dependence. Two module tests pin invalid steps and sample bounds. Runtime snapshots are owned copies.

### ADR-418: Add deterministic audio reverb zones
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Spatial audio existed but there were no reverb zones with serialized settings, deterministic impulse responses or replayable convolution.
- **Decision**: Add an `audio_reverb` module with serializable zones, a seeded exponential impulse response, listener-distance zone gain, fixed-step state and deterministic convolution. Engine advances the runtime and exposes `reverb_report()`.
- **Consequences**: Four failing-first contracts pin zone round-trip, impulse/convolution replay, listener gain and engine wiring; two module tests pin invalid steps and non-finite input. Runtime snapshots are owned copies.

### ADR-419: Add deterministic animation compression
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Animation clips stored uncompressed f64 keyframes with no quantized serialized format or replayable decompression.
- **Decision**: Add an `animation_compression` module with configurable 1..=16 bit quantization of position/rotation/scale keyframes, deterministic dequantization into existing `Track` values and serializable `CompressedClip` documents. Engine owns default compression settings and exposes `compression_report()`.
- **Consequences**: Three failing-first contracts pin compressed-clip round-trip/decompression, quantization bounds and engine wiring; two module tests pin quantization round-trip and invalid bit depths. Snapshots are owned copies and never mutate source clips.

### ADR-420: Add deterministic texture atlas packing
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Texture data existed but there was no deterministic shelf packer producing serialized, collision-free atlas layouts.
- **Decision**: Add a `texture_atlas` module with padded shelf packing in stable insertion order, serializable `AtlasRect`/`AtlasLayout` snapshots, overflow validation and an engine-owned default packer with `atlas_report()`.
- **Consequences**: Three failing-first contracts pin deterministic placement, collision freedom, serialization/overflow and engine wiring; two module tests pin duplicate ids and reporting. Layouts are owned copies and never mutate texture sources.

### ADR-421: Add GPU-driven mesh cluster LOD
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: LOD groups selected whole-mesh levels on the CPU; there was no per-cluster GPU selection with replayable state.
- **Decision**: Add a `mesh_cluster_lod` module with serializable clusters/groups and a fixed-step distance-based selection runtime mirrored in replayable state. Add `cluster_lod.wgsl` to compute levels in a storage buffer, `cluster_draw.wgsl` to draw tiles colored by level, and `WgpuDevice::render_mesh_clusters`. Engine owns a default runtime and exposes `mesh_cluster_report()`.
- **Consequences**: Three failing-first contracts pin group serialization, selection replay and engine wiring; a hardware contract proves deterministic pixels that change with camera position. Two module tests pin invalid steps and empty groups. Snapshots are owned copies.

### ADR-422: Add GPU-driven particle force fields
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: GPU particle integration existed but had no serialized spatial force fields or compute acceleration.
- **Decision**: Add a `particle_force_fields` module with serializable attract/repel/vortex fields, deterministic acceleration and fixed-step state. Add `particle_forces.wgsl` to accelerate particles in compute, `particle_force_draw.wgsl` to draw them, and `WgpuDevice::render_particle_forces`. Engine owns a default runtime and exposes `force_field_report()`.
- **Consequences**: Three failing-first contracts pin field round-trip, force replay and engine wiring; a hardware contract proves deterministic pixels that change with fields. Two module tests pin invalid steps and radius validation. Snapshots are owned copies.

### ADR-423: Add deterministic reflection probe streaming
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Reflection probes existed but had no bounded priority streaming or serialized settings.
- **Decision**: Add a `reflection_streaming` module with serializable settings/sources, camera-distance priority ranking, bounded resident sets and eviction reports, replayable via JSON. Engine owns a default stream and exposes `reflection_stream_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, priority replay and engine wiring; two module tests pin invalid steps and duplicate ids. Snapshots are owned copies and never mutate probe sources.

### ADR-424: Add deterministic temporal anti-aliasing
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: FXAA existed but there was no temporal accumulation with serialized settings or replayable history.
- **Decision**: Add a `temporal_aa` module with serializable settings and a fixed-step exponential history accumulator that is replayable via JSON. Add `taa_resolve.wgsl` to blend history in compute, `taa_present.wgsl` to display it, and `WgpuDevice::render_temporal_aa`. Engine owns a runtime and exposes `taa_report()`.
- **Consequences**: Three default contracts pin settings round-trip, history replay and engine wiring; a hardware contract proves deterministic pixels that change with history. Two module tests pin invalid frames and blend ranges. Snapshots are owned copies.

### ADR-425: Add deterministic screen-space motion vectors
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Temporal AA existed but had no serialized per-pixel velocity field for reprojection.
- **Decision**: Add a `motion_vectors` module with serializable generation settings and a fixed-step camera-parallax field replayable via JSON. Add `motion_generate.wgsl` to compute vectors into a storage buffer, `motion_present.wgsl` to visualize them, and `WgpuDevice::render_motion_vectors`. Engine owns a runtime and exposes `motion_vector_report()`.
- **Consequences**: Three default contracts pin settings round-trip, field replay and engine wiring; a hardware contract proves deterministic pixels that change with camera motion. Two module tests pin invalid cameras and dimensions. Snapshots are owned copies.

### ADR-426: Add deterministic depth of field
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Post-processing existed but there was no depth-of-field subsystem with serialized focus settings or a replayable circle-of-confusion field.
- **Decision**: Add a `depth_of_field` module with serializable settings, a fixed-step CoC field derived from scene depth and JSON replay. Add `dof_coc.wgsl` to compute CoC in compute, `dof_bokeh.wgsl` to present the defocused image, and `WgpuDevice::render_depth_of_field`. Engine owns a runtime and exposes `dof_report()`.
- **Consequences**: Three default contracts pin settings round-trip, CoC replay and engine wiring; a hardware contract proves deterministic pixels that change with focus distance. Two module tests pin invalid depth and focus. Snapshots are owned copies.

### ADR-427: Add deterministic screen-space ambient occlusion
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Contact shadows existed but there was no screen-space ambient occlusion subsystem with serialized settings or a replayable occlusion field.
- **Decision**: Add an `ambient_occlusion` module with serializable settings, fixed-step depth-difference sampling and JSON replay. Add `ao_generate.wgsl` to compute occlusion in compute, `ao_composite.wgsl` to composite the lit result, and `WgpuDevice::render_ambient_occlusion`. Engine owns a runtime and exposes `ao_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, occlusion replay and engine wiring; a hardware contract proves deterministic pixels that change with AO settings. Two module tests pin invalid depth and radius. Snapshots are owned copies.

### ADR-428: Add deterministic camera motion blur
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Motion vectors existed but there was no motion blur subsystem with serialized shutter settings or replayable velocity accumulation.
- **Decision**: Add a `motion_blur` module with serializable shutter/intensity settings and a fixed-step camera velocity field replayable via JSON. Add `blur_accumulate.wgsl` to integrate a procedurally lit sample along each velocity, `blur_present.wgsl` to display it, and `WgpuDevice::render_motion_blur`. Engine owns a runtime and exposes `blur_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, velocity replay and engine wiring; a hardware contract proves deterministic pixels that change with camera motion. Two module tests pin invalid cameras and shutter ranges. Snapshots are owned copies.

### ADR-429: Add deterministic analytic atmosphere
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Volumetric fog existed but there was no analytic sky/atmosphere subsystem with serialized scattering settings or replayable luminance.
- **Decision**: Add an `atmosphere` module with serializable rayleigh/turbidity/sun settings and a fixed-step sky luminance field replayable via JSON. Add `atmosphere_generate.wgsl` to compute luminance, `atmosphere_present.wgsl` to display the sky, and `WgpuDevice::render_atmosphere`. Engine owns a runtime and exposes `atmosphere_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, sky replay and engine wiring; a hardware contract proves deterministic pixels that change with sun elevation. Two module tests pin invalid sun and turbidity. Snapshots are owned copies.

### ADR-430: Add deterministic filmic tone mapping
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Post-processing existed but there was no tone-mapping subsystem with serialized exposure/curve/gamma settings or a replayable LUT.
- **Decision**: Add a `tone_mapping` module with serializable Reinhard/filmic/ACES curve settings and a fixed-step, replayable LUT. Add `tone_lut.wgsl` to build the curve in compute, `tone_apply.wgsl` to apply it to an HDR frame, and `WgpuDevice::render_tone_mapping`. Engine owns a runtime and exposes `tone_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, LUT replay and engine wiring; a hardware contract proves deterministic pixels that change with exposure. Two module tests pin invalid exposure and curve names. Snapshots are owned copies.

### ADR-431: Add deterministic chromatic aberration
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Post effects existed but there was no chromatic aberration subsystem with serialized strength/radial settings or replayable channel offsets.
- **Decision**: Add a `chromatic_aberration` module with a fixed-step radial/linear offset field replayable via JSON. Add `chromatic_generate.wgsl` to compute offsets, `chromatic_apply.wgsl` to shift source channels, and `WgpuDevice::render_chromatic_aberration`. Engine owns a runtime and exposes `chromatic_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, offset replay and engine wiring; a hardware contract proves deterministic pixels that change with strength. Two module tests pin invalid strength and dimensions. Snapshots are owned copies.

### ADR-432: Add deterministic film grain
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Post effects existed but there was no film-grain subsystem with a serialized seed or replayable noise field.
- **Decision**: Add a `film_grain` module with serializable intensity/monochrome/seed settings and a fixed-step deterministic noise field replayable via JSON. Add `grain_generate.wgsl` to compute noise, `grain_apply.wgsl` to apply it, and `WgpuDevice::render_film_grain`. Engine owns a runtime and exposes `grain_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, noise replay and engine wiring; a hardware contract proves deterministic pixels that change with seed. Two module tests pin invalid dimensions and noise determinism. Snapshots are owned copies.

### ADR-433: Add deterministic wind field
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Vegetation and particle systems existed but had no deterministic wind field with serialized settings or replayable time evolution.
- **Decision**: Add a `wind_field` module with serializable strength/frequency settings and a fixed-step time-evolving vector field replayable via JSON. Add `wind_generate.wgsl` to compute vectors, `wind_present.wgsl` to visualize them, and `WgpuDevice::render_wind_field`. Engine owns a runtime and exposes `wind_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, field replay and engine wiring; a hardware contract proves deterministic pixels that change with time. Two module tests pin invalid time and frequency. Snapshots are owned copies.

### ADR-434: Add deterministic procedural scatter
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Level content existed but there was no deterministic scatter subsystem for replayable vegetation/prop placement.
- **Decision**: Add a `scatter_field` module with serializable bounds/density/seed settings and fixed-step jittered grid placement replayable via JSON. Add `scatter_draw.wgsl` for instanced quad rendering and `WgpuDevice::render_scatter_field`. Engine owns a runtime and exposes `scatter_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, placement replay and engine wiring; a hardware contract proves deterministic pixels that change with seed. Two module tests pin invalid density and bounded placement. Snapshots are owned copies.

### ADR-435: Add deterministic volumetric clouds
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Volumetric fog and atmosphere existed but there was no cloud subsystem with serialized coverage/density or replayable density fields.
- **Decision**: Add a `volumetric_cloud` module with serializable coverage/density settings and a fixed-step cloud density field replayable via JSON. Add `cloud_generate.wgsl` to compute density, `cloud_present.wgsl` to display a cloud-filled sky, and `WgpuDevice::render_volumetric_clouds`. Engine owns a runtime and exposes `cloud_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, density replay and engine wiring; a hardware contract proves deterministic pixels that change with cloud density. Two module tests pin invalid time and coverage. Snapshots are owned copies.

### ADR-436: Add deterministic light cookies
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Lighting existed but there was no light-cookie subsystem with serialized scale/rotation or replayable attenuation.
- **Decision**: Add a `light_cookie` module with serializable scale/rotation settings and a fixed-step rotated radial/grid attenuation field replayable via JSON. Add `cookie_generate.wgsl` to compute attenuation, `cookie_project.wgsl` to project it, and `WgpuDevice::render_light_cookie`. Engine owns a runtime and exposes `cookie_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, attenuation replay and engine wiring; a hardware contract proves deterministic pixels that change with rotation. Two module tests pin invalid rotation and scale. Snapshots are owned copies.

### ADR-437: Add deterministic irradiance volume
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Lightmapping and reflection probes existed but there was no irradiance volume with serialized grid settings or replayable ambient samples.
- **Decision**: Add an `irradiance_volume` module with serializable grid spacing/intensity and a fixed-step ambient sample grid replayable via JSON. Add `irradiance_generate.wgsl` to compute samples, `irradiance_present.wgsl` to visualize a slice, and `WgpuDevice::render_irradiance_volume`. Engine owns a runtime and exposes `irradiance_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, grid replay and engine wiring; a hardware contract proves deterministic pixels that change with intensity. Two module tests pin invalid phase and spacing. Snapshots are owned copies.

### ADR-438: Add deterministic color grading
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Tone mapping existed but there was no color-grading subsystem with serialized lift/gamma/gain/saturation or a replayable multi-channel LUT.
- **Decision**: Add a `color_grading` module with serializable grading settings and a fixed-step three-channel LUT replayable via JSON. Add `grading_lut.wgsl` to build the curve in compute, `grading_apply.wgsl` to apply it with saturation, and `WgpuDevice::render_color_grading`. Engine owns a runtime and exposes `grading_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, LUT replay and engine wiring; a hardware contract proves deterministic pixels that change with lift. Two module tests pin invalid lift and gamma. Snapshots are owned copies.

### ADR-439: Add deterministic subpixel morphological anti-aliasing
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: FXAA and TAA existed but there was no SMAA subsystem with serialized threshold/search settings or replayable edge detection.
- **Decision**: Add an `smaa` module with serializable threshold/search settings and a fixed-step luminance-contrast edge field replayable via JSON. Add `smaa_edges.wgsl` to detect edges in compute, `smaa_blend.wgsl` to blend the anti-aliased result, and `WgpuDevice::render_smaa`. Engine owns a runtime and exposes `smaa_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, edge replay and engine wiring; a hardware contract proves deterministic pixels that change with threshold. Two module tests pin invalid threshold and search. Snapshots are owned copies.

### ADR-440: Add deterministic light shafts
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Volumetric fog and clouds existed but there was no screen-space light shaft subsystem with serialized density/decay or replayable radial accumulation.
- **Decision**: Add a `light_shaft` module with serializable density/decay settings and a fixed-step radial occlusion field replayable via JSON. Add `shaft_accumulate.wgsl` to integrate shafts in compute, `shaft_present.wgsl` to display them, and `WgpuDevice::render_light_shaft`. Engine owns a runtime and exposes `shaft_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, shaft replay and engine wiring; a hardware contract proves deterministic pixels that change with density. Two module tests pin invalid sun and decay. Snapshots are owned copies.

### ADR-441: Add deterministic planar reflections
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Screen-space reflections existed but there was no planar reflection subsystem with serialized plane/roughness or replayable UV offsets.
- **Decision**: Add a `planar_reflection` module with serializable plane/roughness settings and a fixed-step reflection offset field replayable via JSON. Add `planar_offsets.wgsl` to compute offsets, `planar_project.wgsl` to project the reflection, and `WgpuDevice::render_planar_reflection`. Engine owns a runtime and exposes `planar_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, offset replay and engine wiring; a hardware contract proves deterministic pixels that change with plane height. Two module tests pin invalid plane and roughness. Snapshots are owned copies.

### ADR-442: Add deterministic auto exposure
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Tone mapping had a static exposure scalar but no histogram-based eye adaptation.
- **Decision**: Add an `auto_exposure` module (authored by a subagent) with serializable histogram settings and a fixed-step temporal EV adaptation replayable via JSON. Add `exposure_field.wgsl` to generate luminance in compute, `exposure_apply.wgsl` to apply adapted EV, and `WgpuDevice::render_auto_exposure`. Engine owns a runtime and exposes `auto_exposure_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, adaptation replay and engine wiring; a hardware contract proves deterministic pixels that change with time. Two module tests pin invalid time and adaptation. Snapshots are owned copies.

### ADR-443: Add deterministic Verlet cloth
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Physics and animation existed but there was no deterministic Verlet cloth simulation for deformable meshes.
- **Decision**: Add a `cloth` module (authored by a subagent) with serializable grid/damping settings and fixed-step Verlet integration with constraint passes, replayable via JSON. Add `cloth_strain.wgsl` and `cloth_present.wgsl` with `WgpuDevice::render_cloth` for GPU visualization. Engine owns a runtime and exposes `cloth_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, simulation replay and engine wiring; a hardware contract proves deterministic pixels that change with wind. Two module tests pin invalid damping and pinned top row. Snapshots are owned copies.

### ADR-444: Add deterministic day/weather cycle
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Atmosphere, clouds, fog and wind existed but had no serialized time-of-day and weather director.
- **Decision**: Add a `day_cycle` module (authored by a subagent) with serializable cycle settings and a pure sampled sun/daylight/wind/cloud/fog field replayable via JSON. Engine owns a runtime and exposes `day_cycle_report()`. No GPU path is warranted because the subsystem is a CPU-side director.
- **Consequences**: Three failing-first contracts pin settings round-trip, cycle replay and engine wiring; a fourth CPU-only contract verifies two-cycle bounds and replay. Two module tests pin invalid windows and noon/midnight daylight. Snapshots are owned copies.

### ADR-445: Add deterministic screen-space GI
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: AO and SSR existed but there was no screen-space indirect diffuse GI.
- **Decision**: Add a `screen_space_gi` module (authored by a subagent) with serializable radius/samples/intensity and a fixed-step indirect field replayable via JSON. Add `gi_visualize.wgsl` and `WgpuDevice::render_screen_space_gi`. Engine owns a runtime and exposes `gi_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, field replay and engine wiring; a hardware contract proves deterministic intensity-dependent pixels. Two module tests pin invalid samples and time. Snapshots are owned copies.

### ADR-446: Add deterministic subsurface scattering
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Materials existed but there was no subsurface scattering for translucent light transport.
- **Decision**: Add a `subsurface_scattering` module (authored by a subagent) with serializable radius/samples/tint/strength and a fixed-step diffusion field replayable via JSON. Add `sss_visualize.wgsl` and `WgpuDevice::render_subsurface_scattering`. Engine owns a runtime and exposes `sss_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, diffusion replay and engine wiring; a hardware contract proves deterministic strength-dependent pixels. Two module tests pin invalid samples and time. Snapshots are owned copies.

### ADR-447: Add deterministic Voronoi destruction
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Physics had rigid bodies but no deterministic Voronoi fracturing for destructible props.
- **Decision**: Add a `destruction` module (authored by a subagent) with serializable plate/seed settings, seeded Voronoi half-plane clipping, fixed-step impulse integration and JSON replay. Add `destruction_visualize.wgsl` and `WgpuDevice::render_destruction`. Engine owns a runtime and exposes `destruction_report()`.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a hardware contract proves deterministic impulse-dependent pixels. Two module tests pin invalid restitution and area partition completeness. Snapshots are owned copies.

### ADR-448: Add deterministic network link simulation
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Netcode had reliable transport and prediction but no deterministic in-process latency/loss/jitter/reorder harness.
- **Decision**: Add a `net_sim` module (authored by a subagent) with serializable link settings and an LCG-scheduled packet simulator replayable via JSON. Engine owns a simulator and exposes `net_sim_report()`. No GPU path is warranted for integer scheduling.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins deterministic loss/reorder behavior. Two module tests pin invalid settings and LCG determinism. Snapshots are owned copies.

### ADR-449: Add deterministic localization catalogs
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: UI and content cooking had no localization, fallback chains, plurals or QA pseudo-locale support.
- **Decision**: Add a `localization` module (authored by a subagent) with serializable locale settings, entry catalogs and a fixed-step FIFO lookup queue replayable via JSON. Engine owns a runtime and exposes `localization_report()`. Rendering reuses existing font/UI paths.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins fallback/plural determinism. Two module tests pin invalid locales and pseudo purity. Snapshots are owned copies.

### ADR-450: Add deterministic asset reference graph
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Assets tracked forward dependencies but had no reverse index, orphan detection or safe-delete planner.
- **Decision**: Add an `asset_references` module (authored by a subagent) with serializable depth/roots settings, reverse dependency transpose, fixed-step dirty processing and on-demand orphan/delete plans replayable via JSON. Engine owns a runtime and exposes `asset_references_report()`. No GPU path is warranted for a pure graph.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins reverse-transpose and delete-plan behavior. Two module tests pin invalid depth and transpose correctness. Snapshots are owned copies.

### ADR-451: Add deterministic audio dynamics
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Audio covered voices, spatialization and reverb but no compressor/limiter dynamics processing.
- **Decision**: Add an `audio_dynamics` module (authored by a subagent) with serializable threshold/ratio/knee/attack/release/makeup/ceiling settings and a fixed-step soft-knee gain envelope replayable via JSON. Engine owns a runtime and exposes `audio_dynamics_report()`. No GPU path is warranted for scalar DSP.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins peak limiting and unity-ratio pass-through. Two module tests pin invalid ratio and pass-through. Snapshots are owned copies.

### ADR-452: Add deterministic per-entity health
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Abilities owned a flat health attribute but there was no per-entity damage, shield, mitigation, death or regen runtime.
- **Decision**: Add a `health` module (authored by a subagent) with serializable defaults, integer-keyed health components, deterministic damage ordering and JSON replay. Engine owns a runtime and exposes `health_report()`. No GPU path is warranted for scalar state.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins shield, death-once and order independence. Two module tests pin invalid settings and single death. Snapshots are owned copies.

### ADR-453: Add deterministic fuzzy command palette
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Editor keybindings existed but there was no searchable, ranked command palette.
- **Decision**: Add a `command_palette` module (authored by a subagent) with serializable result limits, deterministic subsequence scoring, bounded MRU history and JSON replay. Engine owns a palette and exposes `command_palette_report()`. Existing GUI widgets can render the rows without new shaders.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins ranking and execution determinism. Two module tests pin invalid limits and subsequence scoring. Snapshots are owned copies.

### ADR-454: Add deterministic temporal upscaling
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: TAA blended same-resolution history but there was no internal-to-target resolution reconstruction.
- **Decision**: Add a `temporal_upscale` module (authored by a subagent) with serializable source/target dimensions, Halton jitter, bilinear reconstruction and history blending replayable via JSON. Engine owns a runtime and exposes `upscale_report()`. GPU passes are deferred to a later wave.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins bounded output and jitter sensitivity. Two module tests pin invalid scale and Halton determinism. Snapshots are owned copies.

### ADR-455: Add deterministic rectangular area lights
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Lighting was punctual only; no rectangular emitter type existed.
- **Decision**: Add an `area_light` module (authored by a subagent) with serializable rect lights, golden-ratio sampled irradiance and JSON replay. Engine owns a runtime and exposes `area_light_report()`. GPU projection is deferred to a later wave.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins linearity with intensity. Two module tests pin invalid samples and zero extents. Snapshots are owned copies.

### ADR-456: Add deterministic screen-space refraction
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: SSR handled reflections but no Snell/Beer-Lambert refraction transport existed.
- **Decision**: Add a `screen_space_refraction` module (authored by a subagent) with serializable IOR/thickness/dispersion, deterministic ray-marched offsets and absorption replayable via JSON. Engine owns a runtime and exposes `refraction_report()`. GPU compositing is deferred to a later wave.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins IOR-dependent offsets and absence of NaN. Two module tests pin invalid IOR and bounded offsets. Snapshots are owned copies.

### ADR-457: Add deterministic inventory
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Save games stored opaque payloads but there was no reusable item container with stack/capacity/weight rules.
- **Decision**: Add an `inventory` module (authored by a subagent) with serializable slots/stack/weight settings, transactional add/remove/move operations and JSON replay. Engine owns an inventory and exposes `inventory_report()`. No GPU path is warranted for discrete bookkeeping.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins transactional stacking and capacity. Two module tests pin invalid settings and all-or-nothing adds. Snapshots are owned copies.

### ADR-458: Add deterministic biquad audio filter
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Audio covered voices, spatialization and reverb but not frequency-selective filtering.
- **Decision**: Add an `audio_filter` module (authored by a subagent) with serializable low/high/band-pass settings, RBJ coefficients and a replayable sample recurrence. Engine owns a filter and exposes `audio_filter_report()`. No GPU path is warranted for a sequential recurrence.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins chunk/whole equivalence and high-pass attenuation. Two module tests pin invalid cutoff and DC pass. Snapshots are owned copies.

### ADR-459: Add deterministic subtitle scheduling
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Localization resolved strings but nothing scheduled timed captions for HUD rendering.
- **Decision**: Add a `subtitle_track` module (authored by a subagent) with serializable locale/line/margin settings, timed caption active sets and JSON replay. Engine owns a track and exposes `subtitle_report()`. Text reuses the existing font/UI paths; no new shader.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins active boundaries and priority ordering. Two module tests pin invalid line counts and boundary behavior. Snapshots are owned copies.

### ADR-460: Add deterministic fluid field
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Particle force fields existed but there was no SPH-like fluid density/pressure/viscosity simulation.
- **Decision**: Add a `fluid_field` module (authored by a subagent) with serializable particle/radius/stiffness/viscosity settings and a fixed-step Jacobi update replayable via JSON. Engine owns a runtime and exposes `fluid_report()`. No GPU path is warranted for the authoritative solver.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins viscosity energy behavior and bounds. Two module tests pin invalid counts and time. Snapshots are owned copies.

### ADR-461: Add deterministic ragdoll joints
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Physics had a single revolute joint but no bone-hierarchy ragdoll with pose constraints.
- **Decision**: Add a `ragdoll` module (authored by a subagent) with serializable bone/joint settings and a fixed-step id-ordered constraint pass replayable via JSON. Engine owns a runtime and exposes `ragdoll_report()`. Existing skinned rendering is reused; no new shader.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins constraint convergence and insertion-order independence. Two module tests pin invalid beta and zero mass. Snapshots are owned copies.

### ADR-462: Add deterministic audio occlusion
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Spatial audio had distance/cone attenuation but no geometry occlusion rays.
- **Decision**: Add an `audio_occlusion` module (authored by a subagent) with serializable AABB occluders, deterministic slab intersection and gain clamping replayable via JSON. Engine owns a runtime and exposes `audio_occlusion_report()`. No GPU path or physics dependency is introduced.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins blocked/clear paths and insertion-order independence. Two module tests pin invalid attenuation and rect bounds. Snapshots are owned copies.

### ADR-463: Add deterministic waveform synthesis
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Audio primitives included sine/square/noise but no saw, triangle or wavetable synthesis.
- **Decision**: Add a `waveform_synth` module (authored by a subagent) with serializable waveform/frequency/sample-rate settings and deterministic phase advancement replayable via JSON. Engine owns a synthesizer and exposes `waveform_report()`. No GPU path is warranted for scalar sample generation.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins waveform distinctness. Two module tests pin invalid frequency and saw determinism. Snapshots are owned copies.

### ADR-464: Add deterministic equipment slots
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Inventory tracked item stacks but there was no dedicated equipment slot system.
- **Decision**: Add an `equipment` module (authored by a subagent) with serializable slot lists, transactional equip/unequip and JSON replay. Engine owns equipment and exposes `equipment_report()`. No GPU path is warranted for discrete state.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins replacement and JSON replay. Two module tests pin empty slots and unknown slot rejection. Snapshots are owned copies.

### ADR-465: Add deterministic spawn director
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Prefab libraries existed but there was no deterministic rule-driven spawn scheduling.
- **Decision**: Add a `spawn_director` module (authored by a subagent) with serializable seed/rules, LCG rolls, bounded event capacity and JSON replay. Engine owns a director and exposes `spawn_report()`. No GPU path is warranted for integer scheduling.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins seed determinism and capacity bounds. Two module tests pin invalid capacity and LCG determinism. Snapshots are owned copies.

### ADR-466: Add deterministic motion matching
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Animation state graphs existed but there was no feature-vector pose search.
- **Decision**: Add a `motion_matching` module (authored by a subagent) with serializable sample limits/weights, deterministic weighted distance ranking and JSON replay. Engine owns a database and exposes `motion_match_report()`. No GPU path is warranted for small-vector distance.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins weighting and stable tie-breaks. Two module tests pin invalid limits and id tie-break. Snapshots are owned copies.

### ADR-467: Add deterministic formation AI
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Steering handled single agents but no group slot assignment relative to a leader existed.
- **Decision**: Add a `formation_ai` module (authored by a subagent) with serializable slot/spacing/hysteresis settings, greedy id-ordered assignment and JSON replay. Engine owns a formation and exposes `formation_report()`. No GPU path is warranted for slot bookkeeping.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins heading rotation and insertion-order independence. Two module tests pin invalid capacity and rotation determinism. Snapshots are owned copies.

### ADR-468: Add deterministic crafting
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Inventory and equipment existed but there was no recipe queue with atomic consumption.
- **Decision**: Add a `crafting` module (authored by a subagent) with serializable recipes/stock, FIFO job processing and JSON replay. Engine owns a crafting queue and exposes `crafting_report()`. No GPU path is warranted for discrete bookkeeping.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins atomic failure and FIFO order. Two module tests pin invalid capacity and recipe counts. Snapshots are owned copies.

### ADR-469: Add deterministic perceptual image metrics
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Pixel-diff gates treated every channel shift alike and could emit non-finite PSNR for identical frames.
- **Decision**: Add a `visual_regression` module (authored by a subagent) with serializable golden images, normalized MAE, capped PSNR and global SSIM over Rec.601 luma, replayable via JSON. Engine owns a runtime and exposes `visual_regression_report()`. CPU-only.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins metric monotonicity under perturbation. Two module tests pin buffer validation and ceiling PSNR. Snapshots are owned copies.

### ADR-470: Add deterministic quadric mesh simplification
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Mesh LOD selected existing clusters but never reduced triangle counts.
- **Decision**: Add a `mesh_simplify` module (authored by a subagent) with canonical triangle input, per-vertex quadrics and deterministic edge-collapse ordering replayable via JSON. Engine owns a simplifier and exposes `simplify_report()`. CPU-only.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins canonical permutation invariance and monotonicity. Two module tests pin invalid settings and quadric cost. Snapshots are owned copies.

### ADR-471: Add deterministic view-binned impostor LOD
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Sprites and cluster LOD existed but no azimuth-binned impostor selection with hysteresis.
- **Decision**: Add an `impostor_lod` module (authored by a subagent) with serializable screen-space thresholds, azimuth binning, hysteresis state and billboard-corner helper, replayable via JSON. Engine owns a runtime and exposes `impostor_report()`. CPU selection is authoritative; rendering reuses existing sprite paths.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins bin mapping and hysteresis stability. Two module tests pin invalid bins and camera-facing corners. Snapshots are owned copies.

### ADR-472: Add deterministic path tracing radiance cache
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Lightmapping and GI baked offline but there was no fixed-seed radiance cache for repeated trace passes.
- **Decision**: Add a `path_tracing_cache` module (authored by a subagent) with serializable sample/bounce settings and an LCG-jittered deterministic radiance field replayable via JSON. Engine owns a cache and exposes `path_trace_report()`. CPU-only for the first wave.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins seed sensitivity. Two module tests pin invalid samples and LCG determinism. Snapshots are owned copies.

### ADR-473: Add deterministic build profiles and import presets
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Engine build carried one hard-coded profile descriptor; there was no named profile/preset registry.
- **Decision**: Add a `build_profiles` module (authored by a subagent) with serializable build profiles and import presets, deterministic registration/selection and JSON replay. Engine owns a registry and exposes `build_profiles_report()`. No GPU path is warranted for configuration records.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins canonical registration and atomic selection. Two module tests pin invalid capacity and unknown names. Snapshots are owned copies.

### ADR-474: Add deterministic animation montage composite
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Animation clips had notifies but no composite sections/slots with deterministic advance and fired-notify tracking.
- **Decision**: Add an `animation_montage` module (authored by a subagent) with serializable sections, notifies and blend settings, fixed-step playback and JSON replay. Engine owns a montage and exposes `montage_report()`. Existing animation controllers consume the chosen pose; no new shader.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins notify order and replay. Two module tests pin invalid capacity and single-fire notifies. Snapshots are owned copies.

### ADR-475: Add deterministic loot tables
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Spawn director gated drops by weight but there was no weighted item selection with pity.
- **Decision**: Add a `loot_tables` module (authored by a subagent) with serializable entries/seed/pity, integer-only LCG rolls and JSON replay. Engine owns a loot runtime and exposes `loot_report()`. No GPU path is warranted for integer rolls.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins pity and insertion-order stability. Two module tests pin invalid capacity and unknown tables. Snapshots are owned copies.

### ADR-476: Add deterministic status effects
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Abilities applied instantaneous attribute deltas but had no timed, stackable per-target status registry.
- **Decision**: Add a `status_effects` module (authored by a subagent) with serializable definitions, refresh/stack/independent policies, periodic tick events and JSON replay. Engine owns a status runtime and exposes `status_report()`. No GPU path is warranted for scalar attributes.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins stack policy behavior and order independence. Two module tests pin invalid capacity and unknown effects. Snapshots are owned copies.

### ADR-477: Add deterministic XP progression
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Health, equipment and inventory tracked character state but no XP/level progression curve existed.
- **Decision**: Add a `progression` module (authored by a subagent) with serializable thresholds, checked level-up events, point spending and JSON replay. Engine owns progression tracks and exposes `progression_report()`. No GPU path is warranted for integer math.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins threshold values and level-up stability. Two module tests pin invalid growth and point requirements. Snapshots are owned copies.

### ADR-478: Add deterministic achievement tracker
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Counters existed in progression but no named achievement definitions with one-shot unlocks.
- **Decision**: Add an `achievement_tracker` module (authored by a subagent) with serializable definitions, checked counter accumulation and FIFO unlock log replayable via JSON. Engine exposes `achievements_report()`. CPU-only.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins one-shot unlocks and order stability. Two module tests pin invalid capacity and unknown tables. Snapshots are owned copies.

### ADR-479: Add deterministic quest log
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Objectives existed in scene validation but no runtime quest state machine with counter-driven completion.
- **Decision**: Add a `quest_log` module (authored by a subagent) with serializable quests/objectives, start/progress/fail transitions and JSON replay. Engine exposes `quest_report()`. CPU-only.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins transition stability and no duplicate events. Two module tests pin invalid capacity and invalid start. Snapshots are owned copies.

### ADR-480: Add deterministic dialogue tree
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Localization handled strings but no branching dialogue with replayable choice history.
- **Decision**: Add a `dialogue_tree` module (authored by a subagent) with serializable nodes/choices, bounded history and JSON replay. Engine exposes `dialogue_report()`. CPU-only; existing UI renders the text.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins choice stability and replay. Two module tests pin invalid capacity and unknown begin. Snapshots are owned copies.
### ADR-481: Add deterministic faction reputation
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Quests and dialogue had no persistent faction standing with tier thresholds.
- **Decision**: Add a `faction_reputation` module (authored by a subagent) with serializable thresholds, checked deltas, tier classification and bounded event history replayable via JSON. Engine exposes `faction_report()`. CPU-only.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins tier boundaries. Two module tests pin invalid thresholds and unknown factions. Snapshots are owned copies.

### ADR-482: Add deterministic shop economy
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Inventory tracked items but no buy/sell transaction system with atomic failure.
- **Decision**: Add an `economy_shop` module (authored by a subagent) with serializable items, checked buy/sell transactions and bounded history replayable via JSON. Engine exposes `shop_report()`. CPU-only.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins atomic failure and order independence. Two module tests pin invalid capacity and unknown items. Snapshots are owned copies.

### ADR-483: Add deterministic fog of war
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Volumetric fog rendered atmosphere but there was no 2D explored/visible grid for strategy views.
- **Decision**: Add a `fog_of_war` module (authored by a subagent) with serializable radius/fade thresholds, reveal falloff and monotone decay replayable via JSON. Engine exposes `fog_of_war_report()`. CPU-only; existing UI can render the grid.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins reveal locality and fade monotonicity. Two module tests pin invalid radius and local reveal. Snapshots are owned copies.

### ADR-484: Add deterministic procedural noise
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Terrain and VFX had fixed patterns but no replayable fractal value/gradient noise field.
- **Decision**: Add a `procedural_noise` module (authored by a subagent) with serializable octaves/seed/frequency, deterministic lattice hashing and a cached field replayable via JSON. Engine exposes `noise_report()`. CPU-only.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins seed/frequency sensitivity. Two module tests pin invalid octaves and sample determinism. Snapshots are owned copies.

### ADR-485: Add deterministic cooldown manager
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Abilities had per-ability cooldowns but no generic reusable readiness tracker with events.
- **Decision**: Add a `cooldown_manager` module (authored by a subagent) with serializable capacity, fixed-step decrement, readiness gating and event history replayable via JSON. Engine exposes `cooldown_report()`. CPU-only.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins readiness gating and event order. Two module tests pin invalid capacity and trigger gating. Snapshots are owned copies.

### ADR-486: Add deterministic curve evaluator
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Animation clips had keys but no generic replayable curve sampler with interpolation policies.
- **Decision**: Add a `curve_evaluator` module (authored by a subagent) with serializable keys, linear/step/cubic interpolation and clamped evaluation replayable via JSON. Engine exposes `curve_report()`. CPU-only.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins interpolation distinctness. Two module tests pin invalid ids and monotone evaluation. Snapshots are owned copies.

### ADR-487: Add deterministic procedural name generator
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `name_generator` module (authored by a subagent) with seeded LCG syllable selection, style tables and a bounded FIFO name log replayable via JSON. Engine exposes `name_report()`. CPU-only.
- **Context**: World and character authoring had no deterministic procedural name source.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins seed/style divergence. Two module tests pin invalid ranges and determinism. Snapshots are owned copies.

### ADR-488: Add deterministic hitstop
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Gameplay had no reusable fixed-tick time-freeze with bounded event history.
- **Decision**: Add a `hitstop` module (authored by a subagent) with serializable timescale/frame caps, one-tick decrement and event log replayable via JSON. Engine exposes `hitstop_report()`. CPU-only.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins timescale expiry and replay. Two module tests pin invalid timescale and duplicate requests. Snapshots are owned copies.

### ADR-489: Add deterministic audio ducking
- **Date**: 2026-11-29
- **Status**: Accepted
- **Context**: Dynamics processing existed but no sidechain ducking driven by an external detector.
- **Decision**: Add an `audio_ducking` module (authored by a subagent) with serializable threshold/reduction/attack/release/hold, frame-counted envelope and JSON replay. Engine exposes `ducking_report()`. CPU-only.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins ducking and recovery. Two module tests pin invalid reduction and loud-detector ducking. Snapshots are owned copies.

### ADR-490: Add deterministic tween engine
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `tween_engine` module (authored by a subagent) with serializable tweens, five easing policies, complete events and JSON replay. Engine exposes `tween_report()`. CPU-only.
- **Context**: Animation blending existed but no generic value-tween runtime with deterministic easing and completion events.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins easing distinctness and completion replay. Two module tests pin invalid capacity and bounded easing. Snapshots are owned copies.

### ADR-491: Add deterministic spatial hash
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `spatial_hash` module (authored by a subagent) with serializable cell size, deterministic bucket rebuild and sorted radius queries replayable via JSON. Engine exposes `spatial_report()`. CPU-only.
- **Context**: Broadphase handled physics pairs but there was no reusable 2D spatial index for gameplay queries.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins query locality and insertion-order independence. Two module tests pin invalid cell size and local queries. Snapshots are owned copies.

### ADR-492: Add deterministic frame budget tracker
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `frame_budget` module (authored by a subagent) with serializable budget/threshold, fixed-point warn comparison and bounded sample history replayable via JSON. Engine exposes `budget_report()`. CPU-only; no wall clock.
- **Context**: Profiling existed but no deterministic per-tick frame-budget accounting with replayable samples.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins over-budget counting and replay. Two module tests pin invalid budget and expensive-stage flags. Snapshots are owned copies.

### ADR-493: Add deterministic event scheduler
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add an `event_scheduler` module (authored by a subagent) with serializable capacities, tick-ordered firing, cancellation and bounded history replayable via JSON. Engine exposes `scheduler_report()`. CPU-only.
- **Context**: The event bus dispatched immediately but there was no deterministic delayed-event clock.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins ordering and cancellation. Two module tests pin invalid capacity and tick ordering. Snapshots are owned copies.

### ADR-494: Add deterministic loadout presets
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `loadout` module (authored by a subagent) with serializable item slots, canonical ordering, apply/clear state and JSON replay. Engine exposes `loadout_report()`. CPU-only.
- **Context**: Equipment tracked equipped items but no reusable named loadout presets existed.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins slot ordering and active clearing. Two module tests pin invalid capacity and unknown loadouts. Snapshots are owned copies.

### ADR-495: Add deterministic hit feedback
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `hit_feedback` module (authored by a subagent) with serializable crit/block multipliers, bounded event history and per-target totals replayable via JSON. Engine exposes `feedback_report()`. CPU-only.
- **Context**: Health tracked damage but no game-feel hit classification with deterministic multipliers and totals.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins multiplier ordering and replay. Two module tests pin invalid multipliers and miss behavior. Snapshots are owned copies.

### ADR-496: Add deterministic patrol path progress
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `patrol_path` module (authored by a subagent) with serializable waypoints, fixed-step traversal, wait states and wrap replayable via JSON. Engine exposes `patrol_report()`. CPU-only.
- **Context**: Navigation handled routing but no reusable waypoint patrol progress with waits existed.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins wrap/wait stability. Two module tests pin invalid speed and wrapping. Snapshots are owned copies.

### ADR-497: Add deterministic resource nodes
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `resource_node` module (authored by a subagent) with serializable capacity/regen, bounded harvest events and JSON replay. Engine exposes `nodes_report()`. CPU-only.
- **Context**: Inventory tracked gathered items but no harvestable world nodes with regeneration existed.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins bounded regen. Two module tests pin invalid capacity and bounded harvest. Snapshots are owned copies.

### ADR-498: Add deterministic visibility budget
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `visibility_budget` module (authored by a subagent) with serializable candidate budget, hysteresis ranking and bounded selection replayable via JSON. Engine exposes `visibility_report()`. CPU-only.
- **Context**: HiZ culling tested visibility but no gameplay-facing budget scheduler with hysteresis existed.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins hysteresis retention. Two module tests pin invalid budget and bounded selection. Snapshots are owned copies.

### ADR-499: Add deterministic lag compensation history
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `lag_compensation` module (authored by a subagent) with serializable snapshot capacity/rewind bound, FIFO history and bounded rewind replayable via JSON. Engine exposes `lag_report()`. CPU-only.
- **Context**: Netcode prediction existed but no bounded snapshot history for deterministic rewind.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins rewind/cap behavior. Two module tests pin invalid capacity and rewind bounds. Snapshots are owned copies.

### ADR-500: Add deterministic ambient audio zones
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add an `ambient_audio` module (authored by a subagent) with serializable zone rectangles, loudest-zone selection and blended mix replayable via JSON. Engine exposes `ambient_report()`. CPU-only.
- **Context**: Reverb zones existed but no general ambient audio zone selection with blend state.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins loudest-zone selection. Two module tests pin invalid blend and zone selection. Snapshots are owned copies.

### ADR-501: Add deterministic footstep surfaces
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `footstep_surfaces` module (authored by a subagent) with serializable surface regions, lowest-id selection, material multipliers and bounded step history replayable via JSON. Engine exposes `surfaces_report()`. CPU-only.
- **Context**: Audio had no way to classify a footstep position into a material surface.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins region selection and multiplier stability. Two module tests pin invalid gain and distinct multipliers. Snapshots are owned copies.

### ADR-502: Add deterministic audio playlist
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add an `audio_playlist` module (authored by a subagent) with serializable tracks, sequential/loop/shuffle modes and bounded play events replayable via JSON. Engine exposes `playlist_report()`. CPU-only.
- **Context**: Audio voices existed but no deterministic music playlist scheduler with seeded shuffle.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins mode divergence. Two module tests pin invalid capacity and loop wrapping. Snapshots are owned copies.

### ADR-503: Add deterministic save migration planner
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `save_migration` module (authored by a subagent) with serializable version steps and deterministic plan generation replayable via JSON. Engine exposes `migration_report()`. CPU-only.
- **Context**: Save slots persisted payloads but no explicit migration planner with ordered steps.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins multi-step order and invalid versions. Two module tests pin invalid versions and plan determinism. Snapshots are owned copies.

### ADR-504: Add deterministic settings registry
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `settings_registry` module (authored by a subagent) with serializable key/value/category records, bounded change history and JSON replay. Engine exposes `settings_report()`. CPU-only.
- **Context**: Project configuration had no replayable in-memory registry with change history.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins FIFO history. Two module tests pin invalid capacity and old-value recording. Snapshots are owned copies.

### ADR-505: Add deterministic skill tree
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `skill_tree` module (authored by a subagent) with serializable nodes, parent-gated spend/refund and JSON replay. Engine exposes `skills_report()`. CPU-only.
- **Context**: Progression tracks XP but no replayable skill tree with prerequisites and refunds existed.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins parent gating/refund. Two module tests pin invalid capacity and parent requirements. Snapshots are owned copies.

### ADR-506: Add deterministic entity labels
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add an `entity_labels` module (authored by a subagent) with serializable key/value labels, bounded change events and sorted queries replayable via JSON. Engine exposes `labels_report()`. CPU-only.
- **Context**: Gameplay tags classified entities but no generic named metadata registry with history existed.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins query ordering. Two module tests pin invalid capacity and sorted query. Snapshots are owned copies.

### ADR-507: Add deterministic replay bookmarks
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `replay_bookmarks` module (authored by a subagent) with serializable tick-stamped labels, ordered insertion, jump queries and JSON replay. Engine exposes `bookmarks_report()`. CPU-only.
- **Context**: Replay storage existed but no deterministic bookmark index with stable ids and labels.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins mark order and jump. Two module tests pin invalid capacity and ordering. Snapshots are owned copies.

### ADR-508: Add deterministic AI blackboard
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add an `ai_blackboard` module (authored by a subagent) with serializable TTL entries, bounded change history and JSON replay. Engine exposes `blackboard_report()`. CPU-only.
- **Context**: Behavior trees had no generic TTL-scoped key/value store with replayable expiry events.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins TTL expiry. Two module tests pin invalid capacity and expiry. Snapshots are owned copies.

### ADR-509: Add deterministic camera target lock
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `camera_target_lock` module (authored by a subagent) with serializable targets, heading-based scoring, switch hysteresis and JSON replay. Engine exposes `lock_report()`. CPU-only.
- **Context**: Camera rigs existed but no deterministic target-lock selection with hysteresis.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins selection and hysteresis. Two module tests pin invalid distance and heading selection. Snapshots are owned copies.

### ADR-510: Add deterministic crafting station queue
- **Date**: 2026-11-29
- **Status**: Accepted
- **Decision**: Add a `crafting_station` module (authored by a subagent) with serializable jobs, fixed-speed countdown, bounded FIFO outputs and JSON replay. Engine exposes `station_report()`. CPU-only.
- **Context**: Crafting recipes existed but no timed station queue with deterministic completion order.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins FIFO output bounds. Two module tests pin invalid speed and completion. Snapshots are owned copies.

### ADR-511: Add deterministic particle emitter shapes
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Add a `particle_emitter_shapes` module (authored by a subagent) with serializable LCG-driven shape sampling (point/circle/box/ring/sphere), bounded FIFO sample cache and JSON replay. Engine exposes `emitter_report()`. CPU-only.
- **Context**: Particle systems existed but no deterministic, replayable shape sampler with a seeded generator.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins shape distinctness. Two module tests pin invalid dimensions and emit determinism. Snapshots are owned copies.

### ADR-512: Add deterministic replay speed control
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Add a `replay_speed` module (authored by a subagent) with serializable tick-stamped speed keys, clamped current speed and accumulated position, replayable via JSON. Engine exposes `replay_speed_report()`. CPU-only.
- **Context**: Replay storage and bookmarks existed but no deterministic playback-speed timeline with seeks.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins speed-key position changes. Two module tests pin invalid ranges and speed keys. Snapshots are owned copies.

### ADR-513: Add deterministic terrain erosion
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Add a `terrain_erosion` module (authored by a subagent) with serializable Jacobi erosion passes over a bounded heightmap, strength/capacity clamping and JSON replay. Engine exposes `erosion_report()`. CPU-only.
- **Context**: Terrain clipmaps existed but no deterministic replayable erosion field.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins bounded heights and strength sensitivity. Two module tests pin invalid dimensions and determinism. Snapshots are owned copies.

### ADR-514: Harden waves 34-35 from peer review
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Fix reviewed defects: station uses monotonic job ids and validates duplicate ids/output capacity on restore; camera serialization is exact and never emits null for validated finite values; blackboard restore requires complete arrays, unique keys and sane event ticks; erosion bounds strength/capacity, clamps heights, commits passes atomically and validates schema/f32 range; emitter caps particle batches and requires complete snapshots; speed settings require `max_keys`; engine reports expose runtime state for all wave 34-35 modules.
- **Context**: Peer review found duplicate live job ids, unbounded rounding, silently normalized snapshots and non-atomic erosion steps.
- **Consequences**: Nine failing-first contracts in `wave36_hardening_parity.rs` pin each defect; all 16 wave 34-35 parity contracts plus the new nine pass. Snapshots are owned copies.

### ADR-515: Add deterministic projectile ballistics
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Add a `projectile_ballistics` module (authored by a subagent) with serializable Euler trajectories, drag/gravity integration, monotonic ids and strict JSON replay. Engine exposes `ballistics_report()`. CPU-only.
- **Context**: No deterministic replayable projectile simulation existed.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins gravity descent. Two module tests pin invalid physics and deterministic spawn/step. Snapshots are owned copies.

### ADR-516: Add deterministic weather zones
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Add a `weather_zones` module (authored by a subagent) with serializable radial zones, lowest-id containment arbitration, blended rain/wind and strict JSON replay. Engine exposes `weather_report()`. CPU-only.
- **Context**: Day cycle and wind fields existed but no replayable localized weather blending.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins containment and blend convergence. Two module tests pin invalid blend and zone selection. Snapshots are owned copies.

### ADR-517: Add deterministic inventory weight accounting
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Add an `inventory_weight` module (authored by a subagent) with serializable weighted items, overflow-safe capacity checks and strict JSON replay. Engine exposes `weight_report()`. CPU-only.
- **Context**: Inventory existed but had no replayable weight/capacity accounting.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins capacity enforcement. Two module tests pin invalid capacity and enforcement. Snapshots are owned copies.

### ADR-518: Harden wave 37 from peer review
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Make ballistics steps atomic and speed checks overflow-safe via `hypot`, require contiguous 1-based projectile ids on restore, normalize weather containment by radius to avoid squared overflow, and expose complete runtime/settings state in engine reports for all three wave 37 modules.
- **Context**: Peer review found partial mutations on rejected steps, squared-magnitude under/overflow and false containment for extreme radii.
- **Consequences**: Four failing-first contracts in `wave38_hardening_parity.rs` pin each defect; all 12 wave 37 parity contracts plus the new four pass. Snapshots are owned copies.

### ADR-519: Add deterministic AI cover system
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Add a `cover_system` module (authored by a subagent) with serializable cover points, quality/distance/facing scoring, lowest-id tie-break and strict JSON replay. Engine exposes `cover_report()`. CPU-only.
- **Context**: AI had perception and steering but no deterministic replayable cover-point selection.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins selection quality and distance. Two module tests pin invalid quality and best-cover selection. Snapshots are owned copies.

### ADR-520: Add deterministic damage zones
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Add a `damage_zones` module (authored by a subagent) with serializable radial damage volumes, resistance-scaled accumulation, bounded entity state and strict JSON replay. Engine exposes `damage_report()`. CPU-only.
- **Context**: Health existed but no replayable volume-based damage accumulation with resistance.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins resistance and replay equality. Two module tests pin invalid resistance and determinism. Snapshots are owned copies.

### ADR-521: Add deterministic lightning system
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Add a `lightning_system` module (authored by a subagent) with a seeded LCG strike scheduler, interval gating, bounded FIFO strike history and strict JSON replay. Engine exposes `lightning_report()`. CPU-only.
- **Context**: Atmosphere and weather existed but no deterministic replayable lightning strike timeline.
- **Consequences**: Three failing-first contracts pin settings round-trip, replay and engine wiring; a fourth pins interval firing and replay equality. Two module tests pin invalid interval and determinism. Snapshots are owned copies.

### ADR-522: Mark Rust paths as secret-scan false positives
- **Date**: 2026-11-30
- **Status**: Accepted
- **Decision**: Add `# aikit:allow-secret -- Rust module path, not a credential` pragmas to 24 lines where the rebuilt native secret scanner treats `use keystone::...` and `crate::module::Variant` paths as high-entropy values.
- **Context**: A rebuilt AIKit gate binary stopped reusing cached passing logs and surfaced long-standing false positives, blocking every keystone gate.
- **Consequences**: No production behavior changes; the secrets gate now reports clean and the other ten gates can run again. Each pragma carries an explicit reason.

