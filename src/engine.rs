//! Headless engine runtime around one `GameModule` (Rust counterpart of `app.Engine`).

use crate::analysis::{frame_stats, report_schema};
use crate::clock::FixedStepClock;
use crate::error::Result;
use crate::input::{ActionState, InputMap};
use crate::persistence::write_json_atomic;
use crate::plugin::{describe_game, GameModule};
use crate::png;
use crate::render::{collect_render_draws, render_draws, Framebuffer, Lighting};
use crate::rng::sha256;
use crate::scene::Scene;
use serde_json::{json, Value};
use std::path::Path;

/// Owns the deterministic runtime around one external game.
pub struct Engine<G: GameModule> {
    pub game: G,
    pub scene: Scene,
    pub input: InputMap,
    pub clock: FixedStepClock,
    pub time: f64,
    pub frames: usize,
    pub paused: bool,
    pub ui_actions: Vec<crate::plugin::UiAction>,
    /// ECS world mirroring the scene, so systems and game code share one frame.
    pub world: crate::ecs::World,
    pub schedule: crate::ecs::Schedule,
    /// Ordered render passes applied after the scene rasterization.
    pub frame_graph: crate::frame_graph::FrameGraph,
    /// Wireframe primitives drawn in the overlay pass.
    pub debug_draw: crate::debug_draw::DebugDraw,
    /// Visual-authoring session mirroring the scene at construction time.
    pub editor: crate::editor_state::EditorState,
    /// Dense archetype/chunk mirror of ECS positions for parallel systems.
    pub archetypes: crate::archetype_ecs::ArchetypeWorld,
    /// Spatial world partition and dependency-aware streaming state.
    pub world_streamer: crate::world_streaming::WorldStreamer,
    /// Deterministic visual-script interpreter advanced once per fixed tick.
    pub script_runtime: crate::visual_script::ScriptRuntime,
    /// Fixed-step animation state-machine controller.
    pub anim_runtime: crate::anim_state_graph::AnimStateRuntime,
    /// Content-hash asset reload watcher exposed to the editor.
    pub hot_reload: crate::asset_hot_reload::HotReloadPipeline,
    /// Deterministic HiZ occlusion culler used by render setup.
    pub hiz_culler: crate::hiz_culling::HizCuller,
    /// Serializable terrain clipmap settings for render setup.
    pub clipmap_settings: crate::terrain_clipmap::ClipmapSettings,
    /// Fixed-step character motor state.
    pub character_motor: crate::character_motor::CharacterMotor,
    /// Serializable skeleton mapping profile for animation retargeting.
    pub retarget_profile: crate::animation_retarget::RetargetProfile,
    /// Fixed-step retarget runtime advanced with the engine clock.
    pub retarget_runtime: crate::animation_retarget::RetargetRuntime,
    /// Fixed-step gameplay behavior runtime.
    pub behavior_runtime: crate::behavior_runtime::BehaviorRuntime,
    /// Fixed-step gameplay ability state.
    pub ability_runtime: crate::gameplay_abilities::AbilityRuntime,
    /// Virtual shadow atlas assignment state.
    pub virtual_shadow: crate::virtual_shadow::VirtualShadowRuntime,
    /// Terrain material splat runtime.
    pub splat_runtime: crate::terrain_splat::SplatRuntime,
    /// Fixed-step ocean surface state.
    pub ocean_runtime: crate::ocean_surface::OceanRuntime,
    /// Versioned save-game slot store.
    pub save_store: crate::save_game::SaveStore,
    /// Fixed-step decal runtime.
    pub decal_runtime: crate::decal_system::DecalRuntime,
    /// Hierarchical gameplay tag registry.
    pub tag_registry: crate::gameplay_tags::GameplayTagRegistry,
    /// Fixed-step volumetric fog state.
    pub fog_runtime: crate::volumetric_fog::FogRuntime,
    /// Deterministic gameplay event bus.
    pub event_bus: crate::event_bus::EventBus,
    /// Fixed-step screen-space reflection state.
    pub ssr_runtime: crate::screen_space_reflections::SSRRuntime,
    /// Fixed-step contact shadow state.
    pub contact_shadow_runtime: crate::screen_space_contact_shadows::ContactShadowRuntime,
    /// Deterministic audio reverb state.
    pub reverb_runtime: crate::audio_reverb::ReverbRuntime,
    /// Animation keyframe compression settings.
    pub compression: crate::animation_compression::CompressionSettings,
    /// Default texture atlas packer.
    pub atlas: crate::texture_atlas::AtlasPacker,
    /// GPU-driven mesh cluster LOD state.
    pub mesh_cluster_runtime: crate::mesh_cluster_lod::MeshClusterRuntime,
    /// Particle force field state.
    pub force_fields: crate::particle_force_fields::ForceFieldRuntime,
    /// Reflection probe streaming state.
    pub reflection_stream: crate::reflection_streaming::ReflectionStreamRuntime,
    /// Temporal anti-aliasing state.
    pub taa_runtime: crate::temporal_aa::TaaRuntime,
    /// Screen-space motion vector field.
    pub motion_field: crate::motion_vectors::MotionFieldRuntime,
    /// Depth-of-field state.
    pub dof_runtime: crate::depth_of_field::DofRuntime,
    /// Ambient-occlusion state.
    pub ao_runtime: crate::ambient_occlusion::AoRuntime,
    /// Motion blur state.
    pub blur_runtime: crate::motion_blur::BlurRuntime,
    /// Analytic atmosphere state.
    pub atmosphere_runtime: crate::atmosphere::AtmosphereRuntime,
    /// Filmic tone-mapping state.
    pub tone_runtime: crate::tone_mapping::ToneRuntime,
    /// Chromatic aberration state.
    pub chromatic_runtime: crate::chromatic_aberration::ChromaticRuntime,
    /// Film grain state.
    pub grain_runtime: crate::film_grain::GrainRuntime,
    /// Wind field state.
    pub wind_runtime: crate::wind_field::WindRuntime,
    /// Procedural scatter state.
    pub scatter_runtime: crate::scatter_field::ScatterRuntime,
    /// Volumetric cloud state.
    pub cloud_runtime: crate::volumetric_cloud::CloudRuntime,
    /// Light-cookie state.
    pub cookie_runtime: crate::light_cookie::CookieRuntime,
    /// Irradiance volume state.
    pub irradiance_runtime: crate::irradiance_volume::IrradianceRuntime,
    /// Color-grading state.
    pub grading_runtime: crate::color_grading::GradingRuntime,
    /// SMAA edge state.
    pub smaa_runtime: crate::smaa::SmaaRuntime,
    /// Light shaft state.
    pub shaft_runtime: crate::light_shaft::ShaftRuntime,
    /// Planar reflection state.
    pub planar_runtime: crate::planar_reflection::PlanarRuntime,
    /// Auto-exposure state.
    pub auto_exposure_runtime: crate::auto_exposure::AutoExposureRuntime,
    /// Verlet cloth state.
    pub cloth_runtime: crate::cloth::ClothRuntime,
    /// Time-of-day and weather state.
    pub day_cycle_runtime: crate::day_cycle::DayCycleRuntime,
    /// Screen-space GI state.
    pub gi_runtime: crate::screen_space_gi::ScreenSpaceGiRuntime,
    /// Subsurface scattering state.
    pub sss_runtime: crate::subsurface_scattering::SubsurfaceRuntime,
    /// Voronoi destruction state.
    pub destruction_runtime: crate::destruction::DestructionRuntime,
    /// Deterministic network link simulator.
    pub net_sim: crate::net_sim::LinkSimulator,
    /// Localization catalog runtime.
    pub localization: crate::localization::LocalizationRuntime,
    /// Reverse asset reference graph.
    pub asset_references: crate::asset_references::ReferenceRuntime,
    /// Audio dynamics compressor.
    pub audio_dynamics: crate::audio_dynamics::DynamicsRuntime,
    /// Per-entity health runtime.
    pub health: crate::health::HealthRuntime,
    /// Fuzzy command palette.
    pub command_palette: crate::command_palette::CommandPalette,
    /// Temporal upscaling state.
    pub upscale_runtime: crate::temporal_upscale::UpscaleRuntime,
    /// Rectangular area light state.
    pub area_light_runtime: crate::area_light::AreaLightRuntime,
    /// Screen-space refraction state.
    pub refraction_runtime: crate::screen_space_refraction::RefractionRuntime,
    /// Transactional item inventory.
    pub inventory: crate::inventory::InventoryRuntime,
    /// Biquad audio filter.
    pub audio_filter: crate::audio_filter::FilterRuntime,
    /// Subtitle caption scheduler.
    pub subtitle_track: crate::subtitle_track::SubtitleRuntime,
    /// SPH-like fluid field.
    pub fluid_runtime: crate::fluid_field::FluidRuntime,
    /// Deterministic ragdoll joints.
    pub ragdoll_runtime: crate::ragdoll::RagdollRuntime,
    /// Audio occlusion rays.
    pub audio_occlusion: crate::audio_occlusion::OcclusionRuntime,
    /// Waveform synthesizer.
    pub waveform_synth: crate::waveform_synth::SynthRuntime,
    /// Equipment slot runtime.
    pub equipment: crate::equipment::EquipmentRuntime,
    /// Spawn director.
    pub spawn_director: crate::spawn_director::SpawnRuntime,
    /// Motion matching database.
    pub motion_match: crate::motion_matching::MotionMatchRuntime,
    /// Formation slot assignments.
    pub formation: crate::formation_ai::FormationRuntime,
    /// Crafting queue.
    pub crafting: crate::crafting::CraftRuntime,
    /// Perceptual golden-image metrics.
    pub visual_regression: crate::visual_regression::VisualRegressionRuntime,
    /// Quadric mesh simplification.
    pub simplify: crate::mesh_simplify::SimplifyRuntime,
    /// View-binned impostor selection.
    pub impostor_runtime: crate::impostor_lod::ImpostorRuntime,
    /// Path tracing radiance cache.
    pub path_trace_runtime: crate::path_tracing_cache::TraceRuntime,
    /// Build profile registry.
    pub build_profiles: crate::build_profiles::ProfileRuntime,
    /// Animation montage composite.
    pub montage: crate::animation_montage::MontageRuntime,
    /// Weighted loot tables.
    pub loot: crate::loot_tables::LootRuntime,
    /// Timed status effects.
    pub status: crate::status_effects::StatusRuntime,
    /// XP progression tracks.
    pub progression: crate::progression::ProgressionRuntime,
    /// Achievement tracker.
    pub achievements: crate::achievement_tracker::AchievementRuntime,
    /// Quest log.
    pub quests: crate::quest_log::QuestRuntime,
    /// Dialogue tree.
    pub dialogue: crate::dialogue_tree::DialogueRuntime,
    /// Faction reputation.
    pub faction_reputation: crate::faction_reputation::ReputationRuntime,
    /// Shop economy.
    pub shop: crate::economy_shop::ShopRuntime,
    /// Fog of war.
    pub fog_of_war: crate::fog_of_war::FogRuntime,
    /// Procedural noise field.
    pub noise_runtime: crate::procedural_noise::NoiseRuntime,
    /// Generic cooldowns.
    pub cooldowns: crate::cooldown_manager::CooldownRuntime,
    /// Curve evaluator.
    pub curve_evaluator: crate::curve_evaluator::CurveRuntime,
    /// Procedural name generator.
    pub name_generator: crate::name_generator::NameRuntime,
    /// Hitstop time freeze.
    pub hitstop: crate::hitstop::HitstopRuntime,
    /// Audio sidechain ducking.
    pub ducking: crate::audio_ducking::DuckRuntime,
    /// Tween engine.
    pub tweens: crate::tween_engine::TweenRuntime,
    /// Spatial hash grid.
    pub spatial: crate::spatial_hash::SpatialRuntime,
    /// Frame budget tracker.
    pub budget: crate::frame_budget::BudgetRuntime,
    /// Scheduled event clock.
    pub scheduler: crate::event_scheduler::SchedulerRuntime,
    /// Loadout presets.
    pub loadout: crate::loadout::LoadoutRuntime,
    /// Hit feedback tracker.
    pub feedback: crate::hit_feedback::FeedbackRuntime,
    /// Patrol path runtime.
    pub patrol: crate::patrol_path::PatrolRuntime,
    /// Harvestable resource nodes.
    pub nodes: crate::resource_node::NodeRuntime,
    /// Visibility budget scheduler.
    pub visibility: crate::visibility_budget::VisibilityRuntime,
    /// Lag compensation history.
    pub lag: crate::lag_compensation::LagRuntime,
    /// Ambient audio zones.
    pub ambient: crate::ambient_audio::AmbientRuntime,
    /// Footstep surface regions.
    pub surfaces: crate::footstep_surfaces::SurfaceRuntime,
    /// Audio playlist scheduler.
    pub playlist: crate::audio_playlist::PlaylistRuntime,
    /// Save migration planner.
    pub migration: crate::save_migration::MigrationRuntime,
    /// Project settings registry.
    pub settings_registry: crate::settings_registry::RegistryRuntime,
    /// Skill tree progression.
    pub skills: crate::skill_tree::SkillRuntime,
    /// Entity label registry.
    pub labels: crate::entity_labels::LabelRuntime,
    /// Replay bookmarks.
    pub bookmarks: crate::replay_bookmarks::BookmarkRuntime,
    /// AI blackboard.
    pub blackboard: crate::ai_blackboard::BlackboardRuntime,
    /// Camera target lock.
    pub lock: crate::camera_target_lock::LockRuntime,
    /// Crafting station queue.
    pub station: crate::crafting_station::StationRuntime,
    /// Particle emitter shape sampler.
    pub emitter: crate::particle_emitter_shapes::EmitterRuntime,
    /// Replay speed keys.
    pub replay_speed: crate::replay_speed::SpeedRuntime,
    /// Terrain erosion field.
    pub erosion_runtime: crate::terrain_erosion::ErosionRuntime,
    /// Projectile ballistics.
    pub ballistics: crate::projectile_ballistics::BallisticRuntime,
    /// Weather zone blending.
    pub weather: crate::weather_zones::WeatherRuntime,
    /// Inventory weight accounting.
    pub weight: crate::inventory_weight::WeightRuntime,
    /// AI cover point selection.
    pub cover: crate::cover_system::CoverRuntime,
    /// Damage volume accumulation.
    pub damage: crate::damage_zones::DamageRuntime,
    /// Lightning strike scheduler.
    pub lightning: crate::lightning_system::LightningRuntime,
    step: f64,
}

