# Subagent verification audit: landing a new subsystem in `projects/keystone`

## Scope and evidence base

Read-only audit of the nested git repo at `projects/keystone` (NOT the AIKit root repo). Evidence: `git log -12`, full diffs of `71de6e8` (light shafts), `17370e4` (SMAA), `f2c67e2` (color grading), `848e8e7` (irradiance volume), plus the companion `record` and `complete` commits `12822fc`/`2c092ba`, the current in-progress `planar_reflection` worktree, `.aikit/project.json`, `.agents/skills/aikit/{SKILL,projects}.md`, `README.md`, `RUST.md`, `GPU_PARITY.md`, `Cargo.toml` and `aikit.exe --help`. No source, docs, ledgers or git state were modified.

### The repeatable 3-commit cadence

Every subsystem lands as a triplet, ~8-10 seconds apart (timestamps from `git log --date=iso-strict`):

1. `feat(render): add deterministic <name>` - all code, shaders, docs and ADR; exactly 13 files.
2. `chore(keystone): record <name>` - ledger writes: reset `active_task` to in-progress phase 4 with the new `keystone-<name>-v1` task id, append phase-1 (grounded), phase-2 (plan, with impact assessment) and phase-4 (milestone 3/3, `--checklists passed`) checkpoints, archive the previous completed task.
3. `chore(keystone): complete <name>` - `active_task` -> phase 5 `completed`, `completed_head` = the record commit, plus a `delivery` checkpoint appended to the ledger and archive.

The 13 files of the `feat` commit (keep this as the explicit `git add` list):

- `.aikit/codebase_map.md`, `.aikit/decisions.md`
- `CHANGELOG.md`, `README.md`, `RUST.md`
- `assets/shaders/<prefix>_<compute-verb>.wgsl`, `assets/shaders/<prefix>_<present-verb>.wgsl`
- `src/engine.rs`, `src/gpu_device.rs`, `src/lib.rs`, `src/<module>.rs`
- `tests/suite/<module>_parity.rs`, `tests/suite/mod.rs`

---

## 1. Failing-first test workflow

**Ledger first (Phases 1-2).** Checkpoint the gap at phase 1 and the plan at phase 2 with the four impact fields. Recent plan text is the fixed 3-milestone shape:

`[1/3] Failing-first settings replay and hardware screenshot contracts; [2/3] implement <module> with compute <field> and wgpu present; [3/3] ADR docs full suite and strict gates`

`--risks` is the standard four-part string: `contract: new module, WGSL compute/present shaders, wgpu method, engine field; dependency: storage buffers; concurrency: one invocation per texel; state: snapshots are owned copies`.

**Write the test before the implementation.** Create `tests/suite/<module>_parity.rs` with exactly four tests (three default + one GPU-gated) and a local `TestGame` stub implementing `k::plugin::GameModule` (`name`, `build_scene`, `update`, `snapshot`, `actions`, `status`):

1. `settings_serialize_and_validate` - round-trip `from_json(&to_json())`, assert a report field, assert two invalid-settings cases return `Err`.
2. `<field>_replays` - build runtime, `from_json(&to_json())` replay, loop 3 steps asserting report equality each step, assert `tick`, field length, finite/bounded values, `NaN` step errors, and a changed-settings runtime gives different field values.
3. `engine_exposes_<module>` - `Engine::new(TestGame, None).unwrap()` then assert `engine.<x>_report()[...]` equals the default.
4. `#[cfg(feature = "gpu")] fn hardware_<param>_changes_pixels` - `let Some(device) = WgpuDevice::new() else { return; };`, render twice with the same runtime and assert byte equality, assert some pixel > 0, render a runtime with a different parameter and `assert_ne!`.

Add two unit tests in `src/<module>.rs` under `#[cfg(test)] mod tests`: invalid step parameter (NaN) and invalid settings bound.

**Register the suite.** `tests/all.rs` is the single harness (`//! Consolidated integration test harness (ADR-360): one binary for every suite module.` then `mod suite;`). Add one line at EOF of `tests/suite/mod.rs`: `mod <module>_parity;`. Never create a new top-level `tests/*.rs` binary (hygiene rule `rust-test-bin-explosion`).

**Exact commands** (PowerShell; `cargo` is pinned by `rust-toolchain.toml` to GNU target `x86_64-pc-windows-gnu` via `.cargo/config.toml`):

