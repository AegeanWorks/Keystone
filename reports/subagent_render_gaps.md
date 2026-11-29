# Keystone Render Subsystem Gap Analysis

Read-only research report. No source, docs, ledger, or git state was modified.

## Method

Inspected the established "rendering subsystem" pattern end-to-end:

- Modules: src/light_shaft.rs, src/wind_field.rs, src/irradiance_volume.rs, src/screen_space_contact_shadows.rs, src/planar_reflection.rs — every recent render subsystem follows one template: a serializable XSettings struct (new/to_json/from_json/report), a fixed-step XRuntime struct (buffers + tick, step(...) -> Result<Value>, to_json/from_json/report), and an inline #[cfg(test)] mod tests with exactly 2 module tests (one rejects a bad step/input, one rejects a bad setting).
- Engine wiring: src/engine.rs — a public field on Engine<G>, initialization in new(), inclusion in the returned struct literal, a "let _ = self.x_runtime.step(self.step);" line in tick() (~line 452), and a one-line "pub fn x_report(&self) -> serde_json::Value { self.x_runtime.report() }".
- Module declaration: src/lib.rs gets "pub mod x;".
- GPU path: src/gpu_device.rs — two "const X_*_SHADER: &str = include_str!(...)" near line 7960, plus "pub fn render_x(&self, runtime: &crate::x::XRuntime, width: u32, height: u32) -> Result<Vec<u8>>" built on the canonical chain: bytemuck_cast(runtime.data()) storage buffer -> 32-byte uniform (first vec4 = width,height,extra,extra) -> compute pipeline (cs_main, bindings 0 storage rw / 1 uniform, count.div_ceil(64) dispatch) -> fullscreen present pipeline (vs_main/fs_main, bindings 0 storage read / 1 uniform, draw(0..3)) -> self.shared_target(w,h) -> read_texture_rgba (returns w*h*3 bytes).
- Shaders: assets/shaders/x_generate.wgsl (or *_accumulate) and x_present.wgsl, both using the fixed Params { vec4, vec4 } uniform and the standard fullscreen-triangle vs_main.
- Tests: tests/suite/x_parity.rs with exactly 4 tests — 3 default contracts (settings_serialize_and_validate, x_replays, engine_exposes_x) + 1 #[cfg(feature = "gpu")] hardware contract (hardware_x_changes_pixels), plus the boilerplate TestGame + GameModule impl. Registered by adding "mod x_parity;" to tests/suite/mod.rs.
- Docs: .aikit/decisions.md (ADR register, append-only — latest is ADR-440), CHANGELOG.md (Unreleased section), README.md module paragraph (~lines 164-174), RUST.md module table, and .aikit/codebase_map.md auto-generated via aikit update-kb.

## What is already covered (exclusion set)

Beyond the task list, inspection found planar_reflection (module + parity test + render_planar_reflection) and static exposure/vignette only (gpu_passes.rs, scene.rs::PostProcess, tone_mapping.rs, pbr.rs). There is NO histogram-driven temporal adaptation, no indirect-diffuse bounce, and no subsurface/refraction transport anywhere in src/. Keyword search for histogram|adaptation|ssgi|global_illum|subsurface|refraction|caustic|lens_flare returned only the static exposure scalars above.

## Selection criteria

Each candidate below is (a) absent, (b) a standard Unity/Unreal production feature, (c) implementable with the exact 2-shader compute+present template, and (d) algorithmically distinct from every existing subsystem:

1. Auto Exposure / Eye Adaptation — distinct from tone_mapping (fixed LUT + fixed scalar exposure). Adds a luminance histogram and temporal EV adaptation.
2. Screen-Space Global Illumination (SSGI) — distinct from ambient_occlusion (darkening only) and screen_space_reflections (specular only). Adds indirect diffuse light injection.
3. Screen-Space Subsurface Scattering (SSSS) — distinct from scatter_field (vegetation placement) and from SSGI. Adds thickness-weighted diffusion for skin/wax/translucent materials.

---

## Candidate 1 — Auto Exposure / Eye Adaptation

### Why it is missing and useful

Exposure today is a hand-set scalar (PostProcess.exposure, ToneSettings.exposure). Every production engine adapts exposure from scene luminance over time (eye adaptation) so a camera moving from bright sky into a dark room does not clip. This is the single most conspicuous gap in an otherwise complete post stack (bloom, TAA, FXAA, SMAA, DoF, AO, SSR, tone, grading, grain, chromatic all exist).

### Module: src/auto_exposure.rs

~~~rust
//! Deterministic auto-exposure with replayable luminance adaptation.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct ExposureSettings {
    pub width: usize,      // luminance-buffer width
    pub height: usize,     // luminance-buffer height
    pub bins: usize,       // histogram bin count, 8..=256
    pub min_ev: f64,       // lower exposure bound (log2)
    pub max_ev: f64,       // upper exposure bound (log2), > min_ev
    pub adaptation: f64,   // exponential smoothing factor (0, 1]
}

impl ExposureSettings {
    pub fn new(width: usize, height: usize, bins: usize, min_ev: f64,
               max_ev: f64, adaptation: f64) -> Result<Self> {
        if width == 0 || height == 0 || !(8..=256).contains(&bins)
            || !min_ev.is_finite() || !max_ev.is_finite() || max_ev <= min_ev
            || !adaptation.is_finite() || adaptation <= 0.0 || adaptation > 1.0 {
            return Err(KeystoneError::invalid("auto-exposure settings are invalid"));
        }
        Ok(Self { width, height, bins, min_ev, max_ev, adaptation })
    }
    // to_json: {"width","height","bins","min_ev","max_ev","adaptation"}
    // from_json: mirrors the existing unwrap_or(0)/unwrap_or(f64::NAN) pattern
    // report:    {"width","height","bins","min_ev","max_ev"}
}

#[derive(Debug, Clone, PartialEq)]
pub struct AutoExposureRuntime {
    settings: ExposureSettings,
    luminance: Vec<f32>,    // width*height log/luminance samples
    histogram: Vec<u32>,    // bins counts
    ev: f64,                // adapted exposure value
    time: f64,
    tick: u64,
}
~~~

Runtime formulas:

- new(settings): allocate luminance = vec![0.0; w*h], histogram = vec![0; bins], ev = (min_ev + max_ev)*0.5, time = 0, tick = 0; then call step(0.0) once to seed the field (use "if !dt.is_finite() || dt < 0.0 { Err }" so 0 is allowed — unlike contact shadows which reject 0).
- step(dt: f64): reject non-finite/negative dt; self.time += dt.
  - For each texel (x,y): u = x/w, v = y/h; base = 0.5 + 0.5*(u*7.0).sin()*(v*5.0).cos(); lum = 0.25 + 1.75*base; luminance[i] = lum as f32.
  - Histogram bin: b = clamp((lum.ln()/ln2 + 4.0)/8.0 * bins, 0, bins-1) as usize; histogram[b] += 1.
  - Measured log luminance: sum of (bin_center_ln * count); measured = sum/(w*h) where bin_center_ln = ((b+0.5)/bins*8.0 - 4.0)*ln2.
  - Target EV: target = measured.clamp(min_ev, max_ev) — clamp to configured range so replay is bounded.
  - Adapt: ev = (ev + (target - ev)*adaptation).clamp(min_ev, max_ev).
  - tick += 1; return report().
- exposure() -> f64 accessor returns 2^(-ev) (linear multiplier); this is what the present shader applies.
- to_json = {"schema":1,"settings":...,"luminance":...,"histogram":...,"ev":...,"time":...,"tick":...}; from_json rebuilds via new, validates both buffer lengths, restores ev/time/tick.
- report() = {"schema":1,"tick":tick,"ev":ev,"exposure":exposure(),"bins":bins,"texels":luminance.len()}.

2 module tests: runtime_rejects_nonfinite_step (assert runtime.step(f64::NAN).is_err()); settings_reject_inverted_ev (assert ExposureSettings::new(64,48,64,4.0,-4.0,0.25).is_err()).

### Shader plan (2 WGSL files)

- assets/shaders/exposure_histogram.wgsl — compute, one invocation per texel:
  struct Params { viewport: vec4<f32>, exposure: vec4<f32> };
  @group(0) @binding(0) var<storage, read_write> luminance: array<f32>;
  @group(0) @binding(1) var<storage, read_write> histogram: array<atomic<u32>>;
  @group(0) @binding(2) var<uniform> u: Params;
  cs_main(id): guard id.x >= width*height; compute u/v, lum = 0.25+1.75*(0.5+0.5*sin(u*7.0)*cos(v*5.0)); luminance[id.x] = lum; b = clamp(i32((log2(lum)+4.0)/8.0*f32(bins)),0,bins-1); atomicAdd(&histogram[b], 1u).
- assets/shaders/exposure_apply.wgsl — standard fullscreen present: @group(0) @binding(0) var<storage, read> luminance: array<f32>; @group(0) @binding(1) var<uniform> u: Params; fs_main reads luminance[coord.y*width+coord.x], multiplies by exp2(-u.exposure.x) (the adapted EV from CPU), returns vec4(vec3(value),1.0). Reuse the exact Fullscreen struct / corner array from shaft_present.wgsl.

### WgpuDevice method

pub fn render_auto_exposure(&self, runtime: &crate::auto_exposure::AutoExposureRuntime, width: u32, height: u32) -> Result<Vec<u8>> — clone of render_light_shaft (gpu_device.rs:6551) with: luminance storage buffer bytemuck_cast(runtime.luminance()) (binding 0, rw) and histogram storage buffer bytemuck_cast(runtime.histogram()) (binding 1, rw); uniform 32 bytes: [width,height,bins,0, runtime.ev(), min_ev, max_ev, adaptation]; compute pipeline exposure_histogram with 3 bind entries; present pipeline exposure_apply with luminance (read) + uniform; dispatch_workgroups(count.div_ceil(64),1,1); read_texture_rgba.

### Engine wiring markers

- src/lib.rs: pub mod auto_exposure; (near pub mod atmosphere;).
- src/engine.rs: field pub auto_exposure_runtime: crate::auto_exposure::AutoExposureRuntime,; ctor AutoExposureRuntime::new(ExposureSettings::new(64,48,64,-4.0,4.0,0.25).expect("default exposure settings are valid")).expect("default exposure runtime is valid"); add auto_exposure_runtime to the returned struct literal (near atmosphere_runtime); in tick() add let _ = self.auto_exposure_runtime.step(self.step);; add pub fn auto_exposure_report(&self) -> serde_json::Value { self.auto_exposure_runtime.report() }.

### Test file: tests/suite/auto_exposure_parity.rs

1. settings_serialize_and_validate: ExposureSettings::from_json(&s.to_json()).unwrap() == s; s.report()["bins"] == 64; bad width (0) and inverted EV (4.0,-4.0) both is_err().
2. auto_exposure_replays: replay from to_json, 3 x step(1.0/60.0) equal; reports equal; report()["tick"] == 3 (new seeded at tick 0 with step(0)); luminance().len() == 64*48; all finite within [0.25,2.0]; step(f64::NAN).is_err(); adaptation 0.9 vs 0.05 yields a different ev() after same steps.
3. engine_exposes_auto_exposure: engine.auto_exposure_report()["bins"] == 64 and ["ev"] finite.
4. #[cfg(feature="gpu")] fn hardware_exposure_ev_changes_pixels: two runtimes (adaptation 0.05 vs 0.9), step both 3x, render_auto_exposure; assert len == 64*48*3, byte-identical repeat render, some >0, and assert_ne between the two.
5. mod auto_exposure_parity; appended to tests/suite/mod.rs.

### Docs / map

- .aikit/decisions.md: append ADR-441 "Add deterministic auto exposure with temporal luminance adaptation" (Context: static exposure clips on lighting changes; Decision: histogram bins + clamped EV + exponential adaptation, schema-1 settings/runtime, two WGSL passes, engine report; Consequences: deterministic replay, simulate hash unchanged because the default game never calls the new step, <=1.10x over 10k steps).
- CHANGELOG.md: "- Added deterministic auto exposure with replayable luminance histograms and temporal adaptation."
- README.md: add auto_exposure sentence after atmosphere (~line 165).
- RUST.md row: "auto_exposure | rendering | Replayable luminance histogram with temporal EV adaptation and GPU exposure".
- .aikit/codebase_map.md: regenerate via aikit update-kb; Rust is not indexed, so the visible delta is the file-count line (427 -> 433 after all three candidates' 6 new .rs files).

---

## Candidate 2 — Screen-Space Global Illumination (SSGI)

### Why it is missing and useful

ambient_occlusion only multiplies down; screen_space_reflections only handles mirror/specular bounces; irradiance_volume/lightmapping are baked/static. There is no dynamic indirect diffuse bounce from nearby surfaces. Unreal SSGI and Unity screen-space indirect lighting fill exactly this hole, and they are a natural extension of the existing depth/normal-proxy golden-angle sampling used by contact shadows.

### Module: src/screen_space_gi.rs

~~~rust
//! Deterministic screen-space indirect diffuse illumination.

#[derive(Debug, Clone, PartialEq)]
pub struct GiSettings {
    pub width: usize,
    pub height: usize,
    pub radius: f64,     // sample radius in UV space, > 0
    pub samples: usize,  // 4..=32
    pub intensity: f64,  // >= 0
}
// new validates: width,height>0; radius finite >0; samples in 4..=32; intensity finite >=0
// to_json/from_json/report as in light_shaft.rs
// report: {"width","height","radius","samples"}

#[derive(Debug, Clone, PartialEq)]
pub struct ScreenSpaceGiRuntime {
    settings: GiSettings,
    indirect: Vec<f32>,   // 3 floats per texel: packed RGB bounce
    time: f64,
    tick: u64,
}
~~~

Runtime formulas:

- new: indirect = vec![0.0; w*h*3]; call step(0.0) to seed.
- step(time: f64): reject non-finite; self.time += time (accumulate, matching contact shadows' fixed-step driver).
- For each texel (x,y): u=x/w, v=y/h; proxy albedo a = (0.6+0.2*sin(u*5.0), 0.55+0.2*cos(v*6.0), 0.5+0.2*sin((u+v)*4.0)). For s in 0..samples: angle = s*2.399963 + self.time; reach = radius*(s+1)/samples; su = clamp(u+angle.cos()*reach,0,1); sv = clamp(v+angle.sin()*reach,0,1); sky = 1.0 - (0.5+0.5*sin(su*9.0)*cos(sv*7.0)); weight = 1.0 - s/samples; acc[c] += a[c]*sky*weight. Then indirect[i*3+c] = (acc[c]/samples*intensity).clamp(0.0,1.0) as f32.
- to_json = {"schema":1,"settings":...,"indirect":...,"time":...,"tick":...}; from_json validates indirect.len() == w*h*3.
- report() = {"schema":1,"tick":tick,"samples":samples,"radius":radius,"texels":w*h}.

2 module tests: runtime_rejects_nonfinite_time; settings_reject_low_samples (samples=2 is err).

### Shader plan (2 WGSL files)

- assets/shaders/gi_bounce.wgsl — compute, storage array<f32> indirect (binding 0, rw), uniform Params { viewport: vec4<f32>, gi: vec4<f32> } (binding 1) where gi = (radius, samples, intensity, time). Guard, per-texel golden-angle loop mirroring the Rust formula exactly; write indirect[idx*3+0..2].
- assets/shaders/gi_compose.wgsl — fullscreen present, storage read indirect + uniform viewport; fs_main reads the 3 floats and returns vec4(base + vec3(r,g,b), 1.0) with base = vec3(0.15,0.16,0.18).

### WgpuDevice method

pub fn render_screen_space_gi(&self, runtime: &crate::screen_space_gi::ScreenSpaceGiRuntime, width: u32, height: u32) -> Result<Vec<u8>> — same skeleton as render_contact_shadows (gpu_device.rs:4048): storage buffer from bytemuck_cast(runtime.indirect()), uniform [width,height,0,0, radius,samples,intensity,time], compute gi_bounce cs_main, present gi_compose, read_texture_rgba.

### Engine wiring markers

- src/lib.rs: pub mod screen_space_gi; (after pub mod screen_space_contact_shadows;).
- src/engine.rs: field pub gi_runtime: crate::screen_space_gi::ScreenSpaceGiRuntime,; ctor ScreenSpaceGiRuntime::new(GiSettings::new(64,48,0.25,8,0.8).expect(...)).expect(...); add to struct literal; tick(): let _ = self.gi_runtime.step(self.step);; pub fn gi_report(&self) -> serde_json::Value { self.gi_runtime.report() }.

### Test file: tests/suite/screen_space_gi_parity.rs

1. settings_serialize_and_validate: round-trip, report()["samples"] == 8, reject width 0 and samples 2.
2. screen_space_gi_replays: 3 x step(1.0/60.0) equal after JSON round-trip; reports equal; report()["tick"] == 3; indirect().len() == 64*48*3; all finite in [0,1]; step(f64::NAN).is_err(); intensity 0.2 vs 1.6 produce different indirect().
3. engine_exposes_screen_space_gi: engine.gi_report()["samples"] == 8.
4. #[cfg(feature="gpu")] fn hardware_gi_intensity_changes_pixels: render two runtimes (0.2 vs 1.6), assert len 64*48*3, repeat determinism, some >0, assert_ne.
5. Register mod screen_space_gi_parity; in tests/suite/mod.rs.

### Docs / map

- ADR-442 "Add deterministic screen-space global illumination" (distinct-from-AO/SSR rationale, schema-1 runtime, 3-float packed bounce, two WGSL passes, unchanged simulate hash).
- CHANGELOG: "- Added deterministic screen-space global illumination with replayable indirect diffuse sampling and GPU compositing."
- README: add screen_space_gi sentence next to screen_space_contact_shadows (~line 151).
- RUST.md row: "screen_space_gi | rendering | Replayable indirect diffuse bounce with compute sampling and GPU composite".
- Regenerate codebase map.

---

## Candidate 3 — Screen-Space Subsurface Scattering (SSSS)

### Why it is missing and useful

No subsystem models light diffusing through translucent geometry (skin, wax, leaves, jade). scatter_field is unrelated (vegetation placement). ambient_occlusion, SSR, SSGI, and decals all operate on opaque-surface assumptions. Unreal Subsurface Scattering and Unity SSS are standard for characters and organic materials, and they fit the same golden-angle + separable-diffusion compute template.

### Module: src/subsurface_scattering.rs

~~~rust
//! Deterministic screen-space subsurface diffusion with replayable state.

#[derive(Debug, Clone, PartialEq)]
pub struct SssSettings {
    pub width: usize,
    pub height: usize,
    pub radius: f64,        // diffusion radius in UV, > 0
    pub samples: usize,     // 4..=24
    pub tint: [f64; 3],     // per-channel scattering tint, all finite >= 0
    pub strength: f64,      // >= 0
}
// new validates width,height>0; radius finite >0; samples in 4..=24;
//      tint components finite >= 0; strength finite >= 0
// to_json: {"width","height","radius","samples","tint":[r,g,b],"strength"}
// from_json: tint read from a 3-element array, NaN default on missing
// report:   {"width","height","radius","samples"}

#[derive(Debug, Clone, PartialEq)]
pub struct SubsurfaceRuntime {
    settings: SssSettings,
    diffusion: Vec<f32>,    // width*height scattered luminance
    time: f64,
    tick: u64,
}
~~~

Runtime formulas:

- new: diffusion = vec![0.0; w*h]; call step(0.0) to seed.
- step(time: f64): reject non-finite; self.time += time.
- For each texel (x,y): u=x/w, v=y/h; thickness proxy thickness = 0.3+0.7*(0.5+0.5*sin(u*6.0)*cos(v*5.0)). For s in 0..samples: angle = s*2.399963 + self.time; reach = radius*(s+1)/samples; su=clamp(u+angle.cos()*reach,0,1); sv=clamp(v+angle.sin()*reach,0,1); light = 0.5+0.5*sin(su*8.0)*cos(sv*7.0); weight = exp(-((s+1)/samples)); acc += light*weight; wsum += weight. Then diffusion[i] = (acc/wsum*strength*thickness).clamp(0.0,1.0) as f32.
- to_json = {"schema":1,"settings":...,"diffusion":...,"time":...,"tick":...}; from_json validates diffusion.len() == w*h.
- report() = {"schema":1,"tick":tick,"samples":samples,"strength":strength,"texels":w*h}.

2 module tests: runtime_rejects_nonfinite_time; settings_reject_negative_tint (e.g. [-0.1,0.4,0.25] is err).

### Shader plan (2 WGSL files)

- assets/shaders/sss_diffuse.wgsl — compute, @group(0) @binding(0) var<storage, read_write> diffusion: array<f32>; @group(0) @binding(1) var<uniform> u: Params; with Params { viewport: vec4<f32>, sss: vec4<f32> } where sss = (radius, samples, strength, time). Per texel: golden-angle loop, exp(-f32(s+1)/f32(samples)) weight, write diffusion[index].
- assets/shaders/sss_composite.wgsl — fullscreen present, storage read diffusion + uniform Params { viewport, tint: vec4<f32> }; fs_main reads value, returns vec4(vec3(0.2) + value * u.tint.rgb, 1.0) — the tint makes a hardware strength/tint difference observable in pixels.

### WgpuDevice method

pub fn render_subsurface_scattering(&self, runtime: &crate::subsurface_scattering::SubsurfaceRuntime, width: u32, height: u32) -> Result<Vec<u8>> — render_wind_field-style (gpu_device.rs:5688): storage buffer from bytemuck_cast(runtime.diffusion()); uniform 48 bytes (three vec4s): [width,height,0,0, radius,samples,strength,time, tint0,tint1,tint2,0]; compute sss_diffuse cs_main, present sss_composite vs_main/fs_main, read_texture_rgba.

### Engine wiring markers

- src/lib.rs: pub mod subsurface_scattering; (near pub mod screen_space_reflections;).
- src/engine.rs: field pub sss_runtime: crate::subsurface_scattering::SubsurfaceRuntime,; ctor SubsurfaceRuntime::new(SssSettings::new(64,48,0.3,8,[1.0,0.4,0.25],0.9).expect(...)).expect(...); add to struct literal; tick(): let _ = self.sss_runtime.step(self.step);; pub fn sss_report(&self) -> serde_json::Value { self.sss_runtime.report() }.

### Test file: tests/suite/subsurface_scattering_parity.rs

1. settings_serialize_and_validate: round-trip including tint array, report()["samples"] == 8, reject samples 2 and negative tint.
2. subsurface_replays: 3 x step(1.0/60.0) equal after JSON round-trip; reports equal; report()["tick"] == 3; diffusion().len() == 64*48; all finite in [0,1]; step(f64::NAN).is_err(); strength 0.1 vs 1.5 differ.
3. engine_exposes_subsurface_scattering: engine.sss_report()["strength"] == 0.9.
4. #[cfg(feature="gpu")] fn hardware_sss_strength_changes_pixels: render two runtimes (0.1 vs 1.5), assert len 64*48*3, repeat determinism, some >0, assert_ne.
5. Register mod subsurface_scattering_parity; in tests/suite/mod.rs.

### Docs / map

- ADR-443 "Add deterministic screen-space subsurface scattering" (Context: no translucent-material transport; Decision: thickness proxy + exponential golden-angle diffusion, packed schema-1 runtime, two WGSL passes; Consequences: replayable, unchanged simulate hash, perf budget <=1.10x).
- CHANGELOG: "- Added deterministic subsurface scattering with replayable thickness-weighted diffusion and GPU compositing."
- README: add subsurface_scattering sentence after ambient_occlusion (~line 162).
- RUST.md row: "subsurface_scattering | rendering | Replayable thickness-weighted diffusion with compute blur and tinted GPU composite".
- Regenerate codebase map.

---

## Failing-first implementation note

For each candidate the correct order is: (1) add the parity test file with the 4 contracts and register it in tests/suite/mod.rs; (2) run the suite and confirm the new tests fail to compile/assert (missing crate::x, missing engine.x_report, missing WgpuDevice::render_x); (3) add the src module + 2 module tests; (4) wire lib.rs/engine.rs; (5) add the 2 WGSL files, the shader constants, and the render_x method; (6) confirm all tests pass; (7) append the ADR and update CHANGELOG/README/RUST.md in the same commit; (8) regenerate the codebase map and run the pre-commit gates (freshness check, secrets, reachability).

## Summary ranking

1. Auto Exposure — highest production value (every HDR pipeline needs it), most distinct from existing static exposure, cleanest fixed-step replay story (histogram + EV smoothing).
2. SSGI — completes the screen-space lighting trio (AO/SSR/GI), reuses the proven golden-angle template, clearly distinct from AO and SSR.
3. SSSS — fills the translucent-material hole, uses a tint vector so the hardware contract is easy to make robustly fail/pass.