impl<G: GameModule> Engine<G> {
    pub fn new(game: G, scene: Option<Scene>) -> Result<Self> {
        let scene = match scene { Some(scene) => scene, None => game.build_scene()? };
        let mut input = InputMap::default();
        game.bind_input(&mut input)?;
        let ui_actions = game.ui_actions();

        let partition = crate::world_streaming::WorldPartition::from_scene(&scene, 10.0).unwrap();
        let world_streamer = crate::world_streaming::WorldStreamer::new(partition);
        let script_runtime = crate::visual_script::ScriptRuntime::new(
            crate::visual_script::ScriptGraph::new());
        let anim_runtime = crate::anim_state_graph::AnimStateRuntime::new(
            crate::anim_state_graph::AnimControllerGraph::new(), 1.0 / 60.0)
            .expect("default animation controller is valid");
        let hot_reload = crate::asset_hot_reload::HotReloadPipeline::new();
        let character_motor = crate::character_motor::CharacterMotor::default();
        let retarget_profile = crate::animation_retarget::RetargetProfile::new(
            "default",
            vec![crate::animation_retarget::BoneMapping::new(
                "hips", "hips", 1.0, crate::math3d::Quat::IDENTITY,
            ).expect("default bone mapping is valid")],
        ).expect("default retarget profile is valid");
        let behavior_tree = crate::behavior_tree::BehaviorTree::new(
            crate::behavior_tree::BehaviorNode::Action("idle".to_string()));
        let behavior_runtime = crate::behavior_runtime::BehaviorRuntime::new(behavior_tree);
        let save_store = crate::save_game::SaveStore::new();
        let event_bus = crate::event_bus::EventBus::new();
        let upscale_runtime = crate::temporal_upscale::UpscaleRuntime::new(
            crate::temporal_upscale::UpscaleSettings::new(32, 24, 64, 48, 0.2, 0.9, 1.0)
                .expect("default upscale settings are valid"),
        ).expect("default upscale runtime is valid");
        let area_light_runtime = crate::area_light::AreaLightRuntime::new(
            crate::area_light::AreaLightSettings::new(64, 48, 8)
                .expect("default area light settings are valid"),
        ).expect("default area light runtime is valid");
        let refraction_runtime = crate::screen_space_refraction::RefractionRuntime::new(
            crate::screen_space_refraction::RefractionSettings::new(64, 48, 16, 1.33, 0.5, 0.1)
                .expect("default refraction settings are valid"),
        ).expect("default refraction runtime is valid");
        let waveform_synth = crate::waveform_synth::SynthRuntime::new(
            crate::waveform_synth::SynthSettings::new(
                crate::waveform_synth::WaveformKind::Sine, 440.0, 22050, 1.0, 64,
            ).expect("default waveform settings are valid"),
        ).expect("default waveform runtime is valid");
        let equipment = crate::equipment::EquipmentRuntime::new(
            crate::equipment::EquipmentSettings::new(
                vec![crate::equipment::EquipSlot::Head, crate::equipment::EquipSlot::Chest,
                     crate::equipment::EquipSlot::Hands, crate::equipment::EquipSlot::Feet,
                     crate::equipment::EquipSlot::MainHand, crate::equipment::EquipSlot::OffHand],
                100.0,
            ).expect("default equipment settings are valid"),
        );
        let spawn_director = crate::spawn_director::SpawnRuntime::new(
            crate::spawn_director::SpawnSettings::new(0xC0FFEE, 4, 32)
                .expect("default spawn settings are valid"),
        );
        let motion_match = crate::motion_matching::MotionMatchRuntime::new(
            crate::motion_matching::MotionMatchSettings::new(64, 4, vec![1.0, 1.0, 1.0])
                .expect("default motion-match settings are valid"),
        );
        let formation = crate::formation_ai::FormationRuntime::new(
            crate::formation_ai::FormationSettings::new(8, 8, 1.0, 0.0)
                .expect("default formation settings are valid"),
        );
        let crafting = crate::crafting::CraftRuntime::new(
            crate::crafting::CraftSettings::new(8, 8)
                .expect("default crafting settings are valid"),
        );
        let visual_regression = crate::visual_regression::VisualRegressionRuntime::new(
            crate::visual_regression::ImageMetricSettings::new(
                8, 8, 255.0, 0.01, 0.03, 0.01, 30.0, 0.95, 120.0,
            ).expect("default image metric settings are valid"),
            vec![128u8; 8 * 8 * 3],
        ).expect("default visual regression runtime is valid");
        let simplify = crate::mesh_simplify::SimplifyRuntime::new(
            crate::mesh_simplify::SimplifySettings::new(8, 8, 1e-9)
                .expect("default simplify settings are valid"),
            crate::mesh_simplify::cube_mesh(),
        ).expect("default simplify runtime is valid");
        let impostor_runtime = crate::impostor_lod::ImpostorRuntime::new(
            crate::impostor_lod::ImpostorSettings::new(8, 48, 60.0, 96.0, 2.0, 0.1, 16)
                .expect("default impostor settings are valid"),
        );
        let path_trace_runtime = crate::path_tracing_cache::TraceRuntime::new(
            crate::path_tracing_cache::TraceSettings::new(32, 24, 4, 0xC0FFEE, 3)
                .expect("default path trace settings are valid"),
        ).expect("default path trace runtime is valid");
        let build_profiles = crate::build_profiles::ProfileRuntime::new(
            crate::build_profiles::ProfileSettings::new(8, 8)
                .expect("default profile settings are valid"),
        );
        let montage = crate::animation_montage::MontageRuntime::new(
            crate::animation_montage::MontageSettings::new(8, 16, 0.1)
                .expect("default montage settings are valid"),
        );
        let loot = crate::loot_tables::LootRuntime::new(
            crate::loot_tables::LootSettings::new(0xC0FFEE, 32, 64, 64, 8)
                .expect("default loot settings are valid"),
        );
        let status = crate::status_effects::StatusRuntime::new(
            crate::status_effects::StatusSettings::new(32, 64, 16)
                .expect("default status settings are valid"),
        );
        let progression = crate::progression::ProgressionRuntime::new(
            crate::progression::ProgressionSettings::new(16, 100, 2, 50, 1)
                .expect("default progression settings are valid"),
        );
        let achievements = crate::achievement_tracker::AchievementRuntime::new(
            crate::achievement_tracker::AchievementSettings::new(32, 64)
                .expect("default achievement settings are valid"),
        );
        let quests = crate::quest_log::QuestRuntime::new(
            crate::quest_log::QuestSettings::new(32, 64)
                .expect("default quest settings are valid"),
        );
        let dialogue = crate::dialogue_tree::DialogueRuntime::new(
            crate::dialogue_tree::DialogueSettings::new(64, 32)
                .expect("default dialogue settings are valid"),
        );
        let faction_reputation = crate::faction_reputation::ReputationRuntime::new(
            crate::faction_reputation::FactionSettings::new(16, 64, 25, 75)
                .expect("default faction settings are valid"),
        );
        let shop = crate::economy_shop::ShopRuntime::new(
            crate::economy_shop::ShopSettings::new(16, 64, 1000)
                .expect("default shop settings are valid"),
        );
        let fog_of_war = crate::fog_of_war::FogRuntime::new(
            crate::fog_of_war::FogSettings::new(64, 48, 8.0, 0.25, 0.3)
                .expect("default fog settings are valid"),
        ).expect("default fog runtime is valid");
        let noise_runtime = crate::procedural_noise::NoiseRuntime::new(
            crate::procedural_noise::NoiseSettings::new(32, 24, 2.0, 0xC0FFEE, 4,
                crate::procedural_noise::NoiseKind::Value)
                .expect("default noise settings are valid"),
        ).expect("default noise runtime is valid");
        let cooldowns = crate::cooldown_manager::CooldownRuntime::new(
            crate::cooldown_manager::CooldownSettings::new(32, 64)
                .expect("default cooldown settings are valid"),
        );
        let curve_evaluator = crate::curve_evaluator::CurveRuntime::new(
            crate::curve_evaluator::CurveSettings::new("speed", 16, true)
                .expect("default curve settings are valid"),
        ).expect("default curve runtime is valid");
        let name_generator = crate::name_generator::NameRuntime::new(
            crate::name_generator::NameSettings::new(0xC0FFEE, 2, 4,
                crate::name_generator::NameStyle::Fantasy)
                .expect("default name settings are valid"),
        );
        let hitstop = crate::hitstop::HitstopRuntime::new(
            crate::hitstop::HitstopSettings::new(16, 30, 0.1)
                .expect("default hitstop settings are valid"),
        );
        let ducking = crate::audio_ducking::DuckRuntime::new(
            crate::audio_ducking::DuckSettings::new(-12.0, -6.0, 16, 128, 8)
                .expect("default ducking settings are valid"),
        ).expect("default ducking runtime is valid");
        let tweens = crate::tween_engine::TweenRuntime::new(
            crate::tween_engine::TweenSettings::new(32, 64)
                .expect("default tween settings are valid"),
        );
        let spatial = crate::spatial_hash::SpatialRuntime::new(
            crate::spatial_hash::SpatialSettings::new(1.0, 64, 32)
                .expect("default spatial settings are valid"),
        ).expect("default spatial runtime is valid");
        let budget = crate::frame_budget::BudgetRuntime::new(
            crate::frame_budget::BudgetSettings::new(16_000, 64, 0.8)
                .expect("default budget settings are valid"),
        );
        let scheduler = crate::event_scheduler::SchedulerRuntime::new(
            crate::event_scheduler::SchedulerSettings::new(64, 128)
                .expect("default scheduler settings are valid"),
        );
        let loadout = crate::loadout::LoadoutRuntime::new(
            crate::loadout::LoadoutSettings::new(32, 16)
                .expect("default loadout settings are valid"),
        );
        let feedback = crate::hit_feedback::FeedbackRuntime::new(
            crate::hit_feedback::FeedbackSettings::new(64, 2.0, 0.25)
                .expect("default feedback settings are valid"),
        );
        let patrol = crate::patrol_path::PatrolRuntime::new(
            crate::patrol_path::PatrolSettings::new(16, 8, 1.0)
                .expect("default patrol settings are valid"),
        );
        let nodes = crate::resource_node::NodeRuntime::new(
            crate::resource_node::NodeSettings::new(32, 64)
                .expect("default node settings are valid"),
        );
        let visibility = crate::visibility_budget::VisibilityRuntime::new(
            crate::visibility_budget::VisibilitySettings::new(8, 64, 0.2)
                .expect("default visibility settings are valid"),
        );
        let lag = crate::lag_compensation::LagRuntime::new(
            crate::lag_compensation::LagSettings::new(64, 32)
                .expect("default lag settings are valid"),
        );
        let ambient = crate::ambient_audio::AmbientRuntime::new(
            crate::ambient_audio::AmbientSettings::new(16, 0.5)
                .expect("default ambient settings are valid"),
        ).expect("default ambient runtime is valid");
        let surfaces = crate::footstep_surfaces::SurfaceRuntime::new(
            crate::footstep_surfaces::SurfaceSettings::new(16, 1.0)
                .expect("default surface settings are valid"),
        );
        let playlist = crate::audio_playlist::PlaylistRuntime::new(
            crate::audio_playlist::PlaylistSettings::new(8, crate::audio_playlist::PlayMode::Loop, 7)
                .expect("default playlist settings are valid"),
        );
        let migration = crate::save_migration::MigrationRuntime::new(
            crate::save_migration::MigrationSettings::new(5, 1, 16)
                .expect("default migration settings are valid"),
        );
        let settings_registry = crate::settings_registry::RegistryRuntime::new(
            crate::settings_registry::RegistrySettings::new(64, 32)
                .expect("default registry settings are valid"),
        );
        let skills = crate::skill_tree::SkillRuntime::new(
            crate::skill_tree::SkillSettings::new(16, 20)
                .expect("default skill settings are valid"),
        );
        let labels = crate::entity_labels::LabelRuntime::new(
            crate::entity_labels::LabelSettings::new(64, 128)
                .expect("default label settings are valid"),
        );
        let bookmarks = crate::replay_bookmarks::BookmarkRuntime::new(
            crate::replay_bookmarks::BookmarkSettings::new(32, 64)
                .expect("default bookmark settings are valid"),
        );
        let blackboard = crate::ai_blackboard::BlackboardRuntime::new(
            crate::ai_blackboard::BlackboardSettings::new(32, 64)
                .expect("default blackboard settings are valid"),
        );
        let lock = crate::camera_target_lock::LockRuntime::new(
            crate::camera_target_lock::LockSettings::new(16, 2.0, 50.0)
                .expect("default lock settings are valid"),
        );
        let station = crate::crafting_station::StationRuntime::new(
            crate::crafting_station::StationSettings::new(16, 2.0, 64)
                .expect("default station settings are valid"),
        );
        let emitter = crate::particle_emitter_shapes::EmitterRuntime::new(
            crate::particle_emitter_shapes::EmitterSettings::new(
                crate::particle_emitter_shapes::EmitterShape::Circle,
                7, 2.0, 4.0, 4.0, 64,
            ).expect("default emitter settings are valid"),
        ).expect("default emitter runtime is valid");
        let replay_speed = crate::replay_speed::SpeedRuntime::new(
            crate::replay_speed::SpeedSettings::new(0.25, 4.0, 32)
                .expect("default replay speed settings are valid"),
        );
        let erosion_runtime = crate::terrain_erosion::ErosionRuntime::new(
            crate::terrain_erosion::ErosionSettings::new(16, 16, 4, 0.2, 0.05)
                .expect("default erosion settings are valid"),
        ).expect("default erosion runtime is valid");
        let ballistics = crate::projectile_ballistics::BallisticRuntime::new(
            crate::projectile_ballistics::BallisticSettings::new(32, -9.81, 0.01, 100.0)
                .expect("default ballistics settings are valid"),
        );
        let weather = crate::weather_zones::WeatherRuntime::new(
            crate::weather_zones::WeatherSettings::new(16, 0.5)
                .expect("default weather settings are valid"),
        ).expect("default weather runtime is valid");
        let weight = crate::inventory_weight::WeightRuntime::new(
            crate::inventory_weight::WeightSettings::new(16, 100.0)
                .expect("default weight settings are valid"),
        );
        let cover = crate::cover_system::CoverRuntime::new(
            crate::cover_system::CoverSettings::new(16, 0.25)
                .expect("default cover settings are valid"),
        ).expect("default cover runtime is valid");
        let damage = crate::damage_zones::DamageRuntime::new(
            crate::damage_zones::DamageSettings::new(16, 0.25, 64)
                .expect("default damage settings are valid"),
        ).expect("default damage runtime is valid");
        let lightning = crate::lightning_system::LightningRuntime::new(
            crate::lightning_system::LightningSettings::new(32, 7, 2)
                .expect("default lightning settings are valid"),
        );
        let fluid_runtime = crate::fluid_field::FluidRuntime::new(
            crate::fluid_field::FluidSettings::new(16, 0.5, 1.0, 0.1, 9.8, 0.01, 4.0)
                .expect("default fluid settings are valid"),
        ).expect("default fluid runtime is valid");
        let ragdoll_runtime = crate::ragdoll::RagdollRuntime::new(
            crate::ragdoll::RagdollSettings::new(0.2, 9.8, 1.0)
                .expect("default ragdoll settings are valid"),
        );
        let audio_occlusion = crate::audio_occlusion::OcclusionRuntime::new(
            crate::audio_occlusion::OcclusionSettings::new(16, 0.2, 0.5)
                .expect("default occlusion settings are valid"),
        );
        let inventory = crate::inventory::InventoryRuntime::new(
            crate::inventory::InventorySettings::new(8, 16, 100.0)
                .expect("default inventory settings are valid"),
        );
        let audio_filter = crate::audio_filter::FilterRuntime::new(
            crate::audio_filter::FilterSettings::new(
                crate::audio_filter::FilterKind::LowPass, 8000.0, 0.7071, 22050,
            ).expect("default audio filter settings are valid"),
        ).expect("default audio filter runtime is valid");
        let subtitle_track = crate::subtitle_track::SubtitleRuntime::new(
            crate::subtitle_track::SubtitleSettings::new("en", 2, 0.25)
                .expect("default subtitle settings are valid"),
        );
        let audio_dynamics = crate::audio_dynamics::DynamicsRuntime::new(
            crate::audio_dynamics::DynamicsSettings::new(-18.0, 4.0, 6.0, 16, 128, 6.0, 0.0)
                .expect("default dynamics settings are valid"),
        ).expect("default dynamics runtime is valid");
        let health = crate::health::HealthRuntime::new(
            crate::health::HealthSettings::new(100.0, 1.0)
                .expect("default health settings are valid"),
        );
        let command_palette = crate::command_palette::CommandPalette::new(
            crate::command_palette::PaletteSettings::new(8, 0, false)
                .expect("default palette settings are valid"),
        );
        let net_sim = crate::net_sim::LinkSimulator::new(
            crate::net_sim::LinkSettings::new(2, 1, 50, 1, 64, 0xC0FFEE)
                .expect("default link settings are valid"),
        );
        let localization = crate::localization::LocalizationRuntime::new(
            crate::localization::LocaleSettings::new("en", vec!["en".to_string()], vec![], false, 8)
                .expect("default locale settings are valid"),
        );
        let asset_references = crate::asset_references::ReferenceRuntime::new(
            crate::asset_references::ReferenceSettings::new(16, vec!["root".to_string()], true)
                .expect("default reference settings are valid"),
        );
        let gi_runtime = crate::screen_space_gi::ScreenSpaceGiRuntime::new(
            crate::screen_space_gi::GiSettings::new(64, 48, 0.25, 8, 0.8)
                .expect("default GI settings are valid"),
        ).expect("default GI runtime is valid");
        let sss_runtime = crate::subsurface_scattering::SubsurfaceRuntime::new(
            crate::subsurface_scattering::SssSettings::new(64, 48, 0.3, 8, [1.0, 0.4, 0.25], 0.9)
                .expect("default SSS settings are valid"),
        ).expect("default SSS runtime is valid");
        let destruction_runtime = crate::destruction::DestructionRuntime::new(
            crate::destruction::DestructionSettings::new(8.0, 6.0, 12, 17, 0.98, 0.4, 9.81)
                .expect("default destruction settings are valid"),
        ).expect("default destruction runtime is valid");
        let cloth_runtime = crate::cloth::ClothRuntime::new(
            crate::cloth::ClothSettings::new(16, 12, 0.25, 0.98, 9.81, 3)
                .expect("default cloth settings are valid"),
        ).expect("default cloth runtime is valid");
        let day_cycle_runtime = crate::day_cycle::DayCycleRuntime::new(
            crate::day_cycle::DayCycleSettings::new(120.0, 0.25, 0.75, 5.0, 1.2, 40.0)
                .expect("default day-cycle settings are valid"),
        ).expect("default day-cycle runtime is valid");
        let auto_exposure_runtime = crate::auto_exposure::AutoExposureRuntime::new(
            crate::auto_exposure::ExposureSettings::new(64, 48, 64, -4.0, 4.0, 0.25)
                .expect("default auto-exposure settings are valid"),
        ).expect("default auto-exposure runtime is valid");
        let planar_runtime = crate::planar_reflection::PlanarRuntime::new(
            crate::planar_reflection::PlanarSettings::new(64, 48, 0.5, 0.8)
                .expect("default planar settings are valid"),
        ).expect("default planar runtime is valid");
        let shaft_runtime = crate::light_shaft::ShaftRuntime::new(
            crate::light_shaft::ShaftSettings::new(64, 48, 0.9, 0.96)
                .expect("default shaft settings are valid"),
        ).expect("default shaft runtime is valid");
        let smaa_runtime = crate::smaa::SmaaRuntime::new(
            crate::smaa::SmaaSettings::new(64, 48, 0.2, 4)
                .expect("default SMAA settings are valid"),
        ).expect("default SMAA runtime is valid");
        let grading_runtime = crate::color_grading::GradingRuntime::new(
            crate::color_grading::GradingSettings::new(64, 0.05, 1.1, 0.9, 1.2)
                .expect("default grading settings are valid"),
        ).expect("default grading runtime is valid");
        let irradiance_runtime = crate::irradiance_volume::IrradianceRuntime::new(
            crate::irradiance_volume::VolumeSettings::new(8, 8, 0.5, 1.0)
                .expect("default irradiance settings are valid"),
        ).expect("default irradiance runtime is valid");
        let cookie_runtime = crate::light_cookie::CookieRuntime::new(
            crate::light_cookie::CookieSettings::new(64, 48, 2.0, 0.25)
                .expect("default cookie settings are valid"),
        ).expect("default cookie runtime is valid");
        let cloud_runtime = crate::volumetric_cloud::CloudRuntime::new(
            crate::volumetric_cloud::CloudSettings::new(64, 48, 0.6, 1.2)
                .expect("default cloud settings are valid"),
        ).expect("default cloud runtime is valid");
        let scatter_runtime = crate::scatter_field::ScatterRuntime::new(
            crate::scatter_field::ScatterSettings::new(8.0, 8.0, 0.5, 17)
                .expect("default scatter settings are valid"),
        ).expect("default scatter runtime is valid");
        let wind_runtime = crate::wind_field::WindRuntime::new(
            crate::wind_field::WindSettings::new(64, 48, 1.5, 0.5)
                .expect("default wind settings are valid"),
        ).expect("default wind runtime is valid");
        let grain_runtime = crate::film_grain::GrainRuntime::new(
            crate::film_grain::GrainSettings::new(64, 48, 0.3, true, 7)
                .expect("default grain settings are valid"),
        ).expect("default grain runtime is valid");
        let chromatic_runtime = crate::chromatic_aberration::ChromaticRuntime::new(
            crate::chromatic_aberration::ChromaticSettings::new(64, 48, 0.5, true)
                .expect("default chromatic settings are valid"),
        ).expect("default chromatic runtime is valid");
        let tone_runtime = crate::tone_mapping::ToneRuntime::new(
            crate::tone_mapping::ToneSettings::new(
                256, 1.0, 1.0, 2.2, crate::tone_mapping::ToneCurve::Filmic,
            ).expect("default tone settings are valid"),
        ).expect("default tone runtime is valid");
        let atmosphere_runtime = crate::atmosphere::AtmosphereRuntime::new(
            crate::atmosphere::AtmosphereSettings::new(64, 48, 0.5, 2.0, 0.3)
                .expect("default atmosphere settings are valid"),
        ).expect("default atmosphere runtime is valid");
        let blur_runtime = crate::motion_blur::BlurRuntime::new(
            crate::motion_blur::BlurSettings::new(64, 48, 0.5, 1.0)
                .expect("default blur settings are valid"),
        ).expect("default blur runtime is valid");
        let ao_runtime = crate::ambient_occlusion::AoRuntime::new(
            crate::ambient_occlusion::AoSettings::new(64, 48, 2.0, 0.6, 0.25)
                .expect("default AO settings are valid"),
        ).expect("default AO runtime is valid");
        let dof_runtime = crate::depth_of_field::DofRuntime::new(
            crate::depth_of_field::DofSettings::new(64, 48, 0.4, 0.08, 1.5)
                .expect("default DoF settings are valid"),
        ).expect("default DoF runtime is valid");
        let motion_field = crate::motion_vectors::MotionFieldRuntime::new(
            crate::motion_vectors::MotionVectorSettings::new(64, 48, 0.5, 1.0)
                .expect("default motion settings are valid"),
        ).expect("default motion field is valid");
        let taa_runtime = crate::temporal_aa::TaaRuntime::new(
            crate::temporal_aa::TaaSettings::new(64, 48, 0.9, 1.0, true)
                .expect("default TAA settings are valid"),
        ).expect("default TAA runtime is valid");
        let reflection_stream = crate::reflection_streaming::ReflectionStreamRuntime::new(
            crate::reflection_streaming::StreamingSettings::new(2, 24.0, 1.5)
                .expect("default stream settings are valid"),
            vec![crate::reflection_streaming::ProbeSource::new(
                1, crate::math3d::Vec3::ZERO, 1.0,
            ).expect("default probe source is valid")],
        ).expect("default reflection stream is valid");
        let force_fields = crate::particle_force_fields::ForceFieldRuntime::new(vec![
            crate::particle_force_fields::ParticleForceField::new(
                0, crate::math3d::Vec3::ZERO, 4.0, 1.0,
                crate::particle_force_fields::ForceKind::Attract,
            ).expect("default force field is valid"),
        ]).expect("default force runtime is valid");
        let mesh_cluster_runtime = crate::mesh_cluster_lod::MeshClusterRuntime::new(vec![
            crate::mesh_cluster_lod::MeshCluster::new(
                0, crate::math3d::Vec3::ZERO, 1.0, 128, 0.01,
            ).expect("default cluster is valid"),
            crate::mesh_cluster_lod::MeshCluster::new(
                1, crate::math3d::Vec3::new(10.0, 0.0, 0.0), 1.0, 128, 0.02,
            ).expect("default cluster is valid"),
            crate::mesh_cluster_lod::MeshCluster::new(
                2, crate::math3d::Vec3::new(40.0, 0.0, 0.0), 1.0, 128, 0.04,
            ).expect("default cluster is valid"),
        ]).expect("default cluster runtime is valid");
        let atlas = crate::texture_atlas::AtlasPacker::new(64, 64, 2)
            .expect("default atlas is valid");
        let compression = crate::animation_compression::CompressionSettings::new(12)
            .expect("default compression settings are valid");
        let reverb_runtime = crate::audio_reverb::ReverbRuntime::new(
            8000,
            vec![crate::audio_reverb::ReverbZone::new(
                "room", crate::math3d::Vec3::ZERO, 10.0, 0.6, 0.01, 0.4,
            ).expect("default reverb zone is valid")],
        ).expect("default reverb runtime is valid");
        let contact_shadow_runtime = crate::screen_space_contact_shadows::ContactShadowRuntime::new(
            crate::screen_space_contact_shadows::ContactShadowSettings::new(
                64, 48, 8, 0.6, 0.8, 0.01,
            ).expect("default contact shadow settings are valid"),
        ).expect("default contact shadow runtime is valid");
        let ssr_runtime = crate::screen_space_reflections::SSRRuntime::new(
            crate::screen_space_reflections::SSRSettings::new(
                64, 48, 16, 0.35, 0.6, 0.8,
            ).expect("default SSR settings are valid"),
        ).expect("default SSR runtime is valid");
        let fog_runtime = crate::volumetric_fog::FogRuntime::new(
            crate::volumetric_fog::FogSettings::new(
                64, 48, 0.25, 0.4, 0.15, 8,
                crate::math3d::Vec3::new(0.5, 0.6, 0.7),
            ).expect("default fog settings are valid"),
        ).expect("default fog runtime is valid");
        let mut tag_registry = crate::gameplay_tags::GameplayTagRegistry::new();
        let _ = tag_registry.register("state");
        let _ = tag_registry.register("state.idle");
        let decal_runtime = crate::decal_system::DecalRuntime::new(vec![
            crate::decal_system::DecalDefinition::new(
                "default", crate::math3d::Vec3::ZERO, crate::math3d::Vec3::ONE,
                crate::math3d::Vec3::ONE, 1.0, 0.5,
            ).expect("default decal is valid"),
        ]).expect("default decal runtime is valid");
        let ocean_runtime = crate::ocean_surface::OceanRuntime::new(
            crate::ocean_surface::WaveSpectrumSettings::new(16, 1.0, 0.6, 7)
                .expect("default ocean settings are valid"),
        ).expect("default ocean runtime is valid");
        let splat_runtime = crate::terrain_splat::SplatRuntime::new(
            crate::terrain_splat::SplatDocument::new(
                "default", 8,
                vec![crate::terrain_splat::SplatLayer::new(
                    "grass", "Grass", crate::math3d::Vec3::new(0.2, 0.5, 0.15),
                    0.8, 0.0, 0.0, 0.0,
                ).expect("default splat layer is valid")],
            ).expect("default splat document is valid"),
        ).expect("default splat runtime is valid");
        let virtual_shadow = crate::virtual_shadow::VirtualShadowRuntime::new(
            crate::virtual_shadow::VirtualShadowSettings::new(128, 32, 4, 0.001)
                .expect("default virtual shadow settings are valid"),
            vec![crate::virtual_shadow::ShadowLight::new(
                1, crate::math3d::Vec3::ZERO, 3.0, 1.0,
            ).expect("default shadow light is valid")],
        ).expect("default virtual shadow runtime is valid");
        let ability_runtime = crate::gameplay_abilities::AbilityRuntime::new(vec![
            crate::gameplay_abilities::AbilityDefinition::new(
                "strike", "Strike", 1.0, 0.0, vec![crate::gameplay_abilities::EffectSpec::new(
                    crate::gameplay_abilities::EffectKind::Damage, 5.0, 0.0,
                ).expect("default effect is valid")],
            ).expect("default ability is valid"),
        ]).expect("default ability runtime is valid");
        let retarget_runtime = crate::animation_retarget::RetargetRuntime::new(
            retarget_profile.clone(),
            crate::animation::AnimationClip::empty("default-retarget")
                .expect("default clip is valid"),
        ).expect("default retarget runtime is valid");
        let clipmap_settings = crate::terrain_clipmap::ClipmapSettings::new(
            4, 3, 8, 1.5, 7).expect("default clipmap settings are valid");
        let hiz_culler = crate::hiz_culling::HizCuller::new(
            crate::hiz_culling::CullSettings::new(1280, 720, 0.01)
                .expect("default cull settings are valid"));

        let mut archetypes = crate::archetype_ecs::ArchetypeWorld::new();
        let _ = archetypes.register("position", 3);
        for _ in scene.nodes() { let _ = archetypes.spawn(&["position"]); }

        let mut world = crate::ecs::World::new();
        crate::runtime::sync_scene_to_world(&scene, &mut world);
        world.insert_resource(crate::ecs::RenderQueue::default());
        world.insert_resource(crate::physics_world::Gravity::default());
        world.insert_resource(crate::physics_world::PhysicsReport::default());
        let mut schedule = crate::ecs::Schedule::new();
        schedule.add(crate::ecs::HierarchySystem);
        schedule.add(crate::behavior_tree::BehaviorSystem);
        schedule.add(crate::ecs::MovementSystem);
        schedule.add(crate::physics_world::PhysicsSystem);
        schedule.add(crate::ecs::RenderSystem);

        let ids: Vec<String> = scene.nodes().iter().map(|node| node.id.clone()).collect();
        let mut editor = crate::editor_state::EditorState::new(scene.clone());
        let _ = editor.dispatch("/api/selection", "POST", Some(&json!({"ids": ids})));

        Ok(Self {
            game, scene, input,
            clock: FixedStepClock::with_defaults(),
            time: 0.0, frames: 0, paused: false, ui_actions,
            world, schedule,
            frame_graph: crate::frame_graph::FrameGraph::new(),
            debug_draw: crate::debug_draw::DebugDraw::new(),
            editor, archetypes, world_streamer, script_runtime, anim_runtime, hot_reload,
            hiz_culler, clipmap_settings, character_motor, retarget_profile,
            retarget_runtime, behavior_runtime, ability_runtime, virtual_shadow,
            splat_runtime, ocean_runtime, save_store, decal_runtime, tag_registry,
            fog_runtime, event_bus, ssr_runtime, contact_shadow_runtime,
            reverb_runtime, compression, atlas, mesh_cluster_runtime, force_fields,
            reflection_stream, taa_runtime, motion_field, dof_runtime, ao_runtime, blur_runtime,
            atmosphere_runtime, tone_runtime, chromatic_runtime, grain_runtime, wind_runtime,
            scatter_runtime, cloud_runtime, cookie_runtime, irradiance_runtime, grading_runtime,
            smaa_runtime, shaft_runtime, planar_runtime, auto_exposure_runtime,
            cloth_runtime, day_cycle_runtime, gi_runtime, sss_runtime, destruction_runtime,
            net_sim, localization, asset_references, audio_dynamics, health, command_palette,
            upscale_runtime, area_light_runtime, refraction_runtime,
            inventory, audio_filter, subtitle_track, fluid_runtime, ragdoll_runtime,
            audio_occlusion, waveform_synth, equipment, spawn_director,
            motion_match, formation, crafting, visual_regression, simplify, impostor_runtime,
            path_trace_runtime, build_profiles, montage, loot, status, progression,
            achievements, quests, dialogue, faction_reputation, shop, fog_of_war,
            noise_runtime, cooldowns, curve_evaluator, name_generator, hitstop, ducking,
            tweens, spatial, budget, scheduler, loadout, feedback, patrol, nodes, visibility,
            lag, ambient, surfaces, playlist, migration, settings_registry,
            skills, labels, bookmarks, blackboard, lock, station, emitter, replay_speed,
            erosion_runtime, ballistics, weather, weight, cover, damage, lightning,
            step: 1.0 / 60.0,
        })
    }

