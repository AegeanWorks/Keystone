# Codebase Map & Symbol Catalog 🗺️

> **AUTO-GENERATED & VERIFIED BY `aikit update-kb`**
> This document catalogues source modules, types, and exported functions. See Map Coverage for any stack it does not index.

---

## 📊 Codebase Metrics
- **Total Rust Modules**: `353`
- **Total Public Types**: `834`
- **Total Public Functions**: `3914`
- **Total Source Lines**: `83633`

## 🧭 Map Coverage
- **Indexed**: rust (`353` module(s))
- **Not indexed by this map**: none

## 🦀 Rust Modules

### `src/__main__.rs` (11 lines)

### `src/_version.rs` (11 lines)

### `src/achievement_tracker.rs` (350 lines)
> Deterministic achievement tracker (CPU-only).
- **Types**: `AchievementSettings`, `AchievementDefinition`, `UnlockEvent`, `AchievementRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `definitions`, `counters`, `unlocks`, `define`, `record`, `step`, `report`, `to_json`, `from_json`

### `src/agents.rs` (224 lines)
> AI observation/action adapters with an append-only audit trail.
- **Types**: `AuditTrail`
- **Functions**: `parse_actions`, `observe`, `summarize_report`, `new`, `record`, `verify`

### `src/ai_blackboard.rs` (298 lines)
> Deterministic, CPU-only AI blackboard with TTL-expiring numeric facts.
- **Types**: `BlackboardEntry`, `BlackboardSettings`, `BlackboardEvent`, `BlackboardRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `values`, `events`, `write`, `read`, `forget`, `step`, `report`, `to_json`, `from_json`

### `src/ambient_audio.rs` (299 lines)
> Deterministic ambient audio zone blending (CPU-only, no GPU path).
- **Types**: `AmbientZone`, `AmbientSettings`, `AmbientMix`, `AmbientRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `zones`, `mix`, `add_zone`, `sample`, `step`, `to_json`, `from_json`, `report`

### `src/ambient_occlusion.rs` (146 lines)
> Deterministic screen-space ambient occlusion with replayable depth sampling.
- **Types**: `AoSettings`, `AoRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `depth`, `occlusion`, `step`, `to_json`, `from_json`, `report`

### `src/analysis.rs` (140 lines)
> Frame statistics and stable report schema (port of `keystone.analysis`).
- **Functions**: `report_schema`, `frame_stats`, `report_hash`

### `src/anim_state_graph.rs` (448 lines)
> Deterministic animation state-machine controllers with fixed-step evaluation.
- **Types**: `AnimStateNode`, `AnimTransitionEdge`, `AnimControllerGraph`, `AnimStateRuntime`, `AnimStateEditor`
- **Functions**: `new`, `report`, `new`, `report`, `new`, `add_state`, `remove_state`, `add_transition`, `set_parameter`, `build_machine`, `to_json`, `from_json`, `report`, `new`, `set_parameter`, `step`, `trace`, `report`, `new`, `graph`, `add_state`, `remove_state`, `move_state`, `set_state_property`, `add_transition`, `pointer`, `undo`, `redo`, `to_gui_frame`, `report`

### `src/animation.rs` (625 lines)
> Deterministic animation: keyframe clips, sampling, blending and playback.
- **Types**: `TrackValue`, `Track`, `AnimationClip`, `AnimationController`
- **Functions**: `new`, `vec`, `quat`, `duration`, `sample`, `to_json`, `from_json`, `new`, `empty`, `duration`, `node_ids`, `sample`, `events_in_range`, `bind`, `to_json`, `from_json`, `blend_poses`, `apply_pose`, `new`, `set_pose_provider`, `add`, `play`, `crossfade`, `advance`, `advance_with_events`, `report`

### `src/animation_blend.rs` (346 lines)
> Deterministic 1D and 2D animation blend spaces.
- **Types**: `BlendSample`, `BlendSpace1D`, `BlendSample2D`, `BlendSpace2D`
- **Functions**: `new`, `to_json`, `from_json`, `new`, `thresholds`, `duration`, `sample`, `to_json`, `from_json`, `report`, `new`, `to_json`, `from_json`, `new`, `xs`, `ys`, `duration`, `sample`, `to_json`, `from_json`, `report`

### `src/animation_compression.rs` (225 lines)
> Deterministic quantized animation compression with replayable decompression.
- **Types**: `CompressionSettings`, `QuantizedTrack`, `CompressedClip`
- **Functions**: `new`, `from_vec`, `from_track`, `decode`, `to_json`, `from_json`, `from_clip`, `decompress`, `to_json`, `from_json`, `report`

### `src/animation_decision.rs` (93 lines)
> Pure functional core for animation state-machine transition selection.
- **Types**: `TransitionFact`, `Decision`
- **Functions**: `none`, `decide`

### `src/animation_library.rs` (167 lines)
> File-backed animation clip libraries (port of `keystone.animation_library`).
- **Types**: `AnimationEntry`, `AnimationLibrary`
- **Functions**: `describe`, `new`, `path_for`, `save`, `load`, `delete`, `trash`, `restore`, `entry`, `entries`, `describe`

### `src/animation_library_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/animation_montage.rs` (377 lines)
> Deterministic CPU-only animation montage composite with sections and notifies.
- **Types**: `MontageSection`, `MontageNotify`, `MontageSettings`, `MontageRuntime`
- **Functions**: `to_json`, `from_json`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `sections`, `notifies`, `fired`, `time_s`, `playing`, `add_section`, `add_notify`, `play`, `step`, `report`, `to_json`, `from_json`

### `src/animation_retarget.rs` (220 lines)
> Deterministic animation retargeting with serialized skeleton mappings.
- **Types**: `BoneMapping`, `RetargetProfile`, `RetargetRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `pose`, `profile`, `step`, `to_json`, `from_json`, `report`

### `src/animation_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/animation_state.rs` (538 lines)
> Deterministic parameter-driven animation state machines.
- **Types**: `Parameter`, `AnimationState`, `AnimationTransition`, `AnimationStateMachine`
- **Functions**: `new`, `to_json`, `from_json`, `new`, `matches`, `to_json`, `from_json`, `new`, `play`, `set_parameter`, `set_trigger`, `available_transitions`, `advance`, `take_events`, `report`, `to_json`, `from_json`

### `src/app.rs` (11 lines)

### `src/archetype_ecs.rs` (325 lines)
> Deterministic archetype/chunk ECS storage with change detection.
- **Types**: `EntityId`, `ArchetypeId`, `ArchetypeWorld`, `ChunkScheduler`, `ArchetypeBenchmark`
- **Functions**: `new`, `register`, `tick`, `len`, `is_empty`, `archetype_count`, `spawn`, `archetype_of`, `get`, `set`, `modified_since`, `add_component`, `remove_component`, `despawn`, `report`, `new`, `partition`, `parallel_map`, `report`, `benchmark_archetype`

### `src/area_light.rs` (268 lines)
> Deterministic rectangular area lights with a replayable CPU irradiance pass.
- **Types**: `AreaLight`, `AreaLightSettings`, `AreaLightRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `lights`, `irradiance`, `add_light`, `step`, `to_json`, `from_json`, `report`

### `src/asset_actions_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/asset_hot_reload.rs` (203 lines)
> Deterministic content-hash asset hot reload with dependency invalidation.
- **Types**: `AssetRecord`, `ReloadEvent`, `ReloadTick`, `HotReloadPipeline`
- **Functions**: `report`, `report`, `report`, `new`, `register`, `asset`, `scan`, `last_tick`, `refresh_browser`, `apply_to_browser`, `report`

### `src/asset_io.rs` (175 lines)
> Disk-backed asset sources, default loaders and hot-reload reporting.
- **Types**: `AssetPayload`, `ReloadReport`
- **Functions**: `kind`, `ok`, `describe`, `kind_from_suffix`, `fingerprint`, `load_asset`, `rebind_node_assets`, `rebind_prefab_assets`

### `src/asset_lifecycle.rs` (102 lines)
> Pure functional core for the handle-based asset lifecycle.
- **Types**: `LoadPhase`, `LoadEvent`, `LifecycleAction`
- **Functions**: `as_str`, `rejection`, `is_ready`, `transition`, `next_action`, `summarize`

### `src/asset_references.rs` (328 lines)
> Deterministic reverse-asset-reference graph.
- **Types**: `ReferenceSettings`, `ReferenceRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `dirty_len`, `revision`, `register`, `unregister`, `step`, `find_references`, `orphans`, `delete_plan`, `report`, `to_json`, `from_json`

### `src/asset_reload_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/asset_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/asset_server.rs` (232 lines)
> Handle-based asset loading with deterministic, frame-boundary completion.
- **Types**: `AssetHandle`, `LoadState`, `AssetServer`
- **Functions**: `as_str`, `new`, `load`, `update`, `get`, `state`, `path`, `error`, `unload`, `len`, `is_empty`, `report`, `load_obj_server`, `update_obj`, `load_imported_server`, `update_imported`, `load_cooked_server`, `update_cooked`, `load_png_server`, `update_png`

### `src/assets.rs` (288 lines)
> Game-agnostic asset registry with stable ids, digests and dependencies.
- **Types**: `AssetRecord`, `AssetRegistry`
- **Functions**: `describe`, `new`, `len`, `is_empty`, `contains`, `register`, `register_file`, `refresh`, `get`, `require`, `remove`, `clear`, `ids`, `find_by_digest`, `duplicates`, `missing_dependencies`, `stats`, `describe`

### `src/atmosphere.rs` (130 lines)
> Deterministic analytic sky luminance with replayable settings.
- **Types**: `AtmosphereSettings`, `AtmosphereRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `luminance`, `sun`, `step`, `to_json`, `from_json`, `report`

### `src/audio.rs` (230 lines)
> Deterministic mono PCM clips, synthesis and a named-bus mixer.
- **Types**: `AudioClip`, `Mixer`
- **Functions**: `new`, `silence`, `duration`, `with_gain`, `to_json`, `from_json`, `sine`, `square`, `noise`, `mix_clips`, `with_buses`, `set_bus`, `play`, `clear`, `voice_count`, `render`, `audio_report`

### `src/audio_device.rs` (190 lines)
> Opt-in audio device tier (`--features audio`).
- **Types**: `AudioBuffer`, `AudioDevice`, `MemoryAudioDevice`, `CpalAudioDevice`
- **Functions**: `new`, `duration_seconds`, `new`, `sample_rate`, `report`

### `src/audio_ducking.rs` (203 lines)
> Deterministic sidechain ducking: a threshold-triggered, hold-gated gain
- **Types**: `DuckSettings`, `DuckFrame`, `DuckRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `envelope_db`, `process`, `step`, `to_json`, `from_json`, `report`

### `src/audio_dynamics.rs` (228 lines)
> Deterministic audio dynamics: a feed-forward compressor/limiter with a
- **Types**: `DynamicsSettings`, `GainReduction`, `DynamicsRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `envelope_db`, `process`, `step`, `to_json`, `from_json`, `report`

### `src/audio_filter.rs` (273 lines)
> Deterministic biquad audio filtering from the Wave 5 research report.
- **Types**: `FilterKind`, `BiquadCoefficients`, `FilterSettings`, `BiquadState`, `FilterRuntime`
- **Functions**: `as_str`, `from_str`, `new`, `to_json`, `from_json`, `report`, `coefficients`, `new`, `settings`, `state`, `frames`, `clipped`, `process`, `step`, `to_json`, `from_json`, `report`

### `src/audio_occlusion.rs` (311 lines)
> Deterministic CPU audio occlusion/obstruction for 2D listener geometry.
- **Types**: `Occluder`, `OcclusionSettings`, `OcclusionSample`, `OcclusionRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `occluders`, `samples`, `add_occluder`, `trace`, `step`, `to_json`, `from_json`, `report`

### `src/audio_playlist.rs` (349 lines)
> Deterministic, CPU-only audio playlist scheduler with replayable state.
- **Types**: `PlayMode`, `Track`, `PlaylistSettings`, `PlayEvent`, `PlaylistRuntime`
- **Functions**: `as_str`, `from_str`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `tracks`, `index`, `elapsed`, `events`, `add`, `play`, `step`, `report`, `to_json`, `from_json`

### `src/audio_reverb.rs` (172 lines)
> Deterministic audio reverb zones and impulse-response convolution.
- **Types**: `ReverbZone`, `ReverbRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `impulse`, `zones`, `zone_gain`, `apply`, `step`, `to_json`, `from_json`, `report`

### `src/audio_spatial.rs` (203 lines)
> Positional audio sources with linear distance attenuation.
- **Types**: `SoundSource`
- **Functions**: `new`, `with_cone`, `distance_gain`, `cone_gain`, `spatial_mix`, `spatial_report`

### `src/audio_spatial_stereo.rs` (118 lines)
> Stereo placement for positional audio sources.
- **Functions**: `listener_pan`, `spatial_stereo_mix`, `spatial_stereo_report`

### `src/audio_voice.rs` (254 lines)
> Deterministic stereo audio and amplitude envelopes.
- **Types**: `StereoClip`, `AdsrEnvelope`
- **Functions**: `new`, `to_json`, `from_json`, `samples_within_range`, `new`, `validate`, `pan_mono`, `apply_envelope`, `mix_stereo`, `stereo_report`, `resample`, `resample_mix`