```powershell
# Default deterministic shield (this is project.json test_command and the README canonical gate)
cargo test --quiet
# Targeted while failing-first / iterating
cargo test <module>_parity
# GPU tier - compiles and RUNS the #[cfg(feature = "gpu")] hardware test
cargo test --quiet --features "gpu"
cargo test --features "gpu" --test all <module>_parity
# Documented extended tier (GPU_PARITY.md)
cargo test --quiet --features full
# Release gate from project.json / README "Full gate"
cargo build --release
cargo build --release --features full
```

Run the default command on the test-only commit and confirm it fails before writing the module; then implement and re-run both default and GPU commands. The milestone checkpoint records the resulting total (e.g. light shafts: `full suite 1143 tests, 11/11 gates pass`).

---

## 2. Module and engine wiring

**`src/lib.rs`** - insert one alphabetically placed line among the `pub mod` declarations (light shaft went between `light_cookie` and `lightmapping`; planar reflection between `persistence` and `platform_launch`): `pub mod <module>;`.

**`src/<module>.rs`** - the fixed shape (names vary by subsystem: `Shaft*`, `Smaa*`, `Grading*`, `Irradiance*`, `Planar*`):

- `Settings` with public `width: usize, height: usize` plus 2 tuning `f64`s; `new(...) -> Result<Self>` validating zero dimensions, non-finite and out-of-range values; `to_json`, `from_json` (uses `as_u64`/`as_f64` with `unwrap_or(0)`/`unwrap_or(f64::NAN)` so bad JSON fails validation), `report`.
- `Runtime` with `settings`, the 2nd tuning state, a `Vec<f32>` or `Vec<(f32,f32)>` field, `tick: u64`; `new` allocates `width*height` texels, calls `step(...)` once; accessors `settings()`, `<field>()`, `<param>()`; `step` validates finiteness, recomputes every texel with deterministic trig, updates state and `tick += 1`; `to_json` with `schema: 1`, `settings`, params, field array, `tick`; `from_json` re-creates, re-steps, validates array length, overwrites field values and finally `runtime.tick = value["tick"]`; `report` with `schema`, `tick`, tuning params, `texels`.
- 2 unit tests as described above.

**`src/engine.rs`** - exactly four edit sites:

1. Struct field, with a doc comment, immediately after the last `*_runtime` field and before `step: f64`: `/// <Human> state.` + `pub <x>_runtime: crate::<module>::<Runtime>,`.
2. Construction in `Engine::new`, inserted before the other recent runtime constructions (light shaft and planar reflection were inserted just before `smaa_runtime`):
   `let <x>_runtime = crate::<module>::<Runtime>::new(crate::<module>::<Settings>::new(64, 48, <defaults>).expect("default ... settings are valid")).expect("default ... runtime is valid");`
3. Struct-literal field list in the returned `Engine`: add `<x>_runtime` to the tail of the runtime sequence immediately before `step: 1.0 / 60.0`. **Missing this is a compile error.**
4. Report method next to the other `*_report()` methods: `pub fn <x>_report(&self) -> serde_json::Value { self.<x>_runtime.report() }`.

---

## 3. WGPU wiring (`src/gpu_device.rs`)

**Method insertion marker.** Insert the new method immediately before the comment `/// Render a deferred viewport preview for the node-graph editor.` / `pub fn render_node_graph_preview(`. The preceding method ends with `self.read_texture_rgba(&target.color, width, height)`. The exact signature used every time:

`#[cfg(feature = "gpu")] pub fn render_<x>(&self, runtime: &crate::<module>::<Runtime>, width: u32, height: u32) -> Result<Vec<u8>>`

Body outline (mirrors `render_light_shaft` / `render_planar_reflection`): reject zero dimensions with `KeystoneError::invalid(...)`; build CPU field buffer with `create_buffer_init` + `bytemuck_cast(...)` (flatten `Vec<(f32,f32)>` into `Vec<f32>` first for pairs); build uniform; build compute shader/pipeline/bind group; `let target = self.shared_target(width, height);`; build present shader/render pipeline/bind group; one command encoder with a compute pass then a render pass; `self.queue.submit(std::iter::once(encoder.finish()));`; finish with `self.read_texture_rgba(&target.color, width, height)`.

**Shader const insertion marker.** Append the two `include_str!` consts immediately after the last existing shader const (`SHAFT_PRESENT_SHADER` today; previously `SMAA_BLEND_SHADER`) and before `#[cfg(feature = "gpu")] const GBUFFER_SHADER`. These consts are NOT feature-gated:

`const <PREFIX>_COMPUTE_SHADER: &str = include_str!("../assets/shaders/<prefix>_<verb>.wgsl");`
`const <PREFIX>_PRESENT_SHADER: &str = include_str!("../assets/shaders/<prefix>_<verb>.wgsl");`

**Shader naming convention** (`assets/shaders/`): `<subsystem>_<compute-verb>.wgsl` + `<subsystem>_<display-verb>.wgsl` - `shaft_accumulate`/`shaft_present`, `smaa_edges`/`smaa_blend`, `grading_lut`/`grading_apply`, `irradiance_generate`/`irradiance_present`, `planar_offsets`/`planar_project`. Compute entry point is always `cs_main` with `@workgroup_size(64)`; present entry points `vs_main` (fullscreen triangle, 3 corners) and `fs_main` (`@location(0) vec4<f32>`).

**Uniform layout convention.** `let mut params = vec![0u8; 32];` - exactly two 16-byte `vec4<f32>` slots. Slot 0 = `[width as f32, height as f32, 0.0, 0.0]`; slot 1 = the subsystem params (e.g. `[density, decay, sun_x, sun_y]`, or `[plane, roughness, 0.0, 0.0]`). Write each f32 with `to_le_bytes()` into `[index*4..index*4+4]` and `[16+index*4..16+index*4+4]`. WGSL mirrors this with `struct Params { viewport: vec4<f32>, <params>: vec4<f32>, };` bound at `@group(0) @binding(1) var<uniform> u: Params;`.

**Bind group pattern.** `@group(0) @binding(0)` is the field buffer: `var<storage, read_write> array<f32-or-vec2<f32>>` in compute, `var<storage, read>` in fragment. Rust layout: bindings 0 = `Storage { read_only: false }` with `ShaderStages::COMPUTE` (or `read_only: true` with `FRAGMENT`), binding 1 = `Uniform`, both `has_dynamic_offset: false, min_binding_size: None`; `bind_group_layouts: &[Some(&layout)]`; bind group entries use `buffer.as_entire_binding()`. Dispatch `count.div_ceil(64)` workgroups; render pass clears to BLACK with `StoreOp::Store`, `Rgba8Unorm`, `draw(0..3, 0..1)`.

**Readback.** `read_texture_rgba` returns packed RGB (drops alpha), `(width*height*3)` bytes, with 256-byte row alignment mapped through a mutex-guarded reusable buffer. That is why hardware tests assert `pixels.len() == width * height * 3`.

---

## 4. Docs and gates

- **ADR** - append (never insert or renumber) to `<project>/.aikit/decisions.md`. Latest is ADR-440 (light shafts); next is ADR-441. Format: `### ADR-<n>: Add deterministic <name>`, `- **Date**: 2026-11-29`, `- **Status**: Accepted`, then Context / Decision / Consequences one-liners. Prefer the CLI so the ID is read under lock: `aikit adr keystone --title "... " --context "..." --decision "..." --consequences "..."` (or `aikit.exe` at `rust/prebuilt/win32-x64/aikit.exe`).
- **CHANGELOG.md** - one `- Added deterministic <name> with ... .` line at the top of `## Unreleased`.
- **README.md** - one backticked module line in the module list next to `smaa`, e.g. `` `light_shaft` accumulates replayable screen-space god rays from a sun position. ``
- **RUST.md** - one table row next to the `smaa` row: `| <module> | rendering | Replayable ... |`.
- **Codebase map** - regenerate with `python scripts/update_knowledge_base.py --workspace projects/keystone` (write mode; the feat commits show `rust (425 file(s))` -> `rust (427 file(s))`). Verify with `python scripts/update_knowledge_base.py --check --workspace projects/keystone`. CLI shortcut from the runbook is `aikit update-kb --workspace projects/keystone` / `aikit update-kb --check --workspace projects/keystone` (note: `update-kb` is not a top-level subcommand of the prebuilt exe; the script is the reliable path).
- **Strict gate** - `aikit check keystone --strict` (or the prebuilt exe). `--strict` exits 1 on a dirty tree BEFORE running gates; plain `aikit check keystone` exits 0 clean / 3 dirty / 1 failed. Gates actually run: `cargo test --quiet` (`test_command`), `cargo run --quiet -- --describe`, `cargo test --quiet testing::tests`, `cargo test --quiet --bin keystone simulate_trace_hash_is_pinned`, headless render, `cargo build --release`, dogfood, hygiene scan and secret scan. Record `checklists: passed` in the Phase 4 checkpoint only after it passes.
- **Commit staging (explicit names only, never `git add .`)** - the 13 files listed in the evidence section. Conventional subject: `feat(render): add deterministic <name>` (validate with `aikit disruption-recovery --validate-commit "<msg>"` if available).
- **Ledger commands** (all with `--agent opencode:hy4-flash-free`; sub-agents may NOT write the ledger - the orchestrating session does):

