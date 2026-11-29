# Keystone World/Gameplay/Editor Subsystem Gap Analysis

Read-only research report. No source, docs, ledger, or git state was modified; only this file was created.

## Method

I inspected the most recent subsystem additions end-to-end and extracted the exact contract template they all follow:

- **Modules** (`src/wind_field.rs`, `src/scatter_field.rs`, `src/volumetric_cloud.rs`, `src/light_cookie.rs`, `src/event_bus.rs`, `src/atmosphere.rs`): a serializable `XSettings` with `new/to_json/from_json/report`, a fixed-step `XRuntime` with private buffers + `tick`, `step(...) -> Result<Value>`, `to_json/from_json/report`, and an inline `#[cfg(test)] mod tests` with exactly two module tests (one rejects a bad step input, one rejects a bad setting).
- **Engine wiring** (`src/engine.rs`): a public field on `Engine<G>` (wind/scatter/cloud near lines 109–114), construction in `new()` (lines 181–192), inclusion in the returned struct literal (lines 361–363), and a one-line `pub fn x_report(&self) -> serde_json::Value { self.x_runtime.report() }` (lines 541–545). Note: wind/scatter/cloud are **not** auto-stepped in `Engine::tick()`; only behavior/ability/splat/ocean/fog/SSR/contact-shadow/reverb runtimes are (lines 443–453). The parity contracts below do not require auto-stepping.
- **Module list**: `src/lib.rs` gets `pub mod x;`.
- **GPU path** (`src/gpu_device.rs`): shader constants near line 8133 (`include_str!("../assets/shaders/x_*.wgsl")`), plus `pub fn render_x(&self, runtime: &crate::x::XRuntime, width: u32, height: u32) -> Result<Vec<u8>>` using the canonical storage-buffer → uniform → compute → fullscreen-present → `read_texture_rgba` chain (see `render_wind_field` at line 5688, `render_scatter_field` at 5818). Readback is `width*height*3` bytes.
- **Tests**: `tests/suite/x_parity.rs` with exactly four tests — three defaults (`settings_serialize_and_validate`, `x_replays`, `engine_exposes_x`) plus one `#[cfg(feature = "gpu")]` hardware contract, and the boilerplate `TestGame` + `GameModule` impl. Register with `mod x_parity;` in `tests/suite/mod.rs`.
- **Docs**: append to `.aikit/decisions.md` (latest is ADR-440 at line 3369), add a bullet to the `## Unreleased` section of `CHANGELOG.md` (line 7), add a sentence to the module paragraph in `README.md` (lines ~164–174), add a row to the `RUST.md` ported-modules table (lines ~203–205), and regenerate `.aikit/codebase_map.md` with `aikit update-kb` (Rust is reported as not indexed; the visible delta is the Rust file-count line, currently 427).

## Exclusion set

A keyword scan of `src/*.rs` and `tests/suite/*.rs` for `cloth|fracture|destruction|shallow.?water|fluid|crowd|ragdoll|day.?night|time.?of.?day|weather|spline|voxel` returned **zero matches**. All three candidates below are genuinely absent.

The sibling report `reports/subagent_render_gaps.md` already claims rendering candidates (auto exposure, SSGI, SSSS) and proposes ADR-441/442/443. To avoid collision, the ADR numbers below are **ADR-444, ADR-445, ADR-446**; if the render set lands first, shift these by three. Short alternates not developed here: **shallow-water fluid field** (dynamic ripples; distinct from analytic FFT `ocean_surface`), **crowd/RVO avoidance** (overlaps `steering` more than the three below), and **cover-point analysis** (overlaps `perception`/`navigation`).

## Selection criteria

Each candidate is (a) absent, (b) a standard Unity/Unreal production feature, (c) implementable with the exact template above, and (d) algorithmically distinct from every existing subsystem:

1. **Cloth simulation** — dynamic deformable surfaces (flags, banners, garments). Unity Cloth / Unreal Chaos Cloth. Distinct from IK, root motion, and animation blending, which move already-rigid skeletons.
2. **Destruction / Voronoi fracture** — destructible props and terrain chunks. Unreal Chaos Destruction. Distinct from rigid-body physics (whole bodies only) and from particles (no connected shard topology).
3. **Time-of-day / weather director** — deterministic phase + weather weights that drive existing atmosphere/wind/cloud/fog renderers. Unity/Unreal level sequencing. Distinct from each individual renderer because none owns a day cycle or cross-system blending. This is the candidate where a GPU path is **not** warranted.

---

## Candidate 1 — Deterministic Verlet cloth

### Why it is missing and useful

The engine has character motion, skinning, IK and root motion, but nothing that simulates a deformable surface. Cloth is the most requested production deformation system: capes, banners, flags, ropes and hanging cables all need replayable, deterministic motion that survives save/replay and headless verification. A CPU-authoritative Verlet solver with pinned constraints fits the fixed-step runtime template exactly and can feed a GPU present pass for debug visualization.

### Module: `src/cloth.rs`

~~~rust
//! Deterministic Verlet cloth with pinned constraints and replayable state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct ClothSettings {
    pub cols: usize,       // 2..=64
    pub rows: usize,       // 2..=64
    pub spacing: f64,      // finite, > 0 (spring rest length)
    pub damping: f64,      // finite, 0.0..=1.0
    pub gravity: f64,      // finite, >= 0 (m/s^2)
    pub iterations: usize, // 1..=8 constraint relaxation passes
}
// new validates all bounds; to_json uses exact field names;
// from_json mirrors unwrap_or(0)/unwrap_or(f64::NAN);
// report: {"cols","rows","damping","iterations"}

#[derive(Debug, Clone, PartialEq)]
pub struct ClothNode {
    pub x: f64, pub y: f64, pub z: f64, pub pinned: bool,
}
// to_json {"x","y","z","pinned"}, from_json requires x/y/z

#[derive(Debug, Clone, PartialEq)]
pub struct ClothRuntime {
    settings: ClothSettings,
    nodes: Vec<ClothNode>,              // cols*rows
    previous: Vec<(f64, f64, f64)>,      // Verlet previous positions
    time: f64,
    tick: u64,
}
~~~

**Deterministic formulas**

- `new(settings)`: for row `r`, column `c`: `x = (c as f64 - (cols-1) as f64 * 0.5) * spacing`, `y = ((rows-1) as f64 * 0.5 - r as f64) * spacing`, `z = 0.0`, `pinned = (r == 0)`. `previous[i] = (x,y,z)`; `time = 0`; `tick = 0`. No seeding step is needed.
- `step(&mut self, dt: f64, wind: (f64, f64, f64)) -> Result<Value>`: reject non-finite `dt`, `dt <= 0`, `dt > 0.25`, or non-finite wind components. For every unpinned node: `(vx,vy,vz) = ((x-px), (y-py), (z-pz)) * damping`; store current position into `previous[i]`; then `x += vx + wind.0*dt*dt`, `y += vy + (wind.1 - gravity)*dt*dt`, `z += vz + wind.2*dt*dt`.
- Constraints: for `iterations` passes, iterate rows/columns in fixed `r` then `c` order and solve four neighbours of each node: right `(r,c+1)` rest `spacing`, down `(r+1,c)` rest `spacing`, diagonal down-right `(r+1,c+1)` rest `spacing * 2.0_f64.sqrt()`, diagonal down-left `(r+1,c-1)` rest `spacing * 2.0_f64.sqrt()`. For pair `(a,b)`: `d = sqrt((bx-ax)^2+(by-ay)^2+(bz-az)^2)`; if `d > 1e-12`, `corr = (d - rest)/d * 0.5`; move each unpinned endpoint by `±corr*(dx,dy,dz)`, or give the full correction to the unpinned endpoint when the other is pinned; skip if both pinned. Pinned nodes never move.
- `time += dt`; `tick += 1`; return `report()`.
- `to_json = {"schema":1,"settings":...,"nodes":[...],"previous":[[x,y,z],...],"time":...,"tick":...}`; `from_json` validates both arrays have `cols*rows` entries and restores them.
- `report() = {"schema":1,"tick":tick,"time":time,"nodes":nodes.len(),"pinned":count,"mean_z":avg_z,"max_speed":max((x-px).hypot(y-py).hypot(z-pz))/dt)}`.