### `src/auto_exposure.rs` (201 lines)
> Deterministic auto-exposure with replayable luminance adaptation.
- **Types**: `ExposureSettings`, `AutoExposureRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `luminance`, `histogram`, `ev`, `exposure`, `time`, `step`, `to_json`, `from_json`, `report`

### `src/batch.rs` (218 lines)
> Static batch planner: group draw nodes to cut draw calls.
- **Functions**: `plan_batches`, `merge_batches`

### `src/behavior_runtime.rs` (223 lines)
> Stateful fixed-step behavior runtime with widget-backed graph editing.
- **Types**: `BehaviorRuntime`, `BehaviorEditor`
- **Functions**: `new`, `tree`, `set_fact`, `step`, `to_json`, `from_json`, `report`, `new`, `tree`, `append_action`, `append_condition`, `undo`, `redo`, `to_gui_frame`, `report`

### `src/behavior_tree.rs` (238 lines)
> Data-driven behavior trees for gameplay, driven by JSON and ECS state.
- **Types**: `BehaviorStatus`, `BehaviorNode`, `BehaviorTree`, `Behavior`, `BehaviorActions`, `BehaviorSystem`
- **Functions**: `as_str`, `to_json`, `from_json`, `new`, `from_json`, `to_json`, `tick`, `tick_blackboard`, `tick_perception`, `to_json`

### `src/benchmark.rs` (105 lines)
> Measured frame-time / throughput benchmark for the deterministic renderer.
- **Types**: `FrameBenchmark`, `BenchmarkResult`
- **Functions**: `new`, `run_software`, `to_json`

### `src/bin/keystone.rs` (288 lines)
> Keystone command line entry point.

### `src/bloom.rs` (11 lines)

### `src/bloom_fbo.rs` (43 lines)
> Bloom framebuffer helper (port of `keystone/gpu/bloom_fbo.py`).
- **Types**: `BloomFramebuffer`
- **Functions**: `new`, `pixel_count`, `bytes`, `bright`

### `src/broadphase.rs` (184 lines)
> Deterministic spatial-grid broadphase for nearby AABB candidates.
- **Types**: `SpatialGrid`
- **Functions**: `new`, `len`, `is_empty`, `get`, `insert`, `update`, `remove`, `clear`, `query`, `query_point`, `pairs`

### `src/build_profiles.rs` (299 lines)
> Deterministic named build profiles and import presets.
- **Types**: `BuildProfile`, `ImportPreset`, `ProfileSettings`, `ProfileRuntime`
- **Functions**: `to_json`, `from_json`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `profiles`, `presets`, `active_profile`, `active_preset`, `add_profile`, `add_preset`, `select`, `step`, `report`, `to_json`, `from_json`

### `src/camera.rs` (134 lines)
> Perspective camera with yaw/pitch orientation and fly-style movement.
- **Types**: `PerspectiveCamera`
- **Functions**: `new`, `forward`, `right`, `up`, `basis`, `view_matrix`, `projection_matrix`, `view_projection`, `move_by`, `rotate`, `look_at`

### `src/camera_path.rs` (468 lines)
> Deterministic camera paths: timed keys sampled into camera poses.
- **Types**: `CameraKey`, `CameraPose`, `CameraPath`, `CameraPathPlayer`
- **Functions**: `new`, `look_at`, `from_view`, `from_camera`, `to_json`, `from_json`, `new`, `forward`, `yaw`, `pitch`, `to_camera`, `blend`, `new`, `sample`, `to_json`, `from_json`, `report`, `new`, `sample`, `advance`, `seek`, `reset`, `report`

### `src/camera_path_core.rs` (77 lines)
> Pure functional core for camera-path playback time and completion.
- **Types**: `PlaybackState`, `PlaybackEvent`
- **Functions**: `transition`

### `src/camera_path_library.rs` (197 lines)
> File-backed camera path libraries (port of `keystone.camera_path_library`).
- **Types**: `CameraPathEntry`, `CameraPathLibrary`
- **Functions**: `describe`, `new`, `path_for`, `save`, `load`, `preview`, `rename`, `duplicate`, `delete`, `trash`, `restore`, `entry`, `entries`, `describe`

### `src/camera_path_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/camera_rig.rs` (114 lines)
> Camera-attached scene content (port of `keystone.camera_rig`).
- **Types**: `CameraRig`
- **Functions**: `new`, `with_defaults`, `attach_to`, `attach`, `sync`, `root_matrix`

### `src/camera_shake.rs` (167 lines)
> Deterministic trauma-based camera shake (port of `keystone.camera_shake`).
- **Types**: `ShakeOffset`, `CameraShake`
- **Functions**: `new`, `with_defaults`, `add`, `update`, `reset`, `sample`, `shake_report`

### `src/camera_shaker.rs` (84 lines)
> Compose deterministic camera shake with a base camera pose.
- **Types**: `CameraShaker`
- **Functions**: `new`, `add`, `update`, `pose`, `camera_shaker_report`

### `src/camera_target_lock.rs` (281 lines)
> Deterministic, CPU-only camera target lock.
- **Types**: `LockTarget`, `LockSettings`, `LockRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `targets`, `active`, `add`, `update`, `clear`, `step`, `report`, `to_json`, `from_json`

### `src/canvas.rs` (11 lines)

### `src/character.rs` (226 lines)
> AABB character movement with gravity and collision response.
- **Types**: `CharacterBody`, `CharacterController`
- **Functions**: `new`, `box_`, `new`, `step`

### `src/character_motor.rs` (278 lines)
> Deterministic fixed-step character motor with capsule collision and jumps.
- **Types**: `CapsuleCollider`, `CharacterTuning`, `CharacterState`, `CharacterMotor`
- **Functions**: `new`, `half_extents`, `bottom_sphere`, `to_json`, `from_json`, `to_json`, `from_json`, `report`, `report`, `new`, `state`, `set_state`, `step`, `to_json`, `from_json`, `report`

### `src/chromatic_aberration.rs` (141 lines)
> Deterministic chromatic aberration with replayable channel offsets.
- **Types**: `ChromaticSettings`, `ChromaticRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `offsets`, `strength`, `step`, `to_json`, `from_json`, `report`

### `src/cli.rs` (32 lines)
> Command-line surface shared by the binary (port of `keystone/__main__.py`).
- **Functions**: `describe_cli`

### `src/clock.rs` (111 lines)
> Fixed-step clock with a bounded catch-up budget (port of `keystone.clock`).
- **Types**: `FixedStepClock`
- **Functions**: `new`, `with_defaults`, `reset`, `advance`, `accumulator`, `last`

### `src/cloth.rs` (300 lines)
> Deterministic Verlet cloth with replayable state and GPU-ready nodes.
- **Types**: `ClothSettings`, `ClothNode`, `ClothRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `nodes`, `time`, `step`, `to_json`, `from_json`, `report`

### `src/clustered_lighting.rs` (273 lines)
> Deterministic clustered many-light culling with GI probe sampling.
- **Types**: `PointLight`, `ClusterGrid`, `GpuClusterAssignment`, `ClusteredBenchmark`
- **Functions**: `new`, `new`, `cluster_index`, `cluster_count`, `cluster_bounds`, `cull`, `report`, `shade_point`, `report`, `report`, `benchmark_clustered`

### `src/color_grading.rs` (140 lines)
> Deterministic color grading with replayable per-channel LUT.
- **Types**: `GradingSettings`, `GradingRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `lut`, `lift`, `step`, `to_json`, `from_json`, `report`

### `src/command_palette.rs` (305 lines)
> Deterministic fuzzy command palette with replayable scoring state.
- **Types**: `CommandSpec`, `PaletteSettings`, `ScoredCommand`, `CommandPalette`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `history`, `query`, `register`, `set_query`, `score`, `results`, `execute`, `step`, `report`, `to_json`, `from_json`

### `src/component_codec.rs` (172 lines)
> Shared JSON codec for typed scene components (port of `component_codec.py`).
- **Types**: `ComponentKind`
- **Functions**: `json_safe`, `component_to_dict`, `component_from_dict`

### `src/component_snapshot_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/content.rs` (110 lines)
> Stable SHA-256 content digests for mesh and material payloads.
- **Functions**: `mesh_digest`, `material_digest`

### `src/content_archive.rs` (311 lines)
> Deterministic portable archives for exported content bundles.
- **Types**: `ContentArchive`
- **Functions**: `export`, `export_compressed`, `export_signed`, `verify_with_key`, `extract_with_key`, `write`, `verify`, `extract`

### `src/content_build.rs` (404 lines)
> Deterministic production content cook pipeline: dependency graph, source
- **Types**: `AssetKind`, `CookJob`, `DependencyGraph`, `ContentManifest`, `CookReport`, `CookedAsset`, `Platform`, `PlatformTarget`, `PackagedFile`, `PlatformPackage`
- **Functions**: `as_str`, `from_str`, `new`, `new`, `add_job`, `add_dependency`, `order`, `dependencies_of`, `report`, `digest_hex`, `new`, `get`, `report`, `report`, `cook`, `bundle`, `from_path`, `as_str`, `from_str`, `new`, `report`, `package_for_platform`, `verify_package_launch`, `verify_package_native`, `write_package`

### `src/content_bundle.rs` (160 lines)
> Deterministic production content bundle manifests.
- **Types**: `BundleEntry`, `ContentBundle`
- **Functions**: `build`, `to_json`, `from_json`, `verify`, `write`, `read`, `digest`, `content_digest`

### `src/content_pipeline.rs` (399 lines)
> Authored content path: validated sample-scene DTOs loaded from JSON.
- **Types**: `ContentLod`, `ContentNode`, `SampleScene`, `LoadedContent`, `AuthoredTextures`, `BakedLightmap`
- **Functions**: `to_json`, `to_json`, `from_json`, `to_json`, `node`, `load_sample_scene`, `count`, `report`, `load_content_assets`, `load_texture_content`, `bake_scene_lightmap`, `import_production_asset`, `cook_project_content`, `cook_platform_bundle`, `decode_embedded_textures`, `verify_bundle_launch`, `package_engine_executable`, `package_cross_engine`, `sample_scene_path`

### `src/context.rs` (12 lines)
- **Functions**: `key_names`

### `src/cooldown_manager.rs` (240 lines)
> Deterministic, CPU-only cooldown manager with capped replayable events.
- **Types**: `CooldownSettings`, `CooldownEvent`, `CooldownRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `remaining`, `events`, `register`, `ready`, `trigger`, `step`, `report`, `to_json`, `from_json`

### `src/cover_system.rs` (257 lines)
> Deterministic CPU-only AI cover-point selection with replayable state.
- **Types**: `CoverPoint`, `CoverSettings`, `CoverRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `points`, `selected`, `add`, `select`, `step`, `report`, `to_json`, `from_json`

### `src/crafting.rs` (380 lines)
> Deterministic crafting with atomic input consumption and a FIFO job queue.
- **Types**: `Ingredient`, `Recipe`, `CraftSettings`, `CraftJob`, `CraftRuntime`
- **Functions**: `to_json`, `from_json`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `recipes`, `stock`, `queue`, `jobs`, `define_recipe`, `add_stock`, `enqueue`, `step`, `report`, `to_json`, `from_json`

### `src/crafting_station.rs` (316 lines)
> Deterministic crafting station queue (CPU-only).
- **Types**: `StationJob`, `StationSettings`, `StationRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `jobs`, `outputs`, `enqueue`, `step`, `report`, `to_json`, `from_json`

### `src/culling.rs` (134 lines)
> Deterministic CPU view-frustum culling (port of `keystone.culling`).
- **Functions**: `extract_planes`, `world_bounds`, `aabb_visible`, `model_visible`, `node_visible`, `cull_scene`

### `src/curve_evaluator.rs` (272 lines)
> Deterministic animation-style curve evaluator (CPU-only).
- **Types**: `CurveInterpolation`, `CurveKey`, `CurveSettings`, `CurveRuntime`
- **Functions**: `as_str`, `from_str`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `keys`, `add_key`, `evaluate`, `step`, `report`, `to_json`, `from_json`

### `src/damage_zones.rs` (355 lines)
> Deterministic, CPU-only damage-volume accumulation with replayable state.
- **Types**: `DamageZone`, `DamageSettings`, `DamageRuntime`
- **Functions**: `validate`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `zones`, `accum`, `add`, `sample`, `clear`, `step`, `report`, `to_json`, `from_json`

### `src/day_cycle.rs` (229 lines)
> Deterministic time-of-day and weather director (CPU-only).
- **Types**: `DayCycleSettings`, `WeatherSample`, `DayCycleRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `sample`, `time`, `sample_at`, `step`, `to_json`, `from_json`, `report`

### `src/debug_draw.rs` (121 lines)
> Deterministic wireframe overlay for the headless framebuffer.
- **Types**: `DebugLine`, `DebugDraw`
- **Functions**: `new`, `line`, `aabb`, `clear`, `report`, `draw`

### `src/decal_system.rs` (185 lines)
> Deterministic decal definitions, lifetimes and projection state.
- **Types**: `DecalDefinition`, `DecalRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `definitions`, `emit`, `step`, `projected`, `to_json`, `from_json`, `report`

### `src/deferred_render.rs` (219 lines)
> Deterministic deferred-render core: cascade shadow splits and SSAO.
- **Types**: `CascadeConfig`, `SsaoSettings`, `SsaoKernel`, `DeferredSettings`
- **Functions**: `new`, `splits`, `light_matrices`, `cascade_for`, `report`, `new`, `new`, `apply_ssao`, `new`, `report`