    pub fn describe(&self, binds_input: bool) -> Result<Value> { describe_game(&self.game, binds_input) }

    /// Authoring inspector status for the current engine frame.
    pub fn editor_status(&self) -> Value {
        let status = crate::editor_authoring::EditorStatusSnapshot::new(
            self.editor.revision(), 0, 0, self.editor.selection().len());
        json!({
            "schema": 1, "frames": self.frames, "nodes": self.scene.nodes().len(),
            "status": status.report(),
        })
    }

    /// Viewport camera report for a given screen size.
    pub fn editor_viewport(&self, width: usize, height: usize) -> Result<Value> {
        let _ = width.checked_mul(height).ok_or_else(||
            crate::error::KeystoneError::invalid("viewport dimensions overflow"))?;
        Ok(json!({
            "schema": 1, "width": width, "height": height,
            "viewport": self.editor.viewport.report(),
        }))
    }

    /// Projected transform gizmo handles for the selected nodes.
    pub fn editor_gizmo(&self, width: usize, height: usize) -> Result<Value> {
        Ok(json!({
            "schema": 1, "mode": self.editor.gizmo_mode.as_str(),
            "handles": self.editor.projected_gizmo(width, height)?
                .iter().map(|handle| handle.report()).collect::<Vec<_>>(),
        }))
    }