**Engine wiring markers**

- `src/lib.rs`: `pub mod cloth;` (near `pub mod clock;`).
- `src/engine.rs`: field `pub cloth_runtime: crate::cloth::ClothRuntime,` near the wind field (line ~109); constructor near line 189:
  `let cloth_runtime = crate::cloth::ClothRuntime::new(crate::cloth::ClothSettings::new(16, 12, 0.25, 0.98, 9.81, 3).expect("default cloth settings are valid")).expect("default cloth runtime is valid");`
  add `cloth_runtime` to the returned struct literal (line ~361); add `pub fn cloth_report(&self) -> serde_json::Value { self.cloth_runtime.report() }` near `wind_report` (line ~541). Do **not** add a `tick()` step — match wind/scatter/cloud.

**GPU path: warranted.** Cloth is a visible deforming surface, so a headless visualization/QA path is useful. CPU stays authoritative for replay; the GPU path only reads node state.
- `assets/shaders/cloth_strain.wgsl`: compute `cs_main`, storage `array<vec4<f32>>` node positions + previous positions (binding 0 rw), output strain array (binding 1 rw), uniform `Params { viewport: vec4<f32>, cloth: vec4<f32> }` = `[width,height,cols,rows, spacing,damping,gravity,time]`; per-node strain = `abs(distance(pos,prev) - spacing)*4.0`, clamped.
- `assets/shaders/cloth_present.wgsl`: standard fullscreen triangle, storage-read node/strain arrays + uniform; each screen texel maps to its nearest grid cell, color = `vec3(0.15 + 0.6*strain_gradient, 0.25 + 0.5*height, 0.35)`.
- `src/gpu_device.rs`: constants near line 8134 (`CLOTH_STRAIN_SHADER`, `CLOTH_PRESENT_SHADER`); `pub fn render_cloth(&self, runtime: &crate::cloth::ClothRuntime, width: u32, height: u32) -> Result<Vec<u8>>` placed next to `render_wind_field` (line 5688), using the same `shared_target` + `read_texture_rgba` chain.

**Test file: `tests/suite/cloth_parity.rs`**

1. `settings_serialize_and_validate`: `ClothSettings::from_json(&s.to_json()).unwrap() == s`; `s.report()["rows"] == 12`; `new(1,12,...).is_err()`; `new(16,12,0.25,1.5,9.81,3).is_err()`.
2. `cloth_replays`: first/replay from `to_json`, three `step(1.0/60.0, (0.5,0.0,1.0))` calls equal; reports equal; `report()["nodes"] == 192`; `["pinned"] == 16`; every node coordinate finite; top row coordinates unchanged; a run with wind `(0,0,8)` produces a different `report()`; `step(f64::NAN, ...)` is an error.
3. `engine_exposes_cloth`: `engine.cloth_report()["nodes"] == 192` and `["pinned"] == 16`.
4. `#[cfg(feature="gpu")] hardware_wind_changes_cloth_pixels`: step two runtimes 12 times with zero wind vs `(0,0,4)`; `render_cloth` length `64*48*3`, byte-identical repeat render, some byte `> 0`, and `assert_ne!` between the two.
5. Module tests in `src/cloth.rs`: `settings_reject_invalid_damping` and `pinned_row_never_moves`.

**Docs**: ADR-444 “Add deterministic Verlet cloth simulation”; CHANGELOG “Added deterministic cloth with replayable pinned constraints and GPU strain visualization.”; README sentence after `wind_field`; RUST.md row `| cloth | world | Replayable Verlet cloth with pinned constraints and GPU strain view |`.

---

## Candidate 2 — Deterministic Voronoi destruction

### Why it is missing and useful

Physics in Keystone handles whole rigid bodies and contacts, but there is no way to break an object into connected shards. Destruction is a standard Unreal/Unity production feature for props, walls and terrain. A seeded Voronoi partition of a rectangle plus impulse-driven shard motion is compact, fully deterministic, replayable from JSON, and easy to expose as a debug render — with no dependency on the existing broadphase or solver.

### Module: `src/destruction.rs`

~~~rust
//! Deterministic seeded Voronoi fracture with replayable shard motion.

#[derive(Debug, Clone, PartialEq)]
pub struct DestructionSettings {
    pub width: f64,       // > 0 finite (plate width)
    pub height: f64,      // > 0 finite (plate height)
    pub cells: usize,     // 2..=32 fracture sites
    pub seed: u64,
    pub drag: f64,        // 0.0 < drag <= 1.0 (per-step velocity retention)
    pub restitution: f64, // 0.0..=1.0 (wall/floor bounce)
    pub gravity: f64,     // >= 0 finite
}
// report: {"width","height","cells","seed"}

#[derive(Debug, Clone, PartialEq)]
pub struct FractureCell {
    pub id: u32,           // site index, stable across replay
    pub cx: f64, pub cy: f64, // centroid
    pub vx: f64, pub vy: f64, // velocity
    pub area: f64,            // polygon area > 0
}
// to_json {"id","cx","cy","vx","vy","area"}, from_json requires all fields

#[derive(Debug, Clone, PartialEq)]
pub struct DestructionRuntime {
    settings: DestructionSettings,
    cells: Vec<FractureCell>,
    time: f64,
    tick: u64,
}
~~~

**Deterministic formulas**

- PRNG helper (same family as `scatter_field::hash`): `unit(seed, i, salt) = ((s ^ ((i as u64)<<32) ^ salt.wrapping_mul(0x9E3779B97F4A7C15)).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 11) as f64 / 9007199254740992.0`. Site `i = (unit(seed,i,1)*width, unit(seed,i,2)*height)`.
- Polygon clip (Sutherland–Hodgman): start with the rectangle `[(0,0),(w,0),(w,h),(0,h)]` in CCW order; for every other site `j`, clip by the perpendicular-bisector half-plane keeping points closer to site `i`: `2*(bx-ax)*x + 2*(by-ay)*y <= (bx*bx+by*by) - (ax*ax+ay*ay) + 1e-12`. Where consecutive endpoints straddle the plane, interpolate with `t = f/(f-g)` (`f`, `g` are the signed plane forms) and emit the intersection. Process sites in index order for stable vertex order.
- Cell centroid = arithmetic mean of the clipped polygon vertices; area = `0.5 * abs(sum(x_k*y_{k+1} - x_{k+1}*y_k))` (shoelace). Store centroid + area only — the polygon is reconstructible from seed and settings, so replay JSON stays compact.
- `step(&mut self, dt: f64, impulse: (f64, f64)) -> Result<Value>`: reject non-finite `dt`, `dt <= 0`, `dt > 0.25`, or non-finite impulse. For cell `i`, `scale = 0.5 + unit(seed, i as u32, 3)`; `vx += impulse.0*dt*scale`; `vy += (impulse.1*scale - gravity)*dt`; `vx *= drag`; `vy *= drag`; `cx += vx*dt`; `cy += vy*dt`; bounce at `cy < 0` (`cy=-cy; vy=-vy*restitution`), `cx < 0` and `cx > width` analogously. Reject non-finite results. `time += dt`; `tick += 1`; return `report()`.
- `to_json = {"schema":1,"settings":...,"cells":[...],"time":...,"tick":...}`; `from_json` validates `cells.len() == settings.cells`.
- `report() = {"schema":1,"tick":tick,"time":time,"cells":cells.len(),"seed":settings.seed,"mean_area":sum(area)/len,"max_speed":max(hypot(vx,vy))}`.

**Engine wiring markers**

- `src/lib.rs`: `pub mod destruction;` (near `pub mod clock;`).
- `src/engine.rs`: field `pub destruction_runtime: crate::destruction::DestructionRuntime,` near `scatter_runtime`; constructor `DestructionSettings::new(8.0, 6.0, 12, 17, 0.98, 0.4, 9.81)`; add `destruction_runtime` to the struct literal; add `pub fn destruction_report(&self) -> serde_json::Value { self.destruction_runtime.report() }` near `scatter_report`. No `tick()` step (matches scatter).

**GPU path: warranted.** Shards are visible geometry; a nearest-centroid presentation gives an immediately checkable debug view. CPU remains authoritative.
- `assets/shaders/destruction_present.wgsl`: fullscreen triangle, storage-read `array<vec4<f32>>` of `(cx,cy,area,id)` + uniform `Params { viewport: vec4<f32>, plate: vec4<f32> }` = `[width,height,cells,0, 8,6,seed,time]`; each texel picks the nearest centroid and colors it by a hash of `id` and by `area`.
- `src/gpu_device.rs`: `const DESTRUCTION_PRESENT_SHADER` near line 8135; `pub fn render_destruction(&self, runtime: &crate::destruction::DestructionRuntime, width: u32, height: u32) -> Result<Vec<u8>>` next to `render_scatter_field` (line 5818), using `shared_target` + `read_texture_rgba`.

**Test file: `tests/suite/destruction_parity.rs`**

1. `settings_serialize_and_validate`: round trip; `report()["cells"] == 12`; `new(8.0,6.0,1,17,...).is_err()`; `restitution 1.2` is an error.
2. `destruction_replays`: three `step(1.0/60.0, (2.0,1.0))` calls equal after JSON replay; reports equal; `report()["tick"] == 3`; `cells.len() == 12`; `sum(cell.area)` within `1e-6` relative of `8*6` (Voronoi partition invariance — the strongest assertion); a different seed changes centroids; `step(f64::NAN, ...)` is an error.
3. `engine_exposes_destruction`: `engine.destruction_report()["cells"] == 12`.
4. `#[cfg(feature="gpu")] hardware_impulse_changes_shards_pixels`: two runtimes with impulses `(0,0)` vs `(2,1)`; `render_destruction` length `64*48*3`, repeat-deterministic, some byte `>0`, `assert_ne!` between them.
5. Module tests in `src/destruction.rs`: `settings_reject_invalid_cells` and `fracture_partitions_plate_area`.

**Docs**: ADR-445 “Add deterministic seeded Voronoi destruction”; CHANGELOG “Added deterministic Voronoi destruction with replayable shard impulses and GPU shard presentation.”; README sentence after `scatter_field`; RUST.md row `| destruction | world | Replayable seeded Voronoi fracture with impulse integration and GPU shards |`.

---

## Candidate 3 — Deterministic time-of-day / weather director

### Why it is missing and useful

The engine can render atmosphere, wind, clouds and fog, but each is driven by a hand-supplied scalar (`AtmosphereSettings.sun`, `CloudSettings.coverage`, etc.). There is no level-level clock that advances a day phase and coordinates those systems. Unreal's time-of-day/weather sequencing and Unity's lighting settings are standard production tools; here a small deterministic director closes that gap and is directly usable by the editor: scrub time, see the same sun elevation and weather weights every run, and save/load it in JSON. Because it only emits scalar weights for existing renderers, no new GPU buffers or shaders are justified — the hardware-contract slot becomes a deterministic CPU-only parity contract, which the verification pattern explicitly permits.

### Module: `src/day_cycle.rs`

~~~rust
//! Deterministic day-phase and weather weight director with replayable state.

#[derive(Debug, Clone, PartialEq)]
pub struct DayCycleSettings {
    pub cycle_seconds: f64,  // finite, > 0
    pub sunrise: f64,        // finite, 0.0..1.0 (phase)
    pub sunset: f64,         // finite, sunrise..1.0, > sunrise
    pub blend_seconds: f64,  // finite, >= 0 and <= cycle_seconds*0.5
    pub max_elevation: f64,  // finite, > 0 and <= PI/2 (radians)
    pub weather_period: f64, // finite, > 0
}
// report: {"cycle_seconds","sunrise","sunset","weather_period"}

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherSample {
    pub phase: f64,
    pub sun_elevation: f64,
    pub daylight: f64,
    pub wind_weight: f64,
    pub cloud_weight: f64,
    pub fog_weight: f64,
}
// to_json/from_json use exact field names; from_json requires all six

#[derive(Debug, Clone, PartialEq)]
pub struct DayCycleRuntime {
    settings: DayCycleSettings,
    time: f64,
    tick: u64,
    sample: WeatherSample,
}
~~~

**Deterministic formulas**

- `sample_at(settings, time) -> WeatherSample` is a free pure function (used by module tests):
  - `phase = time / cycle_seconds - (time / cycle_seconds).floor()` (time is always non-negative).
  - `day = sunset - sunrise`; `night = 1.0 - day`.
  - Day arc: if `sunrise <= phase < sunset`, `u = (phase - sunrise)/day`, `elev = max_elevation * (PI*u).sin()`; otherwise `w = ((phase - sunset + 1.0) % 1.0)/night` clamped to `[0,1]`, `elev = -max_elevation * (PI*w).sin()`.
  - Twilight width `twilight = (0.1 + blend_seconds / cycle_seconds).clamp(0.01, 0.5)`; `t = (elev / (max_elevation * twilight)).clamp(0, 1)`; `daylight = t*t*(3.0 - 2.0*t)` (smoothstep). This is how `blend_seconds` affects the output.
  - Weather (all deterministic sinusoids, clamped to `[0,1]`): `wind_weight = 0.5 + 0.5*(TAU*time/weather_period).sin()`; `cloud_weight = 0.5 + 0.5*(TAU*time/(weather_period*1.7) + 1.1).sin()`; `fog_base = 0.5 + 0.5*(TAU*time/(weather_period*2.3)).cos()`; `fog_weight = fog_base*(1.0 - 0.5*daylight)`.
  - `sun_elevation` is clamped to `[-max_elevation, max_elevation]`.
- `new(settings)`: `sample = sample_at(&settings, 0.0)`, `time = 0`, `tick = 0`.
- `step(&mut self, dt: f64) -> Result<Value>`: reject non-finite or `dt <= 0`; `time += dt`; `tick += 1`; `sample = sample_at(...)`; return `report()`.
- `to_json = {"schema":1,"settings":...,"time":...,"tick":...,"sample":...}`; `from_json` rebuilds with `new(settings)`, restores `time`/`tick`, and **recomputes** the sample from time (asserting equality with the stored sample so corrupted replays are rejected).
- `report() = {"schema":1,"tick":tick,"time":time,"phase":sample.phase,"sun":sample.sun_elevation,"daylight":sample.daylight,"wind":sample.wind_weight,"cloud":sample.cloud_weight,"fog":sample.fog_weight}`.

**Engine wiring markers**

- `src/lib.rs`: `pub mod day_cycle;` (near `pub mod clock;`).
- `src/engine.rs`: field `pub day_cycle_runtime: crate::day_cycle::DayCycleRuntime,` near `fog_runtime`; constructor `DayCycleSettings::new(120.0, 0.25, 0.75, 5.0, 1.2, 40.0)`; add to the struct literal; add `pub fn day_cycle_report(&self) -> serde_json::Value { self.day_cycle_runtime.report() }` near `fog_report`. **Recommended production addition**: `let _ = self.day_cycle_runtime.step(self.step);` in `Engine::tick()` next to `fog_runtime.step(self.step)` (line ~450) so the director actually advances; this does not affect the default contract tests because they inspect a fresh `Engine::new`. If strict wind/scatter/cloud parity is preferred, omit it and treat the director as editor-scrubbed.

**GPU path: not warranted.** The module emits only six scalar weights and no buffer or image; it drives existing `atmosphere`, `wind_field`, `volumetric_cloud`, and `volumetric_fog` runtimes. Adding a shader would duplicate their present paths without new information.

**Test file: `tests/suite/day_cycle_parity.rs`**

1. `settings_serialize_and_validate`: round trip; `settings.report()["sunset"] == 0.75`; reject `cycle_seconds == 0`, `sunset <= sunrise`, and `blend_seconds > cycle_seconds/2`.
2. `day_cycle_replays`: three `step(1.0/60.0)` calls equal after JSON replay; reports equal; `report()["tick"] == 3`; all six sample weights within `[0,1]`; `step(f64::NAN)` is an error.
3. `engine_exposes_day_cycle`: fresh engine `day_cycle_report()["phase"] == 0.0` and `["tick"] == 0`.
4. CPU-only parity contract `full_cycle_is_bounded_and_repeatable` (occupies the hardware-contract slot): sweep two full cycles in 240 fixed steps; assert every weight stays in `[0,1]`, `daylight` max `> 0.95` and min `< 0.05`, `phase` wraps into `[0,1)`, `sun_elevation` at `phase == sunrise` and `phase == sunset` is within `1e-9` of zero, and a runtime rebuilt from the final JSON reproduces the same report.
5. Module tests in `src/day_cycle.rs`: `settings_reject_bad_phase_window` and `daylight_peaks_at_midday` (`sample_at` at `cycle*(sunrise+sunset)/2` gives `daylight > 0.95`; at phase 0 gives `daylight == 0.0`).

**Docs**: ADR-446 “Add deterministic time-of-day and weather director”; CHANGELOG “Added a deterministic day-cycle director with replayable sun/weather weights and CPU-only parity verification.”; README sentence after `atmosphere`; RUST.md row `| day_cycle | world | Replayable day-phase and weather weight director with CPU-only parity |`.

---

## Failing-first implementation order (per candidate)

1. Add `tests/suite/x_parity.rs` with the four contracts and register `mod x_parity;` in `tests/suite/mod.rs`.
2. Run `cargo test` and confirm the new tests fail (missing `crate::x`, missing `engine.x_report`, missing `WgpuDevice::render_x` where applicable).
3. Add `src/x.rs` with settings/runtime + the two module tests; add `pub mod x;` to `src/lib.rs`.
4. Wire `src/engine.rs` (field, constructor, struct literal, report method; optional tick step for `day_cycle`).
5. For cloth/destruction only: add the WGSL files, shader constants, and `render_x` method.
6. Confirm all tests pass under both default and `--features gpu`.
7. Append the ADR and update CHANGELOG/README/RUST.md in the same commit.
8. Regenerate `.aikit/codebase_map.md` with `aikit update-kb` and run the freshness/secrets/reachability gates.

## Summary ranking

1. **Cloth** — strongest production value and the cleanest fit to the compute+present template; replayable Verlet state is genuinely useful for characters and props. GPU path warranted.
2. **Destruction** — a distinctive gameplay/physics gap with a powerful invariant (Voronoi cells partition the plate area), easy to verify headlessly and visually. GPU path warranted.
3. **Day-cycle / weather director** — a real editor/world-level gap that coordinates existing renderers; deliberately CPU-only, exercising the parity pattern's deterministic-CPU-contract option.

After all three (plus the sibling render set) land, the codebase-map Rust file count moves from 427 to 439 (six source + six test files from this report, six from the sibling report).