### `src/depth_of_field.rs` (132 lines)
> Deterministic depth-of-field settings and circle-of-confusion field.
- **Types**: `DofSettings`, `DofRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `coc`, `depth`, `step`, `to_json`, `from_json`, `report`

### `src/destruction.rs` (344 lines)
> Deterministic Voronoi destruction with replayable sites and fragment state.
- **Types**: `DestructionSettings`, `FractureCell`, `DestructionRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `width`, `height`, `cell_count`, `seed`, `report`, `to_json`, `from_json`, `new`, `settings`, `cells`, `time`, `step`, `to_json`, `from_json`, `report`

### `src/dialogue_tree.rs` (321 lines)
> Deterministic, CPU-only dialogue trees with bounded replay history.
- **Types**: `DialogueNode`, `DialogueSettings`, `DialogueStep`, `DialogueRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `nodes`, `current`, `history`, `add_node`, `begin`, `choose`, `step`, `report`, `to_json`, `from_json`

### `src/economy_shop.rs` (333 lines)
> Deterministic shop and economy with atomic transactions and bounded history (CPU-only).
- **Types**: `ShopItem`, `ShopSettings`, `Transaction`, `ShopRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `items`, `currency`, `transactions`, `add_item`, `buy`, `sell`, `step`, `report`, `to_json`, `from_json`

### `src/ecs.rs` (1211 lines)
> Entity-component-system core: sparse-set component storage, queries,
- **Types**: `Entity`, `Ticks`, `SparseSet`, `World`, `Command`, `CommandBuffer`, `SystemAccess`, `ParallelConfig`, `SystemView`, `System`, `Schedule`, `Position`, `Velocity`, `SimulationStep`, `MovementSystem`, `LocalTransform`, `WorldTransform`, `WorldNormal`, `Parent`, `Children`, `HierarchyCache`, `HierarchySystem`, `Renderable`, `DrawCommand`, `RenderQueue`, `RenderSystem`
- **Functions**: `is_null`, `len`, `is_empty`, `new`, `spawn`, `spawn_with`, `contains`, `len`, `is_empty`, `despawn`, `insert`, `get`, `get_mut`, `remove`, `has`, `query`, `query_mut`, `query2`, `query3`, `change_tick`, `inserted_since`, `modified_since`, `ticks`, `insert_resource`, `resource`, `resource_mut`, `clear`, `new`, `despawn`, `insert`, `apply_fn`, `len`, `is_empty`, `apply`, `known`, `conflicts_with`, `get`, `get_mut`, `query`, `query2`, `resource`, `insert`, `new`, `add`, `len`, `is_empty`, `names`, `plan`, `plan_indices`, `run`, `at`, `matrix`

### `src/edge_state_cores.rs` (67 lines)
> Pure cores for stateful edge modules: shake decay, trigger-set diffing and
- **Types**: `Diff`, `GoalState`
- **Functions**: `decay`, `diff`, `goal_transition`

### `src/editor.rs` (11 lines)

### `src/editor_authoring.rs` (203 lines)
> Deterministic visual-editor authoring core: viewport camera, gizmo
- **Types**: `ViewportCamera`, `GizmoMode`, `GizmoHandle`, `EditorStatusSnapshot`
- **Functions**: `new`, `position`, `view_projection`, `project`, `screen_ray`, `report`, `as_str`, `from_str`, `report`, `gizmo_handles`, `new`, `report`

### `src/editor_content_workflow.rs` (304 lines)
> Serializable content documents with variants and multi-document history.
- **Types**: `DocumentVariant`, `ContentDocument`, `ContentDocumentWorkspace`
- **Functions**: `new`, `with_description`, `report`, `new`, `variants`, `active_variant`, `add_variant`, `set_active_variant`, `resolve_base`, `resolve`, `to_json`, `from_json`, `report`, `new`, `open`, `document`, `edit`, `undo`, `redo`, `refresh_browser`, `apply_to_browser`, `to_json`, `from_json`, `report`

### `src/editor_core.rs` (404 lines)
> Pure functional core for editor state (selection, scene, undo/redo).
- **Types**: `EditorCoreState`, `EditorEvent`, `EditorRejection`
- **Functions**: `new`, `scene`, `selection`, `revision`, `undo_depth`, `redo_depth`, `message`, `apply`

### `src/editor_document_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/editor_gizmo_render.rs` (109 lines)
> Deterministic gizmo widget geometry and screen-space picking for the
- **Types**: `GizmoVertex`, `GizmoMesh`
- **Functions**: `report`, `build_gizmo_mesh`, `pick_gizmo`

### `src/editor_interaction.rs` (181 lines)
> Deterministic pointer gestures for live node-graph editing.
- **Types**: `PointerButton`, `PointerPhase`, `PointerEvent`, `EditorInteraction`
- **Functions**: `as_str_static`, `as_str`, `new`, `hit_test`, `new`, `graph`, `history`, `hovered`, `dragging`, `linking`, `undo`, `redo`, `set_property`, `pointer`, `report`

### `src/editor_snapping.rs` (159 lines)
> Deterministic editor transform snapping policy.
- **Types**: `SnapSettings`, `SnappedTransform`
- **Functions**: `new`, `from_json`, `to_json`, `snap_position`, `snap_euler_degrees`, `snap_scale`, `snap_quaternion`, `snap_transform`

### `src/editor_state.rs` (555 lines)
> Imperative shell for editor requests. All decisions live in `editor_core`;
- **Types**: `EditorState`
- **Functions**: `new`, `scene`, `selection`, `revision`, `dispatch`, `projected_gizmo`, `report`

### `src/editor_widgets.rs` (214 lines)
> Deterministic inspector, timeline and asset-browser widget layouts.
- **Types**: `WidgetRow`, `TimelineView`, `AssetCard`, `WidgetFrame`
- **Functions**: `report`, `inspector_rows`, `report`, `timeline_layout`, `scrub`, `report`, `asset_cards`, `pick_card`, `empty`, `report`, `widget_mesh`

### `src/editor_workspace.rs` (335 lines)
> Deterministic dock layouts and keybinding command dispatch for the editor.
- **Types**: `DockPosition`, `PanelDock`, `WorkspaceLayout`, `CommandDispatcher`, `EditorWorkspace`
- **Functions**: `as_str`, `from_str`, `new`, `report`, `new`, `dock`, `set_visible`, `activate`, `active`, `to_gui_frame`, `to_json`, `from_json`, `report`, `new`, `bind`, `dispatch`, `report`, `to_json`, `from_json`, `new`, `layout`, `layout_mut`, `commands`, `dispatch_key`, `to_gui_frame`, `to_json`, `from_json`, `report`

### `src/embedded_textures.rs` (96 lines)
> Embedded image payloads and validated material texture slots.
- **Types**: `EmbeddedImage`, `TextureSlot`
- **Functions**: `new`, `report`, `new`, `report`, `data_uri`, `decode_data_uri`, `decode_embedded`

### `src/engine.rs` (1669 lines)
> Headless engine runtime around one `GameModule` (Rust counterpart of `app.Engine`).
- **Types**: `Engine`
- **Functions**: `new`, `describe`, `editor_status`, `editor_viewport`, `editor_gizmo`, `toggle_pause`, `apply_ui_action`, `tick`, `sync_archetypes`, `archetype_report`, `world_stream_report`, `visual_script_report`, `anim_state_report`, `hot_reload_report`, `hiz_report`, `clipmap_report`, `character_report`, `retarget_report`, `behavior_report`, `ability_report`, `virtual_shadow_report`, `splat_report`, `ocean_report`, `save_report`, `decal_report`, `tag_report`, `fog_report`, `event_report`, `ssr_report`, `contact_shadow_report`, `reverb_report`, `compression_report`, `atlas_report`, `mesh_cluster_report`, `force_field_report`, `reflection_stream_report`, `taa_report`, `motion_vector_report`, `dof_report`, `ao_report`, `blur_report`, `atmosphere_report`, `tone_report`, `chromatic_report`, `grain_report`, `wind_report`, `scatter_report`, `cloud_report`, `cookie_report`, `irradiance_report`, `grading_report`, `smaa_report`, `shaft_report`, `planar_report`, `auto_exposure_report`, `cloth_report`, `day_cycle_report`, `gi_report`, `sss_report`, `destruction_report`, `net_sim_report`, `localization_report`, `asset_references_report`, `audio_dynamics_report`, `health_report`, `command_palette_report`, `upscale_report`, `area_light_report`, `refraction_report`, `inventory_report`, `audio_filter_report`, `subtitle_report`, `fluid_report`, `ragdoll_report`, `audio_occlusion_report`, `waveform_report`, `equipment_report`, `spawn_report`, `motion_match_report`, `formation_report`, `crafting_report`, `visual_regression_report`, `simplify_report`, `impostor_report`, `path_trace_report`, `loot_report`, `status_report`, `progression_report`, `cover_report`, `damage_report`, `lightning_report`, `ballistics_report`, `weather_report`, `weight_report`, `emitter_report`, `replay_speed_report`, `erosion_report`, `blackboard_report`, `lock_report`, `station_report`, `skills_report`, `labels_report`, `bookmarks_report`, `playlist_report`, `migration_report`, `settings_report`, `lag_report`, `ambient_report`, `surfaces_report`, `patrol_report`, `nodes_report`, `visibility_report`, `scheduler_report`, `loadout_report`, `feedback_report`, `tween_report`, `spatial_report`, `budget_report`, `name_report`, `hitstop_report`, `ducking_report`, `noise_report`, `cooldown_report`, `curve_report`, `faction_report`, `shop_report`, `fog_of_war_report`, `achievements_report`, `quest_report`, `dialogue_report`, `build_profiles_report`, `montage_report`, `physics_report`, `run`, `capture`, `capture_with_size`, `solve_limb_ik`, `snapshot`

### `src/engine_build.rs` (293 lines)
> Build, package and launch the fully linked native Keystone engine binary.
- **Types**: `EngineBuild`, `CrossTarget`, `CrossBuild`, `CrossMatrix`, `EngineBinary`
- **Functions**: `new`, `host`, `report`, `as_str`, `from_str`, `triple`, `file_name`, `is_host`, `host`, `new`, `entry`, `report`, `build_engine`, `verify_engine_binary`, `launch_engine`, `build_cross`, `verify_cross`, `launch_cross`, `build_cross_matrix`

### `src/entity_labels.rs` (323 lines)
> Deterministic entity label registry (CPU-only).
- **Types**: `Label`, `LabelSettings`, `LabelEvent`, `LabelRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `labels`, `events`, `set`, `get`, `remove`, `query`, `step`, `report`, `to_json`, `from_json`

### `src/equipment.rs` (306 lines)
> Deterministic equipment slots that complement the item inventory.
- **Types**: `EquipSlot`, `EquipItem`, `EquipmentSettings`, `EquipmentRuntime`
- **Functions**: `as_str`, `from_str`, `code`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `equipped`, `total_power`, `equip`, `unequip`, `step`, `report`, `to_json`, `from_json`

### `src/error.rs` (76 lines)
> Uniform error type shared by every Keystone module.
- **Types**: `ErrorKind`, `KeystoneError`
- **Functions**: `new`, `invalid`, `state`

### `src/errors.rs` (80 lines)
> Structured, actionable errors (port of `keystone.errors`).
- **Types**: `ActionableError`
- **Functions**: `new`, `message`, `from_keystone`, `from_data_load`

### `src/event_bus.rs` (139 lines)
> Deterministic gameplay event bus with serialized subscriptions.
- **Types**: `GameEvent`, `EventBus`
- **Functions**: `to_json`, `from_json`, `report`, `new`, `subscribe`, `emit`, `step`, `log`, `drain`, `to_json`, `from_json`, `report`

### `src/event_scheduler.rs` (237 lines)
> Deterministic, CPU-only scheduled event clock with capped replayable history.
- **Types**: `SchedulerSettings`, `ScheduledEvent`, `SchedulerRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `pending`, `fired`, `now`, `schedule`, `cancel`, `step`, `report`, `to_json`, `from_json`

### `src/evidence.rs` (284 lines)
> Deterministic capture routes and evidence diffs (port of `keystone.evidence`).
- **Types**: `Checkpoint`, `Route`
- **Functions**: `new`, `new`, `frame_numbers`, `capture_route`, `write_evidence`, `diff_evidence`, `camera_path_route`

### `src/export.rs` (342 lines)
> Deterministic runnable project bundles (port of `keystone.export`).
- **Functions**: `export_project_traced`, `export_project`

### `src/faction_reputation.rs` (352 lines)
> Deterministic faction reputation (CPU-only).
- **Types**: `ReputationTier`, `FactionSettings`, `ReputationEvent`, `ReputationRuntime`
- **Functions**: `as_str`, `from_str`, `rank`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `values`, `events`, `register`, `tier`, `change`, `step`, `report`, `to_json`, `from_json`

### `src/fbx_binary.rs` (472 lines)
> Deterministic binary FBX 7.x subset used for production round trips.
- **Functions**: `is_binary_fbx`, `write_binary_fbx`, `parse_binary_fbx`

### `src/film_grain.rs` (127 lines)
> Deterministic film grain with replayable noise state.
- **Types**: `GrainSettings`, `GrainRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `noise`, `seed`, `step`, `to_json`, `from_json`, `report`

### `src/fluid_field.rs` (309 lines)
> Deterministic SPH-like fluid field with replayable particle state (CPU only).
- **Types**: `FluidSettings`, `FluidParticle`, `FluidRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `particles`, `time`, `step`, `to_json`, `from_json`, `report`

### `src/fog_of_war.rs` (172 lines)
> Deterministic CPU-only 2D fog of war with replayable visibility state.
- **Types**: `FogSettings`, `FogRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `visibility`, `explored`, `reveal`, `step`, `to_json`, `from_json`, `report`

### `src/font.rs` (59 lines)
> Deterministic bitmap-font metrics (no texture atlas needed in Rust).
- **Functions**: `text_width`, `line_height`, `truncate_text`, `wrap_text`

### `src/footstep_surfaces.rs` (330 lines)
> Deterministic, CPU-only footstep surface classifier with capped replayable steps.
- **Types**: `SurfaceKind`, `SurfaceRegion`, `SurfaceSettings`, `Footstep`, `SurfaceRuntime`
- **Functions**: `as_str`, `from_str`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `regions`, `steps`, `add_region`, `step_at`, `step`, `report`, `to_json`, `from_json`

### `src/formation_ai.rs` (423 lines)
> Deterministic, CPU-only formation assignment with replayable events.
- **Types**: `FormationSlot`, `FormationSettings`, `FormationAgent`, `FormationEvent`, `FormationRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `to_json`, `from_json`, `new`, `settings`, `slots`, `agents`, `assignments`, `events`, `tick`, `add_slot`, `set_agents`, `step`, `report`, `to_json`, `from_json`

### `src/frame_budget.rs` (212 lines)
> Deterministic, CPU-only frame budget tracker.
- **Types**: `FrameSample`, `BudgetSettings`, `BudgetRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `samples`, `over_budget`, `record`, `step`, `report`, `to_json`, `from_json`

### `src/frame_core.rs` (124 lines)
> Pure functional core for the fixed-step frame loop.
- **Types**: `FrameState`, `FrameEvent`, `FrameDecision`
- **Functions**: `new`, `with_time`, `with_frame`, `with_paused`, `with_scale`, `time`, `frame`, `scale`, `paused`, `apply`, `decide`

### `src/frame_graph.rs` (243 lines)
> Deterministic render-pass graph for the headless framebuffer.
- **Types**: `PassKind`, `FramePass`, `FrameGraph`
- **Functions**: `as_str`, `new`, `passes`, `set_enabled`, `is_enabled`, `validate`, `execute`, `execute_with_deferred`, `execute_gbuffer`, `execute_with_oit`, `report`

### `src/fxaa.rs` (141 lines)
> Pure, deterministic FXAA-style edge smoothing for RGB readback buffers.
- **Functions**: `filter_rgb`

### `src/gameplay_abilities.rs` (383 lines)
> Deterministic gameplay abilities with cooldowns, resources and timed effects.
- **Types**: `EffectKind`, `EffectSpec`, `AbilityDefinition`, `AbilityRuntime`, `AbilityEditor`
- **Functions**: `as_str`, `from_str`, `attribute`, `new`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `attributes`, `cast`, `step`, `to_json`, `from_json`, `report`, `new`, `add_definition`, `add_effect`, `undo`, `redo`, `to_gui_frame`, `report`

### `src/gameplay_tags.rs` (142 lines)
> Deterministic hierarchical gameplay tags and serialized queries.
- **Types**: `GameplayTagRegistry`, `GameplayTagQuery`
- **Functions**: `new`, `register`, `has`, `has_parent`, `children`, `to_json`, `from_json`, `report`, `new`, `matches`, `to_json`, `from_json`, `report`

### `src/gbuffer.rs` (202 lines)
> Deterministic G-buffer: albedo, world normal and depth targets, with a
- **Types**: `GBufferSample`, `GBuffer`
- **Functions**: `new`, `write`, `at`, `report`, `rasterize_mesh`, `deferred_lighting`, `deferred_lighting_gi`, `composite_transparent_oit`

### `src/geometry.rs` (344 lines)
> Indexed triangle mesh data and surface materials (port of `keystone.geometry`).
- **Types**: `Material`, `MeshData`
- **Functions**: `new`, `with_opacity`, `to_full_json`, `from_full_json`, `new`, `simple`, `skinned`, `vertex_count`, `triangle_count`, `bounds`, `interleaved`, `interleaved_skinned`

### `src/gl_backend.rs` (89 lines)
> Documented parity layer for the Python OpenGL 3.3 backend.
- **Types**: `GlStateReport`
- **Functions**: `require_opengl_33`, `lifecycle_report`, `to_json`

### `src/gltf.rs` (382 lines)
> Minimal glTF 2.0 import: JSON/GLB sources, buffers, accessors and meshes.
- **Types**: `GltfSource`, `GltfImport`
- **Functions**: `read_source`, `read_file`, `load_buffers`, `read_accessor`, `load_gltf`

### `src/gltf_import.rs` (105 lines)
> glTF/GLB adapter: register imported payloads and save a reusable prefab.
- **Functions**: `is_gltf_asset`, `import_gltf_prefab`, `gltf_import_report`

### `src/gpu.rs` (278 lines)
> GPU-side resource layer and renderer statistics (Rust headless analogue of
- **Types**: `RenderContext`, `GpuMesh`, `GpuTexture`, `ShaderProgram`, `InstanceBuffer`, `Renderer`
- **Functions**: `require_opengl_33`, `new`, `with_defaults`, `version`, `should_close`, `request_close`, `set_key`, `set_mouse`, `set_cursor`, `set_cursor_captured`, `captured`, `set_title`, `new`, `vertex_count`, `triangle_count`, `stride`, `new`, `dimensions`, `new`, `set_uniform`, `uniform`, `new`, `push`, `len`, `is_empty`, `new`, `render`, `render_perspective`

### `src/gpu_cluster_culling.rs` (224 lines)
> wgpu compute dispatch that culls clustered point lights into storage buffers.
- **Types**: `ClusterCullBuffers`
- **Functions**: `prepare_and_dispatch`, `cull_lights`

### `src/gpu_device.rs` (9486 lines)
> Opt-in GPU device tier (`--features gpu`).
- **Types**: `GpuBackend`, `PipelineDesc`, `PipelineHandle`, `DeviceInfo`, `GpuDevice`, `SoftwareGpuDevice`, `GpuCacheStats`, `WgpuDevice`
- **Functions**: `as_str`, `new`, `enumerate`, `report`, `new`, `cache_stats`, `render_scene_shadowed`, `render_scene_deferred`, `render_scene_gbuffer`, `render_scene_oit`, `render_editor_gizmos`, `render_editor_gui`, `render_clustered_scene`, `cull_clusters_gpu`, `clustered_gpu_report`, `render_scene_pbr_ibl`, `render_virtual_texture`, `simulate_and_render_particles`, `render_hiz_culled`, `render_indirect_culled`, `render_clipmap`, `render_virtual_shadows`, `render_terrain_splat`, `render_ocean`, `render_decals`, `render_volumetric_fog`, `render_ssr`, `render_contact_shadows`, `render_mesh_clusters`, `render_particle_forces`, `render_temporal_aa`, `render_motion_vectors`, `render_depth_of_field`, `render_ambient_occlusion`, `render_motion_blur`, `render_atmosphere`, `render_tone_mapping`, `render_chromatic_aberration`, `render_film_grain`, `render_wind_field`, `render_scatter_field`, `render_volumetric_clouds`, `render_light_cookie`, `render_irradiance_volume`, `render_color_grading`, `render_smaa`, `render_light_shaft`, `render_planar_reflection`, `render_auto_exposure`, `render_cloth`, `render_screen_space_gi`, `render_subsurface_scattering`, `render_destruction`, `render_node_graph_preview`, `render_editor_widgets`, `render_instances`, `render_instances_culled`, `render_content_scene`, `render_skinned_mesh`, `render_scene_pbr`, `render_scene_lit`, `render_scene`, `render_with_post`, `gpu_time_ms`, `render_triangle`, `enumerate_with_gpu`, `report`

### `src/gpu_particles.rs` (214 lines)
> Deterministic GPU compute particle emitters and fixed-step state.
- **Types**: `ParticleState`, `ComputeEmitter`, `ParticleComputeWorld`
- **Functions**: `alive`, `report`, `new`, `spawn`, `to_json`, `from_json`, `new`, `capacity`, `emitters`, `particles`, `add_emitter`, `step`, `to_json`, `from_json`, `report`

### `src/gpu_passes.rs` (224 lines)
> Finer-grained GPU passes: post, bloom, shadow, sprites and instancing.
- **Types**: `PostPass`, `BloomPass`, `ShadowPass`, `SpriteBuffer`, `InstancedDraw`
- **Functions**: `new`, `shade`, `apply_fxaa`, `to_json`, `new`, `contribution`, `new`, `light_matrix`, `to_json`, `new`, `push`, `len`, `is_empty`, `sprites`, `draw_report`, `new`, `draw_report`

### `src/gpu_skinning.rs` (102 lines)
> GPU skinning support: bone-palette packing and the skinned vertex layout.
- **Types**: `VertexAttribute`, `SkinnedVertexLayout`, `BonePalette`
- **Functions**: `skinned_vertex_layout`, `new`, `len`, `is_empty`, `bones`, `pack`, `deform`, `bone_palette`

### `src/gui_widgets.rs` (129 lines)
> Deterministic retained-mode GUI widget layout for the editor surface.
- **Types**: `GuiKind`, `GuiWidget`, `GuiFrame`
- **Functions**: `as_str`, `build_gui_frame`, `report`, `mesh`, `pick_gui_widget`

### `src/hash.rs` (97 lines)
> Dependency-free BLAKE2b-128, used for stable replay/state hashes.
- **Functions**: `blake2b_128_hex`

### `src/headless.rs` (98 lines)
> Simulation without a window: JSON action scripts and deterministic traces.
- **Functions**: `load_actions`, `run_simulation`, `run_default`

### `src/health.rs` (395 lines)
> Deterministic per-entity health, shielding and damage runtime.
- **Types**: `DamageKind`, `DamageEvent`, `HealthComponent`, `HealthSettings`, `HealthRuntime`
- **Functions**: `as_str`, `from_str`, `to_json`, `from_json`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `entities`, `entities_mut`, `deaths`, `damage_total`, `register`, `queue_damage`, `apply`, `heal`, `step`, `report`, `to_json`, `from_json`

### `src/history.rs` (119 lines)
> Bounded undo/redo history for engine and game state (port of `keystone.history`).
- **Types**: `History`
- **Functions**: `new`, `with_defaults`, `capacity`, `len`, `is_empty`, `can_undo`, `can_redo`, `redo_available`, `push`, `undo`, `redo`, `peek`, `values`, `clear`

### `src/history_core.rs` (82 lines)
> Pure functional core for bounded undo/redo cursor arithmetic.
- **Types**: `Cursor`, `PushPlan`
- **Functions**: `can_undo`, `can_redo`, `plan_undo`, `plan_redo`, `plan_push`, `cleared`

### `src/history_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/hit_feedback.rs` (271 lines)
> Deterministic, CPU-only hit feedback / damage-number tracker with capped replayable events.
- **Types**: `HitKind`, `HitEvent`, `FeedbackSettings`, `FeedbackRuntime`
- **Functions**: `as_str`, `from_str`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `events`, `totals`, `record`, `step`, `report`, `to_json`, `from_json`

### `src/hitstop.rs` (237 lines)
> Deterministic, CPU-only hitstop / time-freeze game feel with capped replayable events.
- **Types**: `HitstopEvent`, `HitstopSettings`, `HitstopRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `remaining`, `events`, `active`, `request`, `step`, `scale`, `report`, `to_json`, `from_json`

### `src/hiz_culling.rs` (238 lines)
> Deterministic hierarchical-Z buffer and occlusion cull decisions.
- **Types**: `CullSettings`, `HiZObject`, `HiZBuffer`, `CullResult`, `HizCuller`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `report`, `new`, `mip_count`, `level_size`, `sample`, `to_json`, `from_json`, `report`, `report`, `to_json`, `from_json`, `new`, `cull`, `report`

### `src/ik.rs` (252 lines)
> Deterministic two-bone inverse kinematics.
- **Types**: `BoneChain`, `JointLimits`, `IkSolution`, `LimbIkConstraint`
- **Functions**: `new`, `min_reach`, `max_reach`, `full`, `new`, `report`, `solve_two_bone`, `new`, `apply`, `report`

### `src/impostor_lod.rs` (431 lines)
> Deterministic view-binned impostor LOD selection (CPU-only).
- **Types**: `ImpostorSettings`, `ImpostorCandidate`, `ImpostorView`, `ImpostorRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `to_json`, `from_json`, `to_json`, `from_json`, `new`, `settings`, `candidates`, `views`, `add_candidate`, `step`, `report`, `to_json`, `from_json`, `billboard_corners`

### `src/indirect_draw.rs` (114 lines)
> Serializable indirect draw settings and deterministic CPU command compaction.
- **Types**: `IndirectSettings`, `DrawArgs`, `IndirectPlan`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `words`, `report`, `build`, `report`

### `src/input.rs` (502 lines)
> Generic input mapping: named actions, axes and pointer look.
- **Types**: `ActionState`, `InputSource`, `InputMap`
- **Functions**: `default_bindings`, `new`, `without_pressed`, `to_json`, `from_json`, `new`, `bind`, `set_context`, `get_context_name`, `list_contexts`, `unbind`, `list_actions`, `unbound_buttons`, `unknown_keys`, `to_json`, `from_json`, `set_mouse_enabled`, `set_look_enabled`, `sample`

### `src/instance_stream.rs` (279 lines)
> Large-scale instance streaming with deterministic LOD selection.
- **Types**: `Instance`, `InstanceBatch`, `Frustum`, `LodPlan`
- **Functions**: `generate`, `len`, `is_empty`, `instances`, `select_lods`, `pack_models`, `pack_visible`, `cull_frustum`, `selection_throughput`, `cull_models_frustum`, `should_cull`, `estimate_visible_fraction`, `from_view_projection`, `from_camera`, `contains_sphere`, `fine_count`, `coarse_count`, `report`

### `src/instancing.rs` (11 lines)

### `src/inventory.rs` (409 lines)
> Deterministic inventory with transactional stack operations.
- **Types**: `ItemDefinition`, `InventorySettings`, `ItemStack`, `InventoryRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `stacks`, `definitions`, `used_slots`, `weight`, `define`, `add`, `remove`, `move_slot`, `step`, `report`, `to_json`, `from_json`

### `src/inventory_weight.rs` (277 lines)
> Deterministic inventory weight and capacity accounting (CPU-only).
- **Types**: `WeightedItem`, `WeightSettings`, `WeightRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `items`, `total_weight`, `add`, `remove`, `step`, `report`, `to_json`, `from_json`

### `src/io.rs` (11 lines)

### `src/irradiance_volume.rs` (122 lines)
> Deterministic irradiance volume with replayable ambient samples.
- **Types**: `VolumeSettings`, `IrradianceRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `samples`, `step`, `to_json`, `from_json`, `report`

### `src/lag_compensation.rs` (209 lines)
> Deterministic, CPU-only lag compensation history with capped replayable snapshots.
- **Types**: `Snapshot`, `LagSettings`, `LagRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `history`, `record`, `rewind`, `step`, `report`, `to_json`, `from_json`

### `src/lib.rs` (360 lines)
> Keystone: a game-agnostic 3D engine core, rewritten in Rust.

### `src/library_trash.rs` (108 lines)
> Soft-delete helpers for file-backed libraries (port of `library_trash.py`).
- **Functions**: `move_to_trash`, `trash_entries`, `restore_from_trash`

### `src/lifecycle.rs` (166 lines)
> Deterministic start/update/stop lifecycle for scene components.
- **Types**: `LifecycleContext`, `LifecycleComponent`, `ComponentRuntime`
- **Functions**: `new`, `register`, `start`, `update`, `stop`, `describe`

### `src/light_cookie.rs` (133 lines)
> Deterministic light cookie attenuation with replayable settings.
- **Types**: `CookieSettings`, `CookieRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `attenuation`, `rotation`, `step`, `to_json`, `from_json`, `report`

### `src/light_shaft.rs` (147 lines)
> Deterministic screen-space light shafts with replayable state.
- **Types**: `ShaftSettings`, `ShaftRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `shafts`, `sun`, `step`, `to_json`, `from_json`, `report`

### `src/lightmapping.rs` (252 lines)
> Deterministic lightmapping: probe-grid irradiance with ray occlusion,
- **Types**: `Occluder`, `ProbeGrid`, `IrradianceProbe`, `BakeResult`, `LightmapAtlas`
- **Functions**: `new`, `ray_occluded`, `new`, `probes`, `report`, `report`, `bake_grid`, `from_bake`, `sample`, `texture`, `report`

### `src/lightning_system.rs` (259 lines)
> Deterministic lightning strike scheduler (CPU-only, no GPU path).
- **Types**: `LightningSettings`, `LightningStrike`, `LightningRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `strikes`, `next_id`, `tick`, `step`, `report`, `to_json`, `from_json`

### `src/loader.rs` (11 lines)

### `src/loadout.rs` (292 lines)
> Deterministic loadout presets that complement equipment and inventory.
- **Types**: `LoadoutSlot`, `Loadout`, `LoadoutSettings`, `LoadoutRuntime`
- **Functions**: `to_json`, `from_json`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `loadouts`, `active`, `add`, `apply`, `clear`, `step`, `report`, `to_json`, `from_json`

### `src/localization.rs` (457 lines)
> Deterministic localization with replayable queued lookups.
- **Types**: `PluralRules`, `LocaleSettings`, `StringEntry`, `LookupRequest`, `LookupResult`, `LocalizationRuntime`
- **Functions**: `as_str`, `from_str`, `new`, `to_json`, `from_json`, `report`, `new`, `with_translation`, `to_json`, `from_json`, `to_json`, `from_json`, `to_json`, `from_json`, `new`, `settings`, `resolved`, `queue_len`, `add_entry`, `request`, `step`, `to_json`, `from_json`, `report`

### `src/lod.rs` (170 lines)
> Deterministic scene streaming / level-of-detail policy.
- **Types**: `LodLevel`, `LodGroup`, `StreamBudget`, `Resident`, `StreamingState`
- **Functions**: `new`, `new`, `set_position`, `select`, `select_screen_error_level`, `new`, `to_json`, `new`, `submit`, `resolve`, `report`

### `src/loot_tables.rs` (486 lines)
> Deterministic loot tables with pity (CPU-only).
- **Types**: `Rarity`, `LootEntry`, `LootTable`, `LootSettings`, `LootGrant`, `LootRuntime`
- **Functions**: `as_str`, `from_str`, `rank`, `to_json`, `from_json`, `to_json`, `from_json`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `tables`, `grants`, `dry`, `tick`, `add_table`, `roll`, `step`, `report`, `to_json`, `from_json`

### `src/material_graph.rs` (287 lines)
> Declarative material graphs that evaluate to a `Material`.
- **Types**: `MaterialGraphNode`, `MaterialGraph`
- **Functions**: `new`, `param`, `to_json`, `from_json`, `new`, `node`, `validate`, `to_json`, `from_json`, `evaluate`

### `src/material_library.rs` (260 lines)
> File-backed material libraries (port of `keystone.material_library`).
- **Types**: `MaterialEntry`, `MaterialLibrary`
- **Functions**: `material_from_document`, `material_to_document`, `describe`, `new`, `asset_id`, `path_for`, `save`, `load`, `rename`, `duplicate`, `delete`, `trash`, `restore`, `entry`, `entries`, `describe`

### `src/material_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/materials.rs` (11 lines)

### `src/math3d.rs` (629 lines)
> Column-major 3D math primitives shared by the scene, camera and GPU layers.
- **Types**: `Vec3`, `Mat3`, `Mat4`, `Quat`
- **Functions**: `dot`, `cross`, `length`, `length_squared`, `normalized`, `lerp`, `require_finite`, `as_array`, `new`, `transpose`, `determinant`, `inverse`, `normal_matrix`, `transform_direction`, `translation`, `scale`, `rotation_x`, `rotation_y`, `rotation_z`, `rotation_axis`, `linear_part`, `perspective`, `orthographic`, `look_at`, `mul_mat`, `transform_point`, `project_point`, `transform_direction`, `inverse`, `flat`, `from_axis_angle`, `conjugate`, `normalized`, `rotate`, `to_mat4`, `slerp`, `almost_equal`, `require_finite`

### `src/menu.rs` (11 lines)

### `src/mesh_buffer.rs` (22 lines)
> GPU mesh upload helpers (port of `keystone/gpu/mesh_buffer.py`).

### `src/mesh_builder.rs` (219 lines)
> Compose quads and boxes into a single indexed mesh (port of `mesh_builder.py`).
- **Types**: `MeshBuilder`
- **Functions**: `new`, `add_quad`, `add_box`, `add_mesh`, `add_mesh_matrix`, `add_skinned_mesh`, `is_empty`, `build`

### `src/mesh_cluster_lod.rs` (164 lines)
> Deterministic GPU-driven mesh cluster LOD state.
- **Types**: `MeshCluster`, `ClusterLodGroup`, `MeshClusterRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `clusters`, `camera`, `levels`, `step`, `to_json`, `from_json`, `report`

### `src/mesh_simplify.rs` (452 lines)
> Deterministic, CPU-only quadric edge-collapse mesh simplification.
- **Types**: `TriangleMesh`, `SimplifySettings`, `SimplifyRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `source`, `output`, `collapses`, `error`, `step`, `report`, `to_json`, `from_json`, `cube_mesh`, `collapse_cost`

### `src/meshes.rs` (11 lines)

### `src/motion_blur.rs` (126 lines)
> Deterministic camera motion blur with replayable velocity state.
- **Types**: `BlurSettings`, `BlurRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `velocity`, `step`, `to_json`, `from_json`, `report`

### `src/motion_matching.rs` (343 lines)
> Deterministic CPU-only motion matching over a fixed-size feature database.
- **Types**: `MotionSample`, `MotionMatchSettings`, `MatchResult`, `MotionMatchRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `samples`, `tick`, `add_sample`, `query`, `step`, `report`, `to_json`, `from_json`

### `src/motion_vectors.rs` (134 lines)
> Deterministic screen-space motion vector field.
- **Types**: `MotionVectorSettings`, `MotionFieldRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `vectors`, `camera`, `step`, `to_json`, `from_json`, `report`

### `src/name_generator.rs` (304 lines)
> Deterministic procedural name generator (CPU-only).
- **Types**: `NameStyle`, `NameSettings`, `NameRecord`, `NameRuntime`
- **Functions**: `as_str`, `from_str`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `state`, `issued`, `names`, `generate`, `step`, `report`, `to_json`, `from_json`

### `src/native_binary.rs` (199 lines)
> Deterministic native launcher binaries: a minimal x86-64 PE and ELF64.
- **Types**: `NativeFormat`, `NativeLauncher`
- **Functions**: `as_str`, `from_str`, `build_native_launcher`, `verify_native`, `write_and_probe`

### `src/nav_agent.rs` (189 lines)
> A reusable agent that walks a nav route with collision and avoidance.
- **Types**: `NavAgent`
- **Functions**: `new`, `with_defaults`, `position`, `done`, `current_cell`, `set_goal`, `replan`, `step`, `report`

### `src/nav_authoring.rs` (103 lines)
> Nav-grid authoring from collision boxes and scene meshes.
- **Functions**: `grid_from_boxes`, `scene_boxes`, `read_navgrid`, `write_navgrid`

### `src/navigation.rs` (147 lines)
> Waypoint following that turns a path route into movement.
- **Types**: `PathFollower`
- **Functions**: `new`, `with_index`, `done`, `target`, `advance`, `remaining_distance`, `navmesh_route`, `navmesh_path_follower`, `grid_path_points`, `navigation_report`

### `src/navigation_core.rs` (73 lines)
> Pure functional core for waypoint-following decisions.
- **Types**: `AdvanceDecision`
- **Functions**: `advance`, `remaining_distance`

### `src/navigation_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/navmesh.rs` (254 lines)
> Deterministic polygon navmesh with line-of-sight and A* polygon routing.
- **Types**: `NavPolygon`, `NavPath`, `NavMesh`
- **Functions**: `report`, `new`, `len`, `polygon_at`, `line_of_sight`, `find_path`

### `src/net_runtime.rs` (195 lines)
> Authoritative fixed-step networking runtime with prediction replay.
- **Types**: `StepPredictor`, `NetSimulation`, `NetRuntime`
- **Functions**: `new`, `step`, `snapshot`, `to_json`, `from_json`, `report`, `new`, `step`, `report`, `to_json`, `from_json`

### `src/net_sim.rs` (278 lines)
> Deterministic network link impairment simulator.
- **Types**: `LinkSettings`, `LinkPacket`, `LinkSimulator`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `delivered`, `tick`, `dropped`, `reordered`, `send`, `step`, `drain`, `report`, `to_json`, `from_json`

### `src/netcode/auth.rs` (245 lines)
> Deterministic HMAC-SHA256 packet authentication and replay protection.
- **Types**: `PacketAuth`, `AuthenticatedUdpTransport`
- **Functions**: `hmac_sha256`, `new`, `sequence`, `seen_len`, `seal`, `open`, `new`, `local_addr`, `send_to`, `recv_from`

### `src/netcode/delta.rs` (138 lines)
> Deterministic sparse numeric snapshot deltas.
- **Types**: `SnapshotDelta`, `SnapshotCompressor`
- **Functions**: `new`, `encode`, `decode`, `apply`, `new`, `compress`

### `src/netcode/interest.rs` (198 lines)
> Deterministic per-client area-of-interest filtering for snapshots.
- **Types**: `InterestChange`, `InterestPolicy`, `InterestManager`
- **Functions**: `new`, `with_always`, `validate_snapshot`, `new`, `register`, `remove`, `set_viewer`, `filter`, `drain_changes`, `relevant`, `preview`

### `src/netcode/prediction.rs` (213 lines)
> Deterministic client prediction and authoritative input replay.
- **Types**: `Predictor`, `PredictionClient`
- **Functions**: `new`, `with_smoothing`, `submit_input`, `reconcile`, `render_state`, `decay_correction`, `confirmed`, `predicted`, `pending_len`, `pending_inputs`

### `src/netcode/replication.rs` (425 lines)
> Bounded authoritative snapshots, deterministic interpolation and delivery.
- **Types**: `Snapshot`, `SnapshotHistory`, `SnapshotClient`, `ReplicationServer`
- **Functions**: `new`, `encode`, `decode`, `into_packet`, `new`, `insert`, `get`, `interpolate`, `new`, `receive`, `interpolate`, `get`, `missing_ticks`, `new`, `with_compression`, `with_interest`, `set_interest_viewer`, `register_client`, `remove_client`, `publish`, `resync_snapshots`, `acknowledge`, `retransmit`, `acknowledged_through`

### `src/netcode/session.rs` (199 lines)
> Deterministic tick-expiring reconnect sessions.
- **Types**: `SessionKeyAuthority`, `SessionTicket`, `SessionRegistry`
- **Functions**: `session_token`, `new`, `derive`, `derive_from_packet`, `welcome`, `resumed_packet`, `new`, `active_count`, `connect`, `resume`, `heartbeat`, `advance`

### `src/netcode.rs` (390 lines)
> Deterministic multiplayer protocol, UDP transport and lockstep scheduling.
- **Types**: `Packet`, `UdpTransport`, `TickInputs`, `LockstepServer`
- **Functions**: `encode`, `decode`, `bind`, `local_addr`, `send_bytes`, `recv_bytes`, `send_to`, `recv_from`, `new`, `next_tick`, `client_count`, `register_client`, `remove_client`, `submit`, `advance`

### `src/node_authoring_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/node_edit_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/node_graph_editor.rs` (287 lines)
> Deterministic node-graph editor state, property rows and drag-drop.
- **Types**: `NodeKind`, `GraphNode`, `GraphEdge`, `NodeGraph`, `GraphEdit`, `GraphHistory`, `PropertyRow`
- **Functions**: `as_str`, `from_str`, `new`, `report`, `new`, `add_node`, `remove_node`, `connect`, `report`, `new`, `current`, `undo_depth`, `redo_depth`, `apply`, `undo`, `redo`, `report`, `properties_for_transform`, `properties_for_material`, `properties_for_light`, `resolve_drop`

### `src/obj_loader.rs` (207 lines)
> Streaming Wavefront OBJ loader producing indexed triangle meshes.
- **Functions**: `parse_obj`, `load_obj`

### `src/ocean_surface.rs` (218 lines)
> Deterministic ocean surface with inverse-FFT wave spectrum evaluation.
- **Types**: `WaveSpectrumSettings`, `OceanRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `heights`, `step`, `height`, `to_json`, `from_json`, `report`