```powershell
aikit checkpoint keystone --task keystone-<name>-v1 --phase-num 1 --desc "<gap>" --agent opencode:hy4-flash-free
aikit checkpoint keystone --task keystone-<name>-v1 --phase-num 2 --desc "[1/3] ..." --why "..." --benefits "..." --risks "contract: ...; dependency: ...; concurrency: ...; state: snapshots are owned copies" --mitigation "..." --agent opencode:hy4-flash-free
# after Phase 4 is green:
aikit checkpoint keystone --task keystone-<name>-v1 --phase-num 4 --checklists passed --desc "[milestone 3/3] <name> landed in <sha>: ... full suite <N> tests, 11/11 gates pass" --agent opencode:hy4-flash-free
git add .aikit/task_ledger.json .aikit/task_ledger_archive.jsonl; git commit -m "chore(keystone): record <name>"
aikit complete keystone --task keystone-<name>-v1 --agent opencode:hy4-flash-free
git add .aikit/task_ledger.json .aikit/task_ledger_archive.jsonl; git commit -m "chore(keystone): complete <name>"
# one-step alternative ONLY when push delivery is authorized:
aikit deliver keystone --task keystone-<name>-v1 --agent opencode:hy4-flash-free [--push]
```

---

## 5. Common failure modes seen in recent work

- **Tick off-by-one after `new()` calls `step()`.** Every `Runtime::new` seeds state by calling `step(...)` once, so a fresh runtime has `tick == 1`, not 0. The replay test then performs 3 more steps and must assert `tick == 4` (see `light_shaft_parity.rs` and the in-progress `planar_reflection_parity.rs`). `from_json` also creates (tick 1) + steps (tick 2) and only then overwrites `tick` from JSON; do not "fix" this by removing the seed step or by asserting 3. If a report field is expected to be the pre-step value, compute expectations from the seeded state.
- **Integer vs `f64` literals in tests.** Settings tuning parameters are `f64`; `Settings::new(64, 48, 1, 0.96)` does not compile (use `1.0`). JSON assertions compare `serde_json::Value` numbers: assert a float field with a float literal (`s.report()["density"] == 0.9`), and only use integer literals for integer fields (`tick`, `width`, `texels`). `as_f64()` on an integer JSON token yields `None`, so serialise tuning values as floats via `json!` and avoid hand-written integer JSON fixtures.
- **WGSL component assignment / typing.** Assign the whole vector to a storage element (`offsets[index] = vec2<f32>(a, b)`) rather than writing components of an indexed storage element (`offsets[index].x = a` is invalid/unreliable). Use `var` (not `let`) for anything mutated; all float literals need a decimal point (`0.0`, `8.0`), integer conversions need `u32(...)`/`f32(...)`, and unsigned literals need the `u` suffix (`width - 1u`). Validate with naga before touching the GPU (see below).
- **Escaping in Python insertion scripts.** Insertions into these CRLF files via `python -c`/heredocs mangle backslashes and `
` in the embedded Rust/WGSL text. Anchor on exact literal marker strings read from the file, assert the marker occurs exactly once (`text.count(marker) == 1`) before replacing, use raw triple-quoted strings or explicit `"
".join([...])` for the inserted block, write UTF-8 with `newline=""`, and confirm with `git diff --check` plus a slice re-read. Git warns `CRLF will be replaced by LF the next time Git touches it` for `engine.rs`, `gpu_device.rs`, `lib.rs`, `tests/suite/mod.rs` - preserve existing line endings instead of normalising the whole file.
- **Silent omissions.** Forgetting `tests/suite/mod.rs` means the test never runs; forgetting `src/lib.rs` or the engine struct-literal field means a compile error under all tiers; forgetting the two `include_str!` consts breaks only the `gpu` build; forgetting the report method breaks the engine test. Always run BOTH default and `gpu` test commands.
- **False-green hardware test.** `let Some(device) = WgpuDevice::new() else { return; };` means the GPU test passes on a machine with no adapter. Check the output / run the GPU command explicitly and record in the checkpoint whether the hardware assertion actually executed.

