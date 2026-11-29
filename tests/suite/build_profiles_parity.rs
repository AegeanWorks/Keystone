//! Parity tests for deterministic named build profiles and import presets.

use keystone as k;
use k::build_profiles::{BuildProfile, ImportPreset, ProfileRuntime, ProfileSettings};

fn settings() -> ProfileSettings {
    ProfileSettings::new(8, 8).unwrap()
}

fn profile(name: &str, optimization: u8, target: &str) -> BuildProfile {
    BuildProfile {
        name: name.to_string(),
        optimization,
        debug_info: false,
        target: target.to_string(),
    }
}

fn preset(name: &str, max_texture_size: usize, compression: &str, generate_mips: bool) -> ImportPreset {
    ImportPreset {
        name: name.to_string(),
        max_texture_size,
        compression: compression.to_string(),
        generate_mips,
    }
}

#[test]
fn settings_serialize_and_validate() {
    let original = ProfileSettings::new(8, 8).unwrap();
    let decoded = ProfileSettings::from_json(&original.to_json()).unwrap();
    assert_eq!(decoded, original);
    assert_eq!(decoded.report()["max_profiles"], 8);
    assert_eq!(decoded.report()["max_presets"], 8);
    assert!(ProfileSettings::new(0, 8).is_err());
    assert!(ProfileSettings::new(8, 0).is_err());
}

#[test]
fn build_profiles_replays() {
    let mut first = ProfileRuntime::new(settings());
    let mut replay = ProfileRuntime::new(settings());
    for runtime in [&mut first, &mut replay] {
        runtime.add_profile(profile("release", 3, "win64")).unwrap();
        runtime.add_preset(preset("mobile", 1024, "etc1", true)).unwrap();
        runtime.select("release", "mobile").unwrap();
    }
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.active_profile(), Some("release"));
    assert_eq!(first.active_preset(), Some("mobile"));
    assert!(first.step(f64::NAN).is_err());
    assert!(first.step(0.0).is_err());
}

#[test]
fn engine_exposes_build_profiles() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.build_profiles_report()["max_profiles"], 8);
}

#[test]
fn registry_is_canonical_and_replayable() {
    let mut left = ProfileRuntime::new(settings());
    left.add_profile(profile("release", 3, "win64")).unwrap();
    left.add_preset(preset("mobile", 1024, "etc1", true)).unwrap();
    let before = left.to_json();
    assert!(left.add_profile(profile("release", 2, "linux")).is_err());
    assert!(left.add_preset(preset("mobile", 2048, "astc", false)).is_err());
    assert_eq!(left.to_json(), before, "a rejected registration must not mutate state");

    let mut reversed = ProfileRuntime::new(settings());
    reversed.add_preset(preset("mobile", 1024, "etc1", true)).unwrap();
    reversed.add_profile(profile("release", 3, "win64")).unwrap();
    assert_eq!(reversed.to_json(), left.to_json(), "registry order must be canonical");

    assert!(left.select("release", "missing").is_err());
    assert!(left.select("missing", "mobile").is_err());
    left.select("release", "mobile").unwrap();

    let replay = ProfileRuntime::from_json(&left.to_json()).unwrap();
    assert_eq!(replay.to_json(), left.to_json());
    assert_eq!(replay.active_profile(), Some("release"));
    assert_eq!(replay.active_preset(), Some("mobile"));
    assert_eq!(replay.report(), left.report());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "profiles-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("profiles-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "profiles-game".to_string() }
}