### `src/overlay.rs` (11 lines)

### `src/particle_emitter_shapes.rs` (317 lines)
> Deterministic, CPU-only particle emitter shape sampler with replayable state.
- **Types**: `EmitterShape`, `EmitterSettings`, `EmitSample`, `EmitterRuntime`
- **Functions**: `as_str`, `from_str`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `samples`, `issued`, `emit`, `step`, `to_json`, `from_json`, `report`

### `src/particle_force_fields.rs` (173 lines)
> Deterministic particle force fields with GPU-ready acceleration data.
- **Types**: `ForceKind`, `ParticleForceField`, `ForceFieldRuntime`
- **Functions**: `as_str`, `from_str`, `code`, `new`, `to_json`, `from_json`, `report`, `new`, `fields`, `position`, `acceleration`, `step`, `to_json`, `from_json`, `report`

### `src/particles.rs` (447 lines)
> Deterministic CPU particles: emitters, systems and reports.
- **Types**: `Particle`, `Emitter`, `ParticleSystem`
- **Functions**: `new`, `alive`, `new`, `spawn`, `to_json`, `from_json`, `new`, `add`, `burst`, `step`, `alive_count`, `emitted_count`, `clear`, `report`

### `src/path_tracing_cache.rs` (158 lines)
> Deterministic CPU path-tracing radiance cache with replayable jitter samples.
- **Types**: `TraceSettings`, `TraceRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `radiance`, `step`, `to_json`, `from_json`, `report`

### `src/pathfinding.rs` (378 lines)
> Deterministic A* pathfinding over a bounded 4- or 8-connected grid.
- **Types**: `NavGrid`, `PathResult`
- **Functions**: `new`, `empty`, `in_bounds`, `is_open`, `with_blocked`, `with_open`, `to_json`, `from_json`, `found`, `find_path`, `line_of_sight`, `smooth_path`, `path_report`

### `src/patrol_path.rs` (369 lines)
> Deterministic, CPU-only patrol path progress with replayable state.
- **Types**: `PatrolPoint`, `PatrolSettings`, `PatrolState`, `PatrolRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `paths`, `states`, `tick`, `add_path`, `start`, `stop`, `step`, `report`, `to_json`, `from_json`

### `src/pbr.rs` (325 lines)
> Pure-Rust physically-based shading reference.
- **Types**: `Surface`, `LightSample`, `ToneMapping`, `PbrUniforms`
- **Functions**: `new`, `with_opacity`, `from_material`, `new`, `with_visibility`, `as_str`, `from_post`, `distribution_ggx`, `geometry_schlick_ggx`, `geometry_smith`, `fresnel_schlick`, `shade_direct`, `shade`, `lights_from_scene`, `tone_map`, `new`, `with_tone`, `pack`

### `src/perception.rs` (139 lines)
> Deterministic sight and hearing perception feeding a named blackboard.
- **Types**: `Observer`, `Observed`, `PerceptionSnapshot`, `Blackboard`
- **Functions**: `new`, `new`, `report`, `observe`, `from_snapshot`, `report`

### `src/persistence.rs` (109 lines)
> Atomic JSON persistence for engine and game state (port of `serialization.py`).
- **Functions**: `write_bytes_atomic`, `write_json_atomic`, `read_json`

### `src/physics.rs` (229 lines)
> Generic collision primitives and ray queries (port of `keystone.physics`).
- **Types**: `Ray`, `AABB`, `Sphere`, `RayHit`
- **Functions**: `new`, `new`, `low`, `high`, `contains`, `overlaps`, `ray_hit`, `new`, `ray_aabb`, `raycast`, `aabb_overlap`, `sphere_aabb_overlap`, `resolve_sphere_aabb`

### `src/physics_runtime.rs` (92 lines)
> Broadphase verification and benchmark for the fixed-step physics runtime.
- **Types**: `BroadphaseBenchmark`
- **Functions**: `brute_force_pairs`, `report`, `benchmark_broadphase`

### `src/physics_world.rs` (1444 lines)
> Deterministic rigid-body physics integrated with the ECS world.
- **Types**: `Collider`, `PhysicsBody`, `AngularVelocity`, `Orientation`, `RevoluteMotor`, `RevoluteLimits`, `RevoluteSpring`, `RevoluteJoint`, `Gravity`, `PhysicsReport`, `ContactCache`, `PhysicsSystem`, `PhysicsRay`, `PhysicsRayHit`
- **Functions**: `sphere`, `box_`, `bounding_radius`, `new`, `with_friction`, `with_angular_friction`, `local_inertia`, `apply_inverse_inertia`, `new`, `with_motor`, `with_limits`, `with_spring`, `with_break_torque`, `to_json`, `len`, `impulse`, `broadphase_pairs`, `new`, `raycast`, `raycast_all`, `overlap_point`, `overlap_sphere`

### `src/picking.rs` (220 lines)
> Scene picking: ray and overlap queries over visible world meshes.
- **Types**: `SceneHit`, `SceneOverlap`, `Shape`
- **Functions**: `raycast_scene`, `hit_report`, `overlap_scene`, `center`, `overlap_report`

### `src/planar_reflection.rs` (138 lines)
> Deterministic planar reflection UV offsets with replayable state.
- **Types**: `PlanarSettings`, `PlanarRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `offsets`, `plane`, `step`, `to_json`, `from_json`, `report`

### `src/platform_launch.rs` (84 lines)
> Deterministic platform launcher payloads and integrity verification.
- **Types**: `LaunchArtifact`
- **Functions**: `build_launcher`, `verify_launcher`

### `src/play_mode_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/playtest.rs` (202 lines)
> Deterministic bot transcripts and playtest reports (port of `keystone.playtest`).
- **Functions**: `canon`, `canon_hash`, `read_outcome`, `read_score`, `to_command_log`, `diff_transcripts`, `sample_action`, `make_report`

### `src/plugin.rs` (165 lines)
> Game-agnostic module contract and host-side validation.
- **Types**: `UiAction`, `GameModule`
- **Functions**: `new`, `validate_game_spec`, `describe_game`

### `src/png.rs` (154 lines)
> Minimal, dependency-free PNG encoder (RGB8, stored deflate blocks).
- **Functions**: `encode_rgb8`, `save_rgb8`, `encode_rgba8`, `save_rgba8`

### `src/post.rs` (11 lines)

### `src/prefab.rs` (406 lines)
> Deterministic prefabs: capture, persist and instantiate reusable subtrees.
- **Types**: `Prefab`
- **Functions**: `new`, `from_node`, `from_nodes`, `from_scene`, `copy`, `node_count`, `to_json`, `from_json`, `save`, `load`, `instantiate`, `describe`

### `src/prefab_apply_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/prefab_baseline_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/prefab_instance_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/prefab_library.rs` (203 lines)
> File-backed prefab libraries for editors, tools and AI clients.
- **Types**: `PrefabEntry`, `PrefabLibrary`
- **Functions**: `validate_library_name`, `describe`, `new`, `path_for`, `save`, `load`, `rename`, `duplicate`, `delete`, `trash`, `restore`, `entry`, `entries`, `describe`

### `src/prefab_library_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/prefab_override_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/prefab_verdict_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/preview_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/primitives.rs` (198 lines)
> Procedural primitives: cube, plane, cone, cylinder and UV sphere.
- **Functions**: `cube`, `cube_default`, `plane`, `cone`, `cylinder`, `sphere`

### `src/priority_stream.rs` (273 lines)
> Real-time priority asset streaming with byte/resident budgets and
- **Types**: `StreamRequest`, `StreamPolicy`, `Eviction`, `StreamTick`, `PriorityStream`, `StreamingServer`
- **Functions**: `new`, `new`, `report`, `report`, `new`, `submit`, `submit_lod`, `tick`, `feedback`, `last_tick`, `state_of`, `report`, `new`, `pump`, `state_of`, `bytes_of`, `report`

### `src/procedural_noise.rs` (276 lines)
> Deterministic procedural noise with replayable CPU-only field state.
- **Types**: `NoiseKind`, `NoiseSample`, `NoiseSettings`, `NoiseRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `field`, `tick`, `sample`, `sample_point`, `step`, `to_json`, `from_json`, `report`

### `src/production_assets.rs` (543 lines)
> Deterministic production asset import: glTF/FBX materials, skins and
- **Types**: `ImportedMaterial`, `ImportedSkin`, `ImportedTrack`, `MeshValidation`, `BlendShape`, `ImportedMesh`, `ImportedScene`, `StreamPlan`, `ImportBenchmark`
- **Functions**: `from_json`, `report`, `new`, `new`, `from_mesh_data`, `to_mesh_data`, `report`, `finish`, `finish_with_meshes`, `finish_with_textures`, `report`, `import_gltf_document`, `import_fbx_ascii`, `report`, `dependency_stream`, `report`, `benchmark_import`

### `src/profiler.rs` (115 lines)
> Opt-in per-system frame profiler.
- **Types**: `ProfileEntry`, `Profiler`
- **Functions**: `average_ns`, `new`, `enabled`, `record`, `entries`, `frames`, `report`, `clear`

### `src/progression.rs` (406 lines)
> Deterministic progression/XP runtime (CPU-only).
- **Types**: `ProgressionSettings`, `ProgressionTrack`, `ProgressionEvent`, `ProgressionRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `tracks`, `events`, `create`, `threshold`, `available_points`, `grant_xp`, `spend_point`, `step`, `report`, `to_json`, `from_json`

### `src/project.rs` (419 lines)
> Project manifests and scaffolding for external Keystone games.
- **Types**: `ProjectManifest`, `ProjectContext`
- **Functions**: `manifest_path`, `new`, `with_defaults`, `to_json`, `from_json`, `describe`, `load_project`, `save_project`, `set_project_startup_scene`, `project_asset_id`, `resolve_project_asset`, `resolve_project_target`, `is_gltf_asset`, `import_project_assets`, `import_project_asset`, `forget_project_asset`, `validate_project`, `create_project`

### `src/project_lifecycle.rs` (141 lines)
> Pure functional core for the project load/export lifecycle.
- **Types**: `LifecycleState`, `LifecycleEvent`, `LifecycleAction`
- **Functions**: `rejection`, `to_json`, `transition`, `next_action`

### `src/project_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/projectile_ballistics.rs` (302 lines)
> Deterministic, CPU-only projectile ballistics with capped replayable state.
- **Types**: `Projectile`, `BallisticSettings`, `BallisticRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `projectiles`, `spawn`, `step`, `report`, `to_json`, `from_json`

### `src/py_random.rs` (128 lines)
> Bit-compatible port of CPython's `random.Random(int_seed)` generator.
- **Types**: `PyRandom`
- **Functions**: `new`, `from_i64`, `random`, `uniform`

### `src/quest_log.rs` (427 lines)
> Deterministic quest log with replayable objectives and events (CPU-only).
- **Types**: `QuestState`, `QuestObjective`, `Quest`, `QuestSettings`, `QuestEvent`, `QuestRuntime`
- **Functions**: `as_str`, `from_str`, `to_json`, `from_json`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `quests`, `events`, `add_quest`, `start`, `progress`, `fail`, `step`, `report`, `to_json`, `from_json`