---

## 6. Missing verification steps to add

1. **WGSL validation with naga** (cheap, catches the component/typing errors above before the GPU tier): `cargo run --features shader -- shader validate assets/shaders`. `shader_asset::ShaderLibrary::validate_all` checks every loaded `.wgsl`; the current 11 gates do not include it. Consider adding a `shader` entry to `gates` in `.aikit/project.json`.
2. **Force the GPU tier once per subsystem.** `aikit check keystone` only runs `cargo test --quiet`, so the `#[cfg(feature = "gpu")]` hardware test is skipped by the gate. Run `cargo test --quiet --features "gpu"` explicitly and state in the Phase 4 checkpoint whether an adapter was found.
3. **Documented full tier**: `cargo test --quiet --features full` and `cargo build --release --features full` are in `GPU_PARITY.md`/`README.md` but are not project gates; run them at least once for a new render subsystem.
4. **Whitespace and freshness after scripted insertion**: `git diff --check`, re-read each edited slice (PRINCIPLE-003 R1), and re-run `python scripts/update_knowledge_base.py --check --workspace projects/keystone` before the commit - the feat commit always includes the regenerated `.aikit/codebase_map.md`.
5. **ADR id discipline**: use `aikit adr keystone ...` (next id read under lock) instead of hand-writing `### ADR-441`, and verify uniqueness/consecutiveness via the `--check` in step 4.
6. **Test-count evidence**: record the exact suite total before/after (e.g. `1143 tests`) and the count of new tests (4 integration + 2 unit) in the milestone-3 checkpoint, so a forgotten suite registration is visible.
7. **Dirty-tree proof**: run `aikit check keystone --strict` (not `--allow-dirty`) after staging the 13 files and before the feat commit; it fails on any untracked file such as a leftover insertion script or `rust_frame.png`.
8. **Secret scan and hygiene**: already inside `aikit check`, but if a helper script was used, delete it before the check so it is not scanned/staged.
9. **Final diff review**: `git diff --stat` must equal the 13-file shape; any extra path is an unfinished edit, any missing path is a broken gate.

---

## Concise reusable checklist (copy/paste)

- [ ] `aikit checkpoint keystone --task keystone-<name>-v1 --phase-num 1/2` (with `--why --benefits --risks --mitigation` on phase 2; `--agent opencode:hy4-flash-free`)
- [ ] Write `tests/suite/<module>_parity.rs` (4 tests + `TestGame`), add `mod <module>_parity;` at EOF of `tests/suite/mod.rs`; run `cargo test --quiet` and confirm RED
- [ ] Add `pub mod <module>;` to `src/lib.rs`; implement `Settings`/`Runtime` + 2 unit tests in `src/<module>.rs`
- [ ] Wire `src/engine.rs` 4 sites: field, `new` construction, struct-literal tail before `step`, `pub fn <x>_report()`
- [ ] Add two WGSL shaders + 2 `include_str!` consts before `GBUFFER_SHADER`; add `#[cfg(feature="gpu")] render_<x>` before `render_node_graph_preview` (32-byte uniform, bind 0 storage / bind 1 uniform, `read_texture_rgba` finish)
- [ ] Update `.aikit/decisions.md` (ADR via `aikit adr`), `CHANGELOG.md`, `README.md`, `RUST.md`; regenerate `.aikit/codebase_map.md`
- [ ] `cargo test --quiet`; `cargo test --quiet --features "gpu"`; `cargo run --features shader -- shader validate assets/shaders`; `cargo build --release`; `aikit check keystone --strict`; `update_knowledge_base.py --check --workspace projects/keystone`
- [ ] `git diff --check`; verify exactly the 13 files; Phase-4 checkpoint `--checklists passed` with suite count and `11/11 gates pass`
- [ ] `git add <13 explicit paths>`; commit `feat(render): add deterministic <name>`; then `aikit checkpoint ... --phase-num 4` already done -> `aikit complete keystone --task keystone-<name>-v1`; commit only the two ledger files as `chore(keystone): record <name>` / `chore(keystone): complete <name>`