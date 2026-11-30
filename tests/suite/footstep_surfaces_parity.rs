//! Deterministic footstep surface classifier parity contracts.

use keystone as k;
use k::footstep_surfaces::{SurfaceKind, SurfaceRuntime, SurfaceRegion, SurfaceSettings};

fn region(id: u32, kind: SurfaceKind, min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> SurfaceRegion {
    SurfaceRegion { id, kind, min_x, min_y, max_x, max_y }
}

#[test]
fn settings_round_trip() {
    let settings = SurfaceSettings::new(16, 1.0).unwrap();
    assert_eq!(settings.report()["max_regions"], 16);
    assert_eq!(settings.report()["step_gain"], 1.0);
    assert_eq!(SurfaceSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(SurfaceSettings::new(0, 1.0).is_err());
    assert!(SurfaceSettings::new(16, -0.5).is_err());
    assert!(SurfaceSettings::new(16, f64::NAN).is_err());
    assert!(SurfaceSettings::new(16, f64::INFINITY).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = SurfaceRuntime::new(SurfaceSettings::new(16, 1.0).unwrap());
    let mut second = SurfaceRuntime::new(SurfaceSettings::new(16, 1.0).unwrap());
    for runtime in [&mut first, &mut second] {
        runtime.add_region(region(2, SurfaceKind::Wood, 0.0, 0.0, 4.0, 4.0)).unwrap();
        runtime.add_region(region(1, SurfaceKind::Stone, -2.0, -2.0, 1.0, 1.0)).unwrap();
        runtime.add_region(region(3, SurfaceKind::Metal, 4.0, 4.0, 8.0, 8.0)).unwrap();
        runtime.step_at(0.5, 0.5).unwrap();
        runtime.step_at(5.0, 5.0).unwrap();
        for _ in 0..3 {
            runtime.step(0.016).unwrap();
        }
    }
    assert_eq!(first.regions(), second.regions());
    assert_eq!(first.steps(), second.steps());
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_footstep_surfaces() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.surfaces_report()["max_regions"], 16);
    engine.tick(None).unwrap();
    assert_eq!(engine.surfaces_report()["max_regions"], 16);
}

#[test]
fn region_selection_and_multipliers_replay() {
    let mut runtime = SurfaceRuntime::new(SurfaceSettings::new(16, 2.0).unwrap());
    // Added out of order; regions() must be sorted by id.
    runtime.add_region(region(7, SurfaceKind::Grass, 0.0, 0.0, 10.0, 10.0)).unwrap();
    runtime.add_region(region(3, SurfaceKind::Water, -1.0, -1.0, 2.0, 2.0)).unwrap();
    runtime.add_region(region(5, SurfaceKind::Wood, 1.0, 1.0, 6.0, 6.0)).unwrap();
    assert_eq!(runtime.regions()[0].id, 3);
    assert!(runtime.add_region(region(3, SurfaceKind::Metal, 0.0, 0.0, 1.0, 1.0)).is_err());

    // Overlap resolves to the lowest id (3, water) at 2.0 * 0.8.
    let overlap = runtime.step_at(1.5, 1.5).unwrap();
    assert_eq!(overlap.kind, SurfaceKind::Water);
    assert_eq!(overlap.gain, 2.0 * 0.8);
    // Only region 7 matches (grass) at 2.0 * 0.6.
    let grass = runtime.step_at(8.0, 8.0).unwrap();
    assert_eq!(grass.kind, SurfaceKind::Grass);
    assert_eq!(grass.gain, 2.0 * 0.6);
    // Outside every region defaults to stone at 2.0 * 1.0.
    let outside = runtime.step_at(-50.0, -50.0).unwrap();
    assert_eq!(outside.kind, SurfaceKind::Stone);
    assert_eq!(outside.gain, 2.0);
    assert!(runtime.step_at(f64::NAN, 0.0).is_err());

    assert_eq!(SurfaceKind::Stone.as_str(), "stone");
    assert_eq!(SurfaceKind::from_str("metal").unwrap(), SurfaceKind::Metal);
    assert!(SurfaceKind::from_str("lava").is_err());
    runtime.step(0.016).unwrap();

    let replay = SurfaceRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.regions(), runtime.regions());
    assert_eq!(replay.steps(), runtime.steps());
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.settings(), runtime.settings());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "surfaces-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("surfaces-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "surfaces-game".to_string() }
}