### `src/ragdoll.rs` (380 lines)
> Deterministic, CPU-only ragdoll joints from the Wave 7 physics report.
- **Types**: `RagdollJointKind`, `RagdollBone`, `RagdollSettings`, `RagdollRuntime`
- **Functions**: `as_str`, `from_str`, `validate`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `try_new`, `settings`, `bones`, `tick`, `add_bone`, `energy`, `step`, `report`, `to_json`, `from_json`

### `src/reflection_probe.rs` (281 lines)
> Deterministic reflection-probe cubemaps and IBL convolution.
- **Types**: `SceneEnvironment`, `ReflectionProbe`, `CubeMap`
- **Functions**: `new`, `new`, `to_json`, `from_json`, `report`, `new`, `sample`, `to_json`, `from_json`, `report`, `capture_probe`, `convolve_probe`

### `src/reflection_streaming.rs` (177 lines)
> Deterministic reflection probe streaming with serialized settings.
- **Types**: `StreamingSettings`, `ProbeSource`, `ReflectionStreamRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `to_json`, `from_json`, `new`, `settings`, `priority`, `step`, `to_json`, `from_json`, `report`

### `src/render.rs` (447 lines)
> Small software rasterizer used by the headless renderer.
- **Types**: `Framebuffer`, `Lighting`
- **Functions**: `new`, `clear`, `pixel`, `depth_at`, `set_depth`, `set_pixel`, `as_rgb`, `color_mut`, `encode_png`, `save_png`, `rasterize_ndc`, `rasterize_ndc_blended`, `render_mesh`, `render_mesh_matrix`, `render_mesh_lit`, `apply_bloom`, `apply_post`

### `src/renderer.rs` (11 lines)

### `src/replay.rs` (145 lines)
> Deterministic action logs and stable state hashes (port of `keystone.replay`).
- **Types**: `CommandLog`
- **Functions**: `stable_hash`, `new`, `with_defaults`, `record`, `to_json`, `from_json`, `save`, `load`, `replay_actions`, `run`

### `src/replay_bookmarks.rs` (250 lines)
> Deterministic, CPU-only replay bookmarks with capped, replayable state.
- **Types**: `BookmarkSettings`, `Bookmark`, `BookmarkRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `bookmarks`, `tick`, `mark`, `remove`, `jump`, `step`, `report`, `to_json`, `from_json`

### `src/replay_speed.rs` (271 lines)
> Deterministic, CPU-only replay playback speed control.
- **Types**: `SpeedKey`, `SpeedSettings`, `SpeedRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `keys`, `current`, `position`, `set_key`, `step`, `seek`, `report`, `to_json`, `from_json`

### `src/report.rs` (11 lines)

### `src/resource_node.rs` (286 lines)
> Deterministic, CPU-only harvestable resource nodes with capped replayable events.
- **Types**: `ResourceNode`, `NodeSettings`, `HarvestEvent`, `NodeRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `nodes`, `events`, `add`, `harvest`, `step`, `report`, `to_json`, `from_json`

### `src/rng.rs` (282 lines)
> Deterministic random streams (port of `keystone.rng`).
- **Types**: `RandomStreamState`, `RandomStream`
- **Functions**: `to_json`, `new`, `from_snapshot`, `snapshot`, `next_u64`, `random`, `uniform`, `randint`, `choice`, `shuffled`, `fork`, `sha256`

### `src/root_motion.rs` (205 lines)
> Root motion extraction and in-place baking (port of `keystone.root_motion`).
- **Types**: `RootMotion`, `RootMotionPlayer`
- **Functions**: `new`, `identity`, `yaw`, `to_json`, `extract_root_motion`, `in_place_pose`, `root_motion_report`, `new`, `duration`, `done`, `reset`, `advance`, `report`

### `src/root_motion_body.rs` (106 lines)
> Drive a character body from a root-motion clip.
- **Types**: `RootMotionBody`
- **Functions**: `new`, `node_id`, `clip`, `yaw`, `done`, `reset`, `step`, `root_motion_body_report`

### `src/root_motion_core.rs` (74 lines)
> Pure functional core for the root-motion playback clock.
- **Types**: `MotionState`, `Plan`
- **Functions**: `new`, `transition`

### `src/root_motion_presenter.rs` (96 lines)
> Present a root-motion body on scene nodes.
- **Types**: `RootMotionPresenter`
- **Functions**: `new`, `sync`, `step`, `root_motion_presenter_report`

### `src/runtime.rs` (340 lines)
> Application runtime: world, systems, plugins and a fixed-step loop.
- **Types**: `Plugin`, `CorePlugin`, `TimeScale`, `Application`
- **Functions**: `new`, `world`, `world_mut`, `schedule`, `schedule_mut`, `scene`, `mirror_scene`, `game`, `time`, `frame`, `plugins`, `add_system`, `add_plugin`, `step`, `pause`, `resume`, `paused`, `run`, `advance_wall_time`, `snapshot`, `sync_scene_to_world`

### `src/runtime_lifecycle.rs` (132 lines)
> Pure functional core for component and engine lifecycle decisions.
- **Types**: `ComponentState`, `UpdatePlan`, `StopPlan`, `EngineState`, `EngineEvent`, `EngineDecision`
- **Functions**: `start`, `update`, `stop`, `transition`

### `src/samples.rs` (182 lines)
> A minimal game-agnostic sample: the rotating cube demo.
- **Types**: `CubeDemo`
- **Functions**: `new`

### `src/save_game.rs` (157 lines)
> Versioned save-game slots with checksum verification and migration.
- **Types**: `SaveSlot`, `SaveStore`
- **Functions**: `new`, `verify`, `to_json`, `from_json`, `new`, `write`, `insert`, `read`, `delete`, `list`, `to_json`, `from_json`, `report`

### `src/save_migration.rs` (234 lines)
> Deterministic, CPU-only save migration planner with replayable step rules.
- **Types**: `MigrationStep`, `MigrationSettings`, `MigrationResult`, `MigrationRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `steps`, `add_step`, `plan`, `step`, `report`, `to_json`, `from_json`

### `src/scatter_field.rs` (143 lines)
> Deterministic procedural scatter with replayable placement state.
- **Types**: `ScatterSettings`, `ScatterPoint`, `ScatterRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `points`, `step`, `to_json`, `from_json`, `report`

### `src/scene.rs` (945 lines)
> Scene graph: hierarchical transforms, identity, tags, components, camera.
- **Types**: `Transform`, `PrefabLink`, `SceneGroup`, `DirectionalLight`, `PointLight`, `Toggle`, `PostSettings`, `Sprite`, `Node`, `Camera`, `Scene`
- **Functions**: `new`, `with_position`, `matrix`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `new`, `with_id`, `with_transform`, `with_mesh`, `with_material`, `with_sprite`, `with_layer`, `add_child`, `clone_tree`, `remove_child`, `add_tag`, `remove_tag`, `has_tag`, `add_component`, `get_component`, `get_component_mut`, `has_component`, `remove_component`, `world_matrix`, `traverse`, `find_by_id`, `find_by_name`, `find_by_id_mut`, `find_by_name_mut`, `find_by_tag`, `validate_ids`, `to_json`, `from_json`, `view`, `projection`, `new`, `add`, `find`, `find_mut`, `nodes`, `point_light`, `to_json`, `from_json`

### `src/scene_diff.rs` (166 lines)
> Structured diffs between versioned scene snapshot documents.
- **Functions**: `diff_scene_documents`

### `src/scene_group_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/scene_history_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/scene_library.rs` (193 lines)
> File-backed scene libraries (port of `keystone.scene_library`).
- **Types**: `SceneEntry`, `SceneLibrary`
- **Functions**: `describe`, `new`, `path_for`, `save`, `document`, `load`, `load_into`, `rename`, `duplicate`, `delete`, `trash`, `restore`, `entry`, `entries`, `describe`

### `src/scene_library_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/scene_mutation_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/scene_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/scene_settings_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/scene_snapshot.rs` (392 lines)
> Versioned, asset-aware snapshots of a Keystone scene.
- **Functions**: `scene_to_dict`, `scene_from_dict`, `restore_scene`

### `src/scene_validation_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/schema.rs` (55 lines)
> Core-facing schema versions shared with optional adapters.
- **Functions**: `is_editor_action`

### `src/schema_diff.rs` (155 lines)
> Machine-diffable schema versions and a checked-in history table
- **Functions**: `current_versions`, `schema_history`, `diff_versions`, `editor_schema_record`

### `src/screen_space_contact_shadows.rs` (142 lines)
> Deterministic screen-space contact shadow settings and occlusion.
- **Types**: `ContactShadowSettings`, `ContactShadowRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `occlusion`, `step`, `to_json`, `from_json`, `report`

### `src/screen_space_gi.rs` (143 lines)
> Deterministic screen-space global illumination settings and indirect field.
- **Types**: `GiSettings`, `ScreenSpaceGiRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `indirect`, `time`, `step`, `to_json`, `from_json`, `report`

### `src/screen_space_reflections.rs` (138 lines)
> Deterministic screen-space reflection settings and ray results.
- **Types**: `SSRSettings`, `SSRRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `hits`, `step`, `to_json`, `from_json`, `report`

### `src/screen_space_refraction.rs` (216 lines)
> Deterministic screen-space refraction with replayable offsets and tint.
- **Types**: `RefractionSettings`, `RefractionRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `offsets`, `tint`, `step`, `to_json`, `from_json`, `report`

### `src/selection_edit_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/selection_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/serialization.rs` (25 lines)
> Atomic JSON helpers (port of `keystone.serialization`).

### `src/server.rs` (11 lines)

### `src/settings_registry.rs` (251 lines)
> Deterministic, CPU-only project settings registry with capped replayable events.
- **Types**: `Setting`, `RegistrySettings`, `RegistryEvent`, `RegistryRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `values`, `events`, `set`, `get`, `unset`, `step`, `report`, `to_json`, `from_json`

### `src/shader.rs` (114 lines)
> Shader source declarations with deterministic validation.
- **Types**: `ShaderProgram`
- **Functions**: `new`, `declare`, `set_mat4`, `set_mat4_array`, `set_vec3`, `set_vec3_array`, `set_float`, `set_float_array`, `set_int`, `uniform_floats`, `to_json`

### `src/shader_asset.rs` (206 lines)
> Shader asset tooling: load WGSL modules from disk and validate them with
- **Types**: `ShaderAsset`, `ShaderValidation`, `ShaderLibrary`
- **Functions**: `new`, `validate`, `validate`, `to_json`, `new`, `insert`, `get`, `len`, `is_empty`, `names`, `load_dir`, `validate_all`, `report`, `builtin_library`

### `src/shadow.rs` (11 lines)

### `src/shadow_map.rs` (190 lines)
> Deterministic CPU shadow mapping for the headless renderer.
- **Types**: `ShadowMap`
- **Functions**: `build`, `occluded`, `apply_to_frame`, `report`

### `src/skill_tree.rs` (355 lines)
> Deterministic skill tree with parent-gated spending and refunds.
- **Types**: `SkillNode`, `SkillSettings`, `SkillRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `nodes`, `ranks`, `points`, `add_node`, `spend`, `refund`, `step`, `report`, `to_json`, `from_json`

### `src/skin.rs` (108 lines)
> Deterministic linear-blend skinning (port of `keystone.skin`).
- **Functions**: `bone_matrices`, `skin_point`, `skin_mesh`

### `src/skinned_buffer.rs` (40 lines)
> Skinned mesh upload helper (port of `keystone/gpu/skinned_buffer.py`).
- **Types**: `SkinnedGpuMesh`
- **Functions**: `new`, `stride_floats`, `vertex_count`

### `src/skins.rs` (11 lines)

### `src/smaa.rs` (131 lines)
> Deterministic subpixel edge detection with replayable state.
- **Types**: `SmaaSettings`, `SmaaRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `edges`, `step`, `to_json`, `from_json`, `report`

### `src/spatial_hash.rs` (239 lines)
> Deterministic, CPU-only 2D spatial hash grid with replayable state.
- **Types**: `SpatialEntry`, `SpatialSettings`, `SpatialRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `entries`, `buckets`, `len`, `is_empty`, `insert`, `remove`, `query`, `step`, `report`, `to_json`, `from_json`