    fn lifecycle_state(&self) -> crate::runtime_lifecycle::EngineState {
        crate::runtime_lifecycle::EngineState {
            time: self.time, frames: self.frames, paused: self.paused,
        }
    }

    fn apply_lifecycle(&mut self, state: crate::runtime_lifecycle::EngineState) {
        self.time = state.time;
        self.frames = state.frames;
        self.paused = state.paused;
    }

    pub fn toggle_pause(&mut self) {
        use crate::runtime_lifecycle::{engine, EngineEvent};
        let decision = engine::transition(self.lifecycle_state(), EngineEvent::TogglePause, self.step);
        self.apply_lifecycle(decision.state);
    }

    /// Run a named UI action. Built-ins take precedence; game actions follow.
    pub fn apply_ui_action(&mut self, action: &str) -> bool {
        use crate::runtime_lifecycle::{engine, EngineEvent};
        match action {
            "pause" => { self.toggle_pause(); return true; }
            "resume" => {
                let decision = engine::transition(self.lifecycle_state(), EngineEvent::Resume, self.step);
                self.apply_lifecycle(decision.state);
                return true;
            }
            _ => {}
        }
        self.ui_actions.iter().any(|item| item.action == action)
    }

    /// Advance one fixed tick and return the sampled action.
    pub fn tick(&mut self, actions: Option<&ActionState>) -> Result<ActionState> {
        use crate::runtime_lifecycle::{engine, EngineEvent};
        let decision = engine::transition(self.lifecycle_state(), EngineEvent::Tick, self.step);
        if !decision.run_systems { return Ok(ActionState::default()); }
        let action = actions.cloned().unwrap_or_default();
        self.world.insert_resource(crate::ecs::SimulationStep(self.step));
        self.schedule.run(&mut self.world);
        self.sync_archetypes();
        let policy = crate::world_streaming::WorldStreamPolicy::new(8, 1_000_000);
        let _ = self.world_streamer.update(self.scene.camera.position, &policy);
        let _ = self.script_runtime.step();
        let _ = self.anim_runtime.step();
        let _ = self.retarget_runtime.step(self.step);
        let _ = self.behavior_runtime.step(self.step);
        let _ = self.ability_runtime.step(self.step);
        let _ = self.splat_runtime.step(self.step);
        let _ = self.ocean_runtime.step(self.step);
        let _ = self.fog_runtime.step(self.step);
        let _ = self.ssr_runtime.step(self.step);
        let _ = self.contact_shadow_runtime.step(self.step);
        let _ = self.reverb_runtime.step(self.step);
        self.game.update(self.step, &action)?;
        self.apply_lifecycle(decision.state);
        Ok(action)
    }

    /// Mirror ECS positions into the archetype chunk columns.
    pub fn sync_archetypes(&mut self) {
        let positions: Vec<[f64; 3]> = self.world.query::<crate::ecs::Position>()
            .into_iter().map(|(_, position)| [position.0.x, position.0.y, position.0.z]).collect();
        for (index, values) in positions.into_iter().enumerate() {
            let entity = crate::archetype_ecs::EntityId((index + 1) as u64);
            let _ = self.archetypes.set(entity, "position", &values);
        }
    }

    pub fn archetype_report(&self) -> serde_json::Value { self.archetypes.report() }

    pub fn world_stream_report(&self) -> serde_json::Value { self.world_streamer.report() }

    pub fn visual_script_report(&self) -> serde_json::Value { self.script_runtime.report() }

    pub fn anim_state_report(&self) -> serde_json::Value { self.anim_runtime.report() }

    pub fn hot_reload_report(&self) -> serde_json::Value { self.hot_reload.report() }

    pub fn hiz_report(&self) -> serde_json::Value { self.hiz_culler.report() }

    pub fn clipmap_report(&self) -> serde_json::Value { self.clipmap_settings.report() }

    pub fn character_report(&self) -> serde_json::Value { self.character_motor.report() }

    pub fn retarget_report(&self) -> serde_json::Value { self.retarget_runtime.report() }