### `src/spawn_director.rs` (309 lines)
> Deterministic spawn director with replayable, bounded spawn events.
- **Types**: `SpawnRule`, `SpawnSettings`, `SpawnEvent`, `SpawnRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `rules`, `events`, `alive`, `add_rule`, `step`, `despawn`, `report`, `to_json`, `from_json`

### `src/sprites.rs` (11 lines)

### `src/state_machine_library.rs` (163 lines)
> File-backed animation state machine libraries.
- **Types**: `StateMachineEntry`, `StateMachineLibrary`
- **Functions**: `describe`, `new`, `path_for`, `save`, `load`, `rename`, `delete`, `trash`, `restore`, `entry`, `entries`, `describe`

### `src/state_machine_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/status_effects.rs` (525 lines)
> Deterministic status effects with explicit stack policies and JSON replay.
- **Types**: `StackPolicy`, `StatusDefinition`, `StatusInstance`, `StatusSettings`, `StatusEvent`, `StatusRuntime`
- **Functions**: `as_str`, `from_str`, `to_json`, `from_json`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `definitions`, `instances`, `attributes`, `events`, `define`, `apply`, `step`, `report`, `to_json`, `from_json`

### `src/steering.rs` (170 lines)
> Deterministic local steering for moving agents (port of `keystone.steering`).
- **Types**: `Agent`
- **Functions**: `new`, `seek`, `arrive`, `separation`, `steer`, `steering_report`

### `src/stream_state.rs` (185 lines)
> Pure functional core for asset-streaming lifecycle.
- **Types**: `StreamState`, `StreamEvent`, `StreamAction`, `AssetStream`
- **Functions**: `transition`, `next_action`, `new`, `state`, `request`, `pump`, `release`, `report`, `id`, `to_json`

### `src/subsurface_scattering.rs` (149 lines)
> Deterministic subsurface scattering with replayable diffusion state.
- **Types**: `SssSettings`, `SubsurfaceRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `tint`, `report`, `new`, `settings`, `diffusion`, `time`, `step`, `to_json`, `from_json`, `report`

### `src/subtitle_track.rs` (286 lines)
> Deterministic subtitle scheduling with replayable caption timing.
- **Types**: `Caption`, `SubtitleSettings`, `SubtitleRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `captions`, `time_s`, `add_caption`, `active`, `seek`, `step`, `report`, `to_json`, `from_json`

### `src/temporal_aa.rs` (124 lines)
> Deterministic temporal anti-aliasing settings and history.
- **Types**: `TaaSettings`, `TaaRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `history`, `step`, `to_json`, `from_json`, `report`

### `src/temporal_upscale.rs` (290 lines)
> Deterministic temporal upscaling with replayable jitter and history.
- **Types**: `UpscaleSettings`, `UpscaleRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `resolved`, `history`, `scale`, `step`, `to_json`, `from_json`, `report`

### `src/terrain_clipmap.rs` (169 lines)
> Deterministic terrain clipmap settings, frames and camera-driven LOD.
- **Types**: `ClipmapSettings`, `TileKey`, `ClipmapTile`, `ClipmapFrame`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `terrain_height`, `report`, `to_json`, `from_json`, `report`, `select_lod`, `build_frame`

### `src/terrain_erosion.rs` (232 lines)
> Deterministic terrain thermal/hydraulic-lite erosion (CPU only).
- **Types**: `ErosionSettings`, `ErosionRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `heights`, `step`, `to_json`, `from_json`, `report`

### `src/terrain_splat.rs` (311 lines)
> Deterministic terrain material splatting with serialized layer documents.
- **Types**: `SplatLayer`, `SplatDocument`, `SplatSample`, `SplatRuntime`, `SplatEditor`
- **Functions**: `new`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `document`, `mask`, `step`, `sample`, `to_json`, `from_json`, `report`, `new`, `document`, `add_layer`, `remove_layer`, `undo`, `redo`, `refresh_browser`, `report`

### `src/testing.rs` (302 lines)
> Determinism gates and scene budgets (port of `keystone.testing`).
- **Types**: `ProcessCheck`
- **Functions**: `run_script`, `verify_determinism`, `to_json`, `verify_determinism_across_processes`, `verify_determinism_across_processes_with_env`, `assert_deterministic`, `state_hash`, `full_state_hash`, `assert_full_state_deterministic`, `scene_fingerprint`, `assert_scene_budget`

### `src/texture.rs` (245 lines)
> Immutable RGBA texture data and deterministic procedural texture sources.
- **Types**: `TextureData`
- **Functions**: `new`, `from_png`, `from_png_bytes`, `sha256`, `checker`, `pattern`

### `src/texture_atlas.rs` (134 lines)
> Deterministic shelf-packed texture atlas layouts.
- **Types**: `AtlasRect`, `AtlasLayout`, `AtlasPacker`
- **Functions**: `to_json`, `from_json`, `to_json`, `from_json`, `report`, `new`, `layout`, `insert`, `report`

### `src/texture_authoring.rs` (264 lines)
> Deterministic texture authoring: mip chains, shelf atlases, material slots
- **Types**: `MipChain`, `AtlasRegion`, `TextureAtlas`, `MaterialSlots`, `AuthoredContent`
- **Functions**: `report`, `build_mips`, `pack`, `region`, `uv`, `texture`, `report`, `new`, `get`, `validate`, `report`, `author`, `pack_atlas`, `encode_rgba_png`, `save_rgba_png`

### `src/texture_buffer.rs` (16 lines)
> GPU texture upload helper (port of `keystone/gpu/texture_buffer.py`).

### `src/textures.rs` (11 lines)

### `src/tilemap.rs` (218 lines)
> Grid tile maps: collision boxes, merged mesh and JSON documents.
- **Types**: `TileMap`
- **Functions**: `new`, `in_bounds`, `is_solid`, `cell_center`, `with_cell`, `colliders`, `mesh`, `to_json`, `from_json`, `tilemap_report`

### `src/tone_mapping.rs` (176 lines)
> Deterministic filmic tone mapping with replayable LUT state.
- **Types**: `ToneCurve`, `ToneSettings`, `ToneRuntime`
- **Functions**: `as_str`, `from_str`, `code`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `lut`, `exposure`, `step`, `to_json`, `from_json`, `report`

### `src/transform_math_routes.rs` (23 lines)
- **Functions**: `handle`

### `src/transparent_oit.rs` (170 lines)
> Deterministic weighted-blended order-independent transparency.
- **Types**: `OitConfig`, `OitFragment`, `OitAccumulator`
- **Functions**: `new`, `report`, `new`, `new`, `accumulate`, `resolve`, `report`, `composite_transparent`

### `src/triggers.rs` (91 lines)
> Game-agnostic trigger volumes with enter/exit tracking.
- **Types**: `TriggerVolume`, `TriggerEvents`, `TriggerTracker`
- **Functions**: `new`, `contains`, `new`, `update`, `reset`

### `src/tween_engine.rs` (371 lines)
> Deterministic, CPU-only tween engine with capped replayable events.
- **Types**: `Easing`, `Tween`, `TweenSettings`, `TweenEvent`, `TweenRuntime`
- **Functions**: `as_str`, `from_str`, `factor`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `new`, `settings`, `tweens`, `events`, `add`, `value`, `step`, `report`, `to_json`, `from_json`

### `src/ui.rs` (236 lines)
> Human-facing UI canvas, menu and overlay (ports of `keystone/ui/*`).
- **Types**: `TextElement`, `ButtonElement`, `ShapeElement`, `Canvas`, `Menu`, `HumanOverlay`
- **Functions**: `new`, `add_text`, `add_button`, `add_shape`, `hit_test`, `vertices`, `clear`, `describe_canvas`, `new`, `with_defaults`, `move_by`, `action`, `new`, `with_defaults`, `toggle`, `hit_test`, `render`

### `src/ui_renderer.rs` (84 lines)
> Screen-space renderer for the human UI canvas.
- **Types**: `UiRenderer`
- **Functions**: `new`, `draw`, `release`, `report`

### `src/version.rs` (19 lines)
> Engine version constants (port of `keystone/_version.py`).
- **Functions**: `describe`

### `src/virtual_shadow.rs` (177 lines)
> Deterministic virtual shadow atlas settings and light/page assignment.
- **Types**: `VirtualShadowSettings`, `ShadowLight`, `VirtualShadowRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `to_json`, `from_json`, `new`, `lights`, `assign`, `to_json`, `from_json`, `report`

### `src/virtual_texture.rs` (297 lines)
> Deterministic virtual-texture feedback, page tables and CPU sampling.
- **Types**: `PageKey`, `VirtualTexture`, `PageUpdate`, `PageCache`, `VirtualTextureAtlas`
- **Functions**: `report`, `new`, `mip_dimensions`, `pages_per_axis`, `feedback`, `to_json`, `from_json`, `report`, `report`, `new`, `slot`, `len`, `capacity`, `update`, `to_json`, `from_json`, `report`, `build`, `sample_virtual`

### `src/visibility_budget.rs` (268 lines)
> Deterministic, CPU-only visibility budget scheduler.
- **Types**: `VisibilityCandidate`, `VisibilitySettings`, `VisibilityRuntime`
- **Functions**: `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `candidates`, `selected`, `submit`, `clear`, `step`, `report`, `to_json`, `from_json`

### `src/visual_regression.rs` (380 lines)
> Deterministic, CPU-only perceptual image metrics with replayable state.
- **Types**: `ImageMetricSettings`, `GoldenImage`, `ImageMetrics`, `VisualRegressionRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `to_json`, `from_json`, `compare`, `new`, `settings`, `metrics`, `step`, `to_json`, `from_json`, `report`

### `src/visual_script.rs` (476 lines)
> Deterministic visual-scripting graphs, fixed-step interpreter and editor.
- **Types**: `ScriptValue`, `ScriptNodeKind`, `ScriptNode`, `ScriptEdge`, `ScriptGraph`, `ScriptRuntime`, `VisualScriptEditor`
- **Functions**: `as_bool`, `as_f64`, `to_json`, `from_json`, `as_str`, `from_str`, `new`, `report`, `new`, `add_node`, `remove_node`, `connect`, `validate`, `to_json`, `from_json`, `report`, `new`, `set`, `step`, `trace`, `report`, `new`, `graph`, `add_node`, `remove_node`, `connect`, `move_node`, `set_property`, `pointer`, `undo`, `redo`, `to_gui_frame`, `report`

### `src/volumetric_cloud.rs` (127 lines)
> Deterministic volumetric cloud density with replayable settings.
- **Types**: `CloudSettings`, `CloudRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `density`, `time`, `step`, `to_json`, `from_json`, `report`

### `src/volumetric_fog.rs` (152 lines)
> Deterministic volumetric fog settings and density integration.
- **Types**: `FogSettings`, `FogRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `integral`, `step`, `to_json`, `from_json`, `report`

### `src/waveform_synth.rs` (244 lines)
> Deterministic advanced waveform synthesis: sine, square, saw, triangle and
- **Types**: `WaveformKind`, `SynthSettings`, `SynthRuntime`
- **Functions**: `as_str`, `from_str`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `phase`, `render`, `step`, `to_json`, `from_json`, `report`

### `src/weather_zones.rs` (282 lines)
> Deterministic, CPU-only weather-zone blending with replayable state.
- **Types**: `WeatherZone`, `WeatherSettings`, `WeatherRuntime`
- **Functions**: `validate`, `to_json`, `from_json`, `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `zones`, `rain`, `wind`, `add`, `sample`, `step`, `to_json`, `from_json`, `report`

### `src/web.rs` (138 lines)
> Minimal JSON web console (Rust counterpart of `keystone/web/*`).
- **Types**: `WebApi`
- **Functions**: `new`, `handle`, `serve_stream`, `bind`

### `src/web_routes.rs` (148 lines)
> Versioned JSON route handlers used by the web console and AI clients.
- **Functions**: `editor_examples`, `editor_schema`, `dispatch`, `method_allowed`

### `src/widgets.rs` (11 lines)

### `src/wind_field.rs` (133 lines)
> Deterministic wind field with replayable time evolution.
- **Types**: `WindSettings`, `WindRuntime`
- **Functions**: `new`, `to_json`, `from_json`, `report`, `new`, `settings`, `vectors`, `time`, `step`, `to_json`, `from_json`, `report`

### `src/window_surface.rs` (606 lines)
> Native windowed editor surface (feature `window`).
- **Types**: `WindowConfig`, `EditorPanel`, `EditorSurface`, `NativeWindow`
- **Functions**: `new`, `to_json`, `as_str`, `from_str`, `new`, `config`, `panels`, `selection`, `frames`, `select`, `toggle_panel`, `tick`, `viewport`, `gizmo_mode`, `hovered_gizmo`, `sync_from_editor`, `gizmo_handles`, `gizmo_mesh`, `set_inspector`, `set_timeline`, `set_assets`, `sync_graph_from_editor`, `set_interaction_graph`, `interaction`, `pointer_event`, `set_property_rows`, `drop_asset`, `rebuild_gui`, `rebuild_script_gui`, `pick_gui`, `rebuild_anim_gui`, `pick_script_gui`, `pick_anim_gui`, `scan_assets`, `refresh_asset_browser`, `refresh_content_browser`, `rebuild_workspace_gui`, `dispatch_key`, `rebuild_behavior_gui`, `pick_behavior_gui`, `rebuild_ability_gui`, `pick_ability_gui`, `refresh_splat_browser`, `route_key`, `route_pointer`, `route_resize`, `widgets_report`, `widget_frame`, `pick_widget`, `pick`, `report`, `new`, `title`, `id`, `request_redraw`, `run`, `pick`, `dispatch_pointer`

### `src/winit_event_router.rs` (64 lines)
> Translation of winit OS events into editor commands and widget picks.
- **Functions**: `key_name`, `key_combo`, `mouse_button`, `winit_key_code_name`, `winit_mouse_button`

### `src/world_streaming.rs` (203 lines)
> Spatial world partitioning and dependency-aware streaming.
- **Types**: `WorldCell`, `WorldPartition`, `WorldStreamPolicy`, `WorldStreamer`, `WorldBenchmark`
- **Functions**: `from_scene`, `cell_size`, `cell_ids`, `cells_in_range`, `report`, `new`, `new`, `new_with_dependencies`, `update`, `report`, `report`, `benchmark_world_stream`