    pub fn behavior_report(&self) -> serde_json::Value { self.behavior_runtime.report() }

    pub fn ability_report(&self) -> serde_json::Value { self.ability_runtime.report() }

    pub fn virtual_shadow_report(&self) -> serde_json::Value { self.virtual_shadow.report() }

    pub fn splat_report(&self) -> serde_json::Value { self.splat_runtime.report() }

    pub fn ocean_report(&self) -> serde_json::Value { self.ocean_runtime.report() }

    pub fn save_report(&self) -> serde_json::Value { self.save_store.report() }

    pub fn decal_report(&self) -> serde_json::Value { self.decal_runtime.report() }

    pub fn tag_report(&self) -> serde_json::Value { self.tag_registry.report() }

    pub fn fog_report(&self) -> serde_json::Value { self.fog_runtime.report() }

    pub fn event_report(&self) -> serde_json::Value { self.event_bus.report() }

    pub fn ssr_report(&self) -> serde_json::Value { self.ssr_runtime.report() }

    pub fn contact_shadow_report(&self) -> serde_json::Value { self.contact_shadow_runtime.report() }

    pub fn reverb_report(&self) -> serde_json::Value { self.reverb_runtime.report() }

    pub fn compression_report(&self) -> serde_json::Value { json!({"bits": self.compression.bits}) }

    pub fn atlas_report(&self) -> serde_json::Value { self.atlas.report() }

    pub fn mesh_cluster_report(&self) -> serde_json::Value { self.mesh_cluster_runtime.report() }

    pub fn force_field_report(&self) -> serde_json::Value { self.force_fields.report() }

    pub fn reflection_stream_report(&self) -> serde_json::Value { self.reflection_stream.report() }

    pub fn taa_report(&self) -> serde_json::Value { self.taa_runtime.report() }

    pub fn motion_vector_report(&self) -> serde_json::Value { self.motion_field.report() }

    pub fn dof_report(&self) -> serde_json::Value { self.dof_runtime.report() }

    pub fn ao_report(&self) -> serde_json::Value { self.ao_runtime.report() }

    pub fn blur_report(&self) -> serde_json::Value { self.blur_runtime.report() }

    pub fn atmosphere_report(&self) -> serde_json::Value { self.atmosphere_runtime.report() }

    pub fn tone_report(&self) -> serde_json::Value { self.tone_runtime.report() }

    pub fn chromatic_report(&self) -> serde_json::Value { self.chromatic_runtime.report() }

    pub fn grain_report(&self) -> serde_json::Value { self.grain_runtime.report() }

    pub fn wind_report(&self) -> serde_json::Value { self.wind_runtime.report() }

    pub fn scatter_report(&self) -> serde_json::Value { self.scatter_runtime.report() }

    pub fn cloud_report(&self) -> serde_json::Value { self.cloud_runtime.report() }

    pub fn cookie_report(&self) -> serde_json::Value { self.cookie_runtime.report() }

    pub fn irradiance_report(&self) -> serde_json::Value { self.irradiance_runtime.report() }

    pub fn grading_report(&self) -> serde_json::Value { self.grading_runtime.report() }

    pub fn smaa_report(&self) -> serde_json::Value { self.smaa_runtime.report() }

    pub fn shaft_report(&self) -> serde_json::Value { self.shaft_runtime.report() }

    pub fn planar_report(&self) -> serde_json::Value { self.planar_runtime.report() }

    pub fn auto_exposure_report(&self) -> serde_json::Value { self.auto_exposure_runtime.report() }

    pub fn cloth_report(&self) -> serde_json::Value { self.cloth_runtime.report() }

    pub fn day_cycle_report(&self) -> serde_json::Value { self.day_cycle_runtime.report() }

    pub fn gi_report(&self) -> serde_json::Value { self.gi_runtime.report() }

    pub fn sss_report(&self) -> serde_json::Value { self.sss_runtime.report() }

    pub fn destruction_report(&self) -> serde_json::Value { self.destruction_runtime.report() }

    pub fn net_sim_report(&self) -> serde_json::Value { self.net_sim.report() }

    pub fn localization_report(&self) -> serde_json::Value { self.localization.settings().report() }

    pub fn asset_references_report(&self) -> serde_json::Value { self.asset_references.settings().report() }

    pub fn audio_dynamics_report(&self) -> serde_json::Value { self.audio_dynamics.report() }

    pub fn health_report(&self) -> serde_json::Value { self.health.settings().report() }

    pub fn command_palette_report(&self) -> serde_json::Value { self.command_palette.settings().report() }

    pub fn upscale_report(&self) -> serde_json::Value { self.upscale_runtime.report() }

    pub fn area_light_report(&self) -> serde_json::Value { self.area_light_runtime.report() }

    pub fn refraction_report(&self) -> serde_json::Value { self.refraction_runtime.report() }

    pub fn inventory_report(&self) -> serde_json::Value { self.inventory.report() }

    pub fn audio_filter_report(&self) -> serde_json::Value { self.audio_filter.report() }

    pub fn subtitle_report(&self) -> serde_json::Value { self.subtitle_track.report() }

    pub fn fluid_report(&self) -> serde_json::Value {
        let mut report = self.fluid_runtime.report();
        report["particle_count"] = self.fluid_runtime.settings().report()["particle_count"].clone();
        report
    }

    pub fn ragdoll_report(&self) -> serde_json::Value { self.ragdoll_runtime.report() }

    pub fn audio_occlusion_report(&self) -> serde_json::Value {
        let mut report = self.audio_occlusion.report();
        report["max_occluders"] = self.audio_occlusion.settings().report()["max_occluders"].clone();
        report
    }

    pub fn waveform_report(&self) -> serde_json::Value { self.waveform_synth.report() }

    pub fn equipment_report(&self) -> serde_json::Value { self.equipment.report() }

    pub fn spawn_report(&self) -> serde_json::Value { self.spawn_director.report() }

    pub fn motion_match_report(&self) -> serde_json::Value { self.motion_match.report() }

    pub fn formation_report(&self) -> serde_json::Value {
        let mut report = self.formation.report();
        report["slot_capacity"] = self.formation.settings().report()["slot_capacity"].clone();
        report
    }

    pub fn crafting_report(&self) -> serde_json::Value {
        let mut report = self.crafting.report();
        report["queue_capacity"] = self.crafting.settings().report()["queue_capacity"].clone();
        report
    }

    pub fn visual_regression_report(&self) -> serde_json::Value { self.visual_regression.report() }

    pub fn simplify_report(&self) -> serde_json::Value { self.simplify.report() }

    pub fn impostor_report(&self) -> serde_json::Value { self.impostor_runtime.report() }

    pub fn path_trace_report(&self) -> serde_json::Value { self.path_trace_runtime.report() }

    pub fn loot_report(&self) -> serde_json::Value { self.loot.report() }

    pub fn status_report(&self) -> serde_json::Value {
        let mut report = self.status.report();
        report["max_definitions"] = self.status.settings().report()["max_definitions"].clone();
        report
    }

    pub fn progression_report(&self) -> serde_json::Value { self.progression.settings().report() }

    pub fn cover_report(&self) -> serde_json::Value {
        let mut report = self.cover.report();
        for (key, value) in self.cover.settings().report().as_object().unwrap().iter() {
            report[key.clone()] = value.clone();
        }
        report
    }

    pub fn damage_report(&self) -> serde_json::Value {
        let mut report = self.damage.report();
        for (key, value) in self.damage.settings().report().as_object().unwrap().iter() {
            report[key.clone()] = value.clone();
        }
        report
    }

    pub fn lightning_report(&self) -> serde_json::Value {
        let mut report = self.lightning.report();
        for (key, value) in self.lightning.settings().report().as_object().unwrap().iter() {
            report[key.clone()] = value.clone();
        }
        report
    }

    pub fn ballistics_report(&self) -> serde_json::Value {
        let mut report = self.ballistics.report();
        for (key, value) in self.ballistics.settings().report().as_object().unwrap().iter() {
            report[key.clone()] = value.clone();
        }
        report
    }

    pub fn weather_report(&self) -> serde_json::Value {
        let mut report = self.weather.report();
        for (key, value) in self.weather.settings().report().as_object().unwrap().iter() {
            report[key.clone()] = value.clone();
        }
        report
    }

    pub fn weight_report(&self) -> serde_json::Value {
        let mut report = self.weight.report();
        for (key, value) in self.weight.settings().report().as_object().unwrap().iter() {
            report[key.clone()] = value.clone();
        }
        report
    }

    pub fn emitter_report(&self) -> serde_json::Value { self.emitter.report() }

    pub fn replay_speed_report(&self) -> serde_json::Value {
        let mut report = self.replay_speed.report();
        for (key, value) in self.replay_speed.settings().report().as_object().unwrap().iter() {
            report[key.clone()] = value.clone();
        }
        report
    }

    pub fn erosion_report(&self) -> serde_json::Value {
        let mut report = self.erosion_runtime.report();
        let settings = self.erosion_runtime.settings().report();
        for key in ["width", "height", "iterations"] {
            report[key] = settings[key].clone();
        }
        report
    }

    pub fn blackboard_report(&self) -> serde_json::Value {
        let mut report = self.blackboard.report();
        for (key, value) in self.blackboard.settings().report().as_object().unwrap().iter() {
            report[key.clone()] = value.clone();
        }
        report
    }

    pub fn lock_report(&self) -> serde_json::Value {
        let mut report = self.lock.report();
        for (key, value) in self.lock.settings().report().as_object().unwrap().iter() {
            report[key.clone()] = value.clone();
        }
        report
    }

    pub fn station_report(&self) -> serde_json::Value {
        let mut report = self.station.report();
        for (key, value) in self.station.settings().report().as_object().unwrap().iter() {
            report[key.clone()] = value.clone();
        }
        report
    }

    pub fn skills_report(&self) -> serde_json::Value {
        let mut report = self.skills.report();
        report["max_nodes"] = self.skills.settings().report()["max_nodes"].clone();
        report
    }

    pub fn labels_report(&self) -> serde_json::Value { self.labels.settings().report() }

    pub fn bookmarks_report(&self) -> serde_json::Value { self.bookmarks.settings().report() }

    pub fn playlist_report(&self) -> serde_json::Value { self.playlist.settings().report() }

    pub fn migration_report(&self) -> serde_json::Value { self.migration.settings().report() }

    pub fn settings_report(&self) -> serde_json::Value { self.settings_registry.settings().report() }

    pub fn lag_report(&self) -> serde_json::Value { self.lag.settings().report() }

    pub fn ambient_report(&self) -> serde_json::Value {
        let mut report = self.ambient.report();
        report["max_zones"] = self.ambient.settings().report()["max_zones"].clone();
        report
    }

    pub fn surfaces_report(&self) -> serde_json::Value {
        let mut report = self.surfaces.report();
        report["max_regions"] = self.surfaces.settings().report()["max_regions"].clone();
        report
    }

    pub fn patrol_report(&self) -> serde_json::Value {
        let mut report = self.patrol.report();
        report["max_paths"] = self.patrol.settings().report()["max_paths"].clone();
        report
    }

    pub fn nodes_report(&self) -> serde_json::Value { self.nodes.settings().report() }

    pub fn visibility_report(&self) -> serde_json::Value { self.visibility.settings().report() }

    pub fn scheduler_report(&self) -> serde_json::Value { self.scheduler.settings().report() }

    pub fn loadout_report(&self) -> serde_json::Value { self.loadout.settings().report() }

    pub fn feedback_report(&self) -> serde_json::Value {
        let mut report = self.feedback.report();
        report["max_events"] = self.feedback.settings().report()["max_events"].clone();
        report
    }

    pub fn tween_report(&self) -> serde_json::Value { self.tweens.settings().report() }

    pub fn spatial_report(&self) -> serde_json::Value { self.spatial.settings().report() }

    pub fn budget_report(&self) -> serde_json::Value { self.budget.settings().report() }

    pub fn name_report(&self) -> serde_json::Value { self.name_generator.settings().report() }

    pub fn hitstop_report(&self) -> serde_json::Value { self.hitstop.settings().report() }

    pub fn ducking_report(&self) -> serde_json::Value {
        let mut report = self.ducking.report();
        report["threshold_db"] = self.ducking.settings().report()["threshold_db"].clone();
        report
    }

    pub fn noise_report(&self) -> serde_json::Value {
        let mut report = self.noise_runtime.report();
        report["width"] = self.noise_runtime.settings().report()["width"].clone();
        report
    }

    pub fn cooldown_report(&self) -> serde_json::Value { self.cooldowns.settings().report() }

    pub fn curve_report(&self) -> serde_json::Value { self.curve_evaluator.report() }

    pub fn faction_report(&self) -> serde_json::Value { self.faction_reputation.settings().report() }

    pub fn shop_report(&self) -> serde_json::Value { self.shop.report() }

    pub fn fog_of_war_report(&self) -> serde_json::Value { self.fog_of_war.settings().report() }

    pub fn achievements_report(&self) -> serde_json::Value { self.achievements.settings().report() }

    pub fn quest_report(&self) -> serde_json::Value { self.quests.settings().report() }

    pub fn dialogue_report(&self) -> serde_json::Value {
        let mut report = self.dialogue.report();
        report["max_nodes"] = self.dialogue.settings().report()["max_nodes"].clone();
        report
    }

    pub fn build_profiles_report(&self) -> serde_json::Value { self.build_profiles.settings().report() }

    pub fn montage_report(&self) -> serde_json::Value {
        let mut report = self.montage.report();
        report["max_sections"] = self.montage.settings().report()["max_sections"].clone();
        report
    }

    /// Physics step/contact counters from the fixed-step ECS system.
    pub fn physics_report(&self) -> serde_json::Value {
        self.world.resource::<crate::physics_world::PhysicsReport>()
            .map(|report| report.to_json())
            .unwrap_or_else(|| serde_json::json!({}))
    }

    /// Advance `count` fixed ticks, returning how many actually ran.
    pub fn run(&mut self, count: usize) -> Result<usize> {
        let mut ran = 0;
        for _ in 0..count {
            if self.paused { break; }
            self.tick(None)?;
            ran += 1;
        }
        Ok(ran)
    }

    /// Capture a PNG and JSON frame report for the current frame.
    ///
    /// Renders the authored scene (visible nodes with meshes) through the
    /// software rasterizer; an empty scene yields only the background clear.
    pub fn capture(&self, image_path: impl AsRef<Path>, report_path: impl AsRef<Path>) -> Result<Value> {
        self.capture_with_size(image_path, report_path, 64, 64)
    }

    /// Capture at an explicit resolution so higher-detail proof frames are possible.
    pub fn capture_with_size(
        &self, image_path: impl AsRef<Path>, report_path: impl AsRef<Path>,
        width: usize, height: usize,
    ) -> Result<Value> {
        let background = self.scene.background;
        let clear = [
            (background.x.clamp(0.0, 1.0) * 255.0).round() as u8,
            (background.y.clamp(0.0, 1.0) * 255.0).round() as u8,
            (background.z.clamp(0.0, 1.0) * 255.0).round() as u8,
        ];
        let mut frame = Framebuffer::new(width, height);
        frame.clear(clear);
        let view_projection = self.scene.camera.view_projection(width as f64 / height as f64)?;
        let lighting = Lighting {
            direction: self.scene.light.direction,
            intensity: if self.scene.light.intensity.is_finite() { self.scene.light.intensity } else { 1.0 },
            ambient: self.scene.ambient,
            point_lights: self.scene.point_lights.iter()
                .map(|light| (light.position, light.color, light.intensity, light.radius))
                .collect(),
        };
        let mut draws = Vec::new();
        collect_render_draws(
            &self.scene.root, crate::math3d::Mat4::identity(), &mut draws,
        )?;
        render_draws(
            &mut frame, &draws, &view_projection, self.scene.camera.position, &lighting,
        )?;

        let camera = crate::scene::Camera {
            position: self.scene.camera.position,
            target: self.scene.camera.position + self.scene.camera.forward(),
            up: crate::math3d::Vec3::UP,
            fov_y_degrees: self.scene.camera.fov_y,
            aspect: width as f64 / height as f64,
            near: self.scene.camera.near,
            far: self.scene.camera.far,
        };
        if self.scene.shadow.enabled && self.frame_graph.is_enabled("shadow") {
            let nodes = self.scene.nodes();
            if let Ok(map) = crate::shadow_map::ShadowMap::build(&nodes, self.scene.light, 10.0) {
                let _ = map.apply_to_frame(&mut frame, &camera, self.scene.shadow_ground_y);
            }
        }

        self.frame_graph.execute(&mut frame, &self.scene.post);
        if self.frame_graph.is_enabled("overlay") {
            let _ = self.debug_draw.draw(&mut frame, &camera);
        }

        let rgb = frame.as_rgb().to_vec();
        let mut pixels = Vec::with_capacity(width * height * 4);
        for channel in rgb.chunks_exact(3) {
            pixels.push(channel[0]);
            pixels.push(channel[1]);
            pixels.push(channel[2]);
            pixels.push(255);
        }
        png::save_rgb8(image_path.as_ref(), width as u32, height as u32, &rgb)?;
        let image_bytes = png::encode_rgb8(width as u32, height as u32, &rgb)?;
        let mut nodes = Vec::new();
        for node in self.scene.nodes() {
            nodes.push(json!({
                "id": node.id,
                "name": node.name,
                "parent": Value::Null,
                "visible": node.visible,
                "tags": node.tags.iter().collect::<Vec<_>>(),
                "layer": node.layer,
                "world": node.transform.matrix().map(|m| json!(m.flat())).unwrap_or(Value::Null),
                "triangles": node.mesh.as_ref().map(|m| m.triangle_count()).unwrap_or(0),
            }));
        }
        let report = json!({
            "schema": 1,
            "image": {
                "path": image_path.as_ref().to_string_lossy().replace('\\', "/"),
                "width": width, "height": height,
                "rgba_sha256": sha256(&pixels).iter().map(|b| format!("{b:02x}")).collect::<String>(),
                "png_sha256": sha256(&image_bytes).iter().map(|b| format!("{b:02x}")).collect::<String>(),
            },
            "stats": frame_stats(&pixels, width, height, background, true)?,
            "scene": {"node_count": nodes.len(), "nodes": nodes},
            "report_schema": report_schema()["version"],
        });
        write_json_atomic(report_path.as_ref(), &report, false)?;
        Ok(report)
    }

    /// Solve a named limb from the scene's current node positions.
    pub fn solve_limb_ik(&self, constraint: &crate::ik::LimbIkConstraint) -> Result<Value> {
        let mut pose = std::collections::BTreeMap::new();
        for name in [&constraint.root, &constraint.joint, &constraint.tip] {
            let node = self.scene.root.find_by_name(name)
                .ok_or_else(|| crate::error::KeystoneError::invalid(
                    format!("scene lacks IK node {name:?}")))?;
            pose.insert(name.clone(), node.transform.clone());
        }
        let solution = constraint.apply(&mut pose)?;
        let mut report = solution.report();
        report["root"] = json!(constraint.root);
        report["joint"] = json!(constraint.joint);
        report["tip"] = json!(constraint.tip);
        Ok(report)
    }

    pub fn snapshot(&self) -> Result<Value> { Ok(self.game.snapshot()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Scene;
    use std::fs;

    struct Demo {
        time: f64,
    }
    impl GameModule for Demo {
        fn name(&self) -> &str { "demo" }
        fn build_scene(&self) -> Result<Scene> { Ok(Scene::new("demo")) }
        fn update(&mut self, dt: f64, _actions: &ActionState) -> Result<()> { self.time += dt; Ok(()) }
        fn snapshot(&self) -> Value { json!({"time": (self.time * 1e6).round() / 1e6}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "demo".to_string() }
    }

    struct MenuDemo;
    impl GameModule for MenuDemo {
        fn name(&self) -> &str { "menu-demo" }
        fn build_scene(&self) -> Result<Scene> { Ok(Scene::new("menu-demo")) }
        fn update(&mut self, _dt: f64, _actions: &ActionState) -> Result<()> { Ok(()) }
        fn snapshot(&self) -> Value { json!({"time": 0.0}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "menu-demo".to_string() }
        fn ui_actions(&self) -> Vec<crate::plugin::UiAction> {
            vec![crate::plugin::UiAction::new("Restart", "restart").unwrap()]
        }
    }

    #[test]
    fn engine_dispatches_game_ui_actions() {
        let mut engine = Engine::new(MenuDemo, None).unwrap();
        assert_eq!(engine.ui_actions.len(), 1);
        assert!(engine.apply_ui_action("restart"));
        assert!(!engine.apply_ui_action("missing"));
        assert!(engine.apply_ui_action("pause"));
        assert!(engine.paused);
        assert!(engine.apply_ui_action("resume"));
        assert!(!engine.paused);
    }

    struct CubeGame;
    impl GameModule for CubeGame {
        fn name(&self) -> &str { "cube-game" }
        fn build_scene(&self) -> Result<Scene> {
            let mut scene = Scene::new("cube-scene");
            let mut cube = crate::scene::Node::new("cube")
                .with_id("cube-1").unwrap()
                .with_transform(crate::scene::Transform::default());
            cube.mesh = Some(crate::primitives::cube_default());
            scene.add(cube).unwrap();
            Ok(scene)
        }
        fn update(&mut self, _dt: f64, _actions: &ActionState) -> Result<()> { Ok(()) }
        fn snapshot(&self) -> Value { json!({"time": 0.0}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "cube-game".to_string() }
    }

    #[test]
    fn capture_respects_lighting_and_post_settings() {
        let base = std::env::temp_dir().join(format!("keystone_post_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let mut engine = Engine::new(CubeGame, None).unwrap();

        let plain = engine.capture_with_size(
            base.join("a.png"), base.join("a.json"), 64, 64).unwrap();
        engine.scene.light.intensity = 0.05;
        let dim = engine.capture_with_size(
            base.join("b.png"), base.join("b.json"), 64, 64).unwrap();
        assert_ne!(plain["image"]["png_sha256"], dim["image"]["png_sha256"],
                   "light intensity must change rendered pixels");

        engine.scene.light.intensity = 1.0;
        engine.scene.post.tone = "reinhard".to_string();
        engine.scene.post.exposure = 3.0;
        let graded = engine.capture_with_size(
            base.join("c.png"), base.join("c.json"), 64, 64).unwrap();
        assert_ne!(plain["image"]["png_sha256"], graded["image"]["png_sha256"],
                   "post exposure/tone must change rendered pixels");
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn capture_respects_frame_graph_passes() {
        let base = std::env::temp_dir().join(format!("keystone_framegraph_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let mut engine = Engine::new(CubeGame, None).unwrap();

        let with_bloom = engine.capture_with_size(
            base.join("a.png"), base.join("a.json"), 64, 64).unwrap();
        assert!(engine.frame_graph.set_enabled("bloom", false));
        let without_bloom = engine.capture_with_size(
            base.join("b.png"), base.join("b.json"), 64, 64).unwrap();
        assert_ne!(with_bloom["image"]["png_sha256"], without_bloom["image"]["png_sha256"],
                   "disabling the bloom pass must change the captured frame");
        assert_eq!(engine.frame_graph.report()["passes"].as_array().unwrap().len(), 10);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn capture_respects_shadow_pass() {
        let base = std::env::temp_dir().join(format!("keystone_shadow_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let mut engine = Engine::new(CubeGame, None).unwrap();

        let shadowed = engine.capture_with_size(
            base.join("a.png"), base.join("a.json"), 64, 64).unwrap();
        assert!(engine.frame_graph.set_enabled("shadow", false));
        let unshadowed = engine.capture_with_size(
            base.join("b.png"), base.join("b.json"), 64, 64).unwrap();
        assert_ne!(shadowed["image"]["png_sha256"], unshadowed["image"]["png_sha256"],
                   "disabling the shadow pass must change the captured frame");
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn capture_renders_the_wireframe_overlay() {
        let base = std::env::temp_dir().join(format!("keystone_debugdraw_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let mut engine = Engine::new(CubeGame, None).unwrap();

        let plain = engine.capture_with_size(
            base.join("a.png"), base.join("a.json"), 64, 64).unwrap();
        engine.debug_draw.aabb(
            crate::math3d::Vec3::new(-2.0, -2.0, -2.0),
            crate::math3d::Vec3::new(2.0, 2.0, 2.0),
            [255, 0, 0],
        );
        let overlaid = engine.capture_with_size(
            base.join("b.png"), base.join("b.json"), 64, 64).unwrap();
        assert_ne!(plain["image"]["png_sha256"], overlaid["image"]["png_sha256"],
                   "wireframe primitives must appear in the captured frame");
        assert_eq!(engine.debug_draw.report()["lines"], 12);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn engine_runs_ecs_systems_for_the_scene() {
        use crate::ecs::RenderQueue;

        let mut engine = Engine::new(CubeGame, None).unwrap();
        assert_eq!(engine.world.len(), 1, "the scene node is mirrored into the ECS world");
        assert_eq!(engine.schedule.names(), vec![
            "hierarchy", "behavior", "movement", "physics", "render-queue",
        ]);
        engine.run(1).unwrap();
        let queue = engine.world.resource::<RenderQueue>().unwrap();
        assert_eq!(queue.0.len(), 1, "RenderSystem must produce a draw command from the scene");
        let entity = engine.world.query::<crate::ecs::Renderable>()[0].0;
        assert!(engine.world.has::<crate::ecs::WorldTransform>(entity),
                "HierarchySystem must compute a world transform for the node");
    }

    #[test]
    fn capture_renders_authored_meshes() {
        let base = std::env::temp_dir().join(format!("keystone_capture_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let empty = Engine::new(Demo { time: 0.0 }, None).unwrap();
        let empty_report = empty.capture_with_size(
            base.join("empty.png"), base.join("empty.json"), 128, 128).unwrap();
        let cube = Engine::new(CubeGame, None).unwrap();
        let cube_report = cube.capture_with_size(
            base.join("cube.png"), base.join("cube.json"), 128, 128).unwrap();

        assert_ne!(empty_report["image"]["png_sha256"], cube_report["image"]["png_sha256"],
                   "a scene with a mesh must produce different pixels than an empty scene");

        // A cube in front of the default camera must paint non-background pixels.
        let png = fs::read(base.join("cube.png")).unwrap();
        assert!(png.len() > 100, "a rendered frame should not be a trivial solid image");
        let nodes = cube_report["scene"]["nodes"].as_array().unwrap();
        assert!(nodes.iter().any(|node| node["triangles"] == 12),
                "the authored cube must appear in the frame report: {:?}", nodes);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn engine_runs_and_captures() {
        let dir = std::env::temp_dir().join(format!("keystone_engine_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut engine = Engine::new(Demo { time: 0.0 }, None).unwrap();
        assert_eq!(engine.run(3).unwrap(), 3);
        assert_eq!(engine.snapshot().unwrap()["time"], 0.05);
        let report = engine.capture(dir.join("frame.png"), dir.join("frame.json")).unwrap();
        assert_eq!(report["image"]["width"], 64);
        assert!(report["stats"]["mean_luma"].as_f64().unwrap() > 0.0);
        assert!(engine.describe(false).is_ok());
        engine.toggle_pause();
        assert_eq!(engine.run(2).unwrap(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }
}
