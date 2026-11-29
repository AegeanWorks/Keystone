//! Deterministic perceptual image-metric contracts.

use keystone as k;
use k::visual_regression::{ImageMetricSettings, VisualRegressionRuntime};

fn settings() -> ImageMetricSettings {
    ImageMetricSettings::new(8, 8, 255.0, 0.01, 0.03, 0.01, 30.0, 0.95, 120.0).unwrap()
}

fn golden() -> Vec<u8> { vec![128u8; 8 * 8 * 3] }

#[test]
fn settings_round_trip() {
    let settings = settings();
    assert_eq!(ImageMetricSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(ImageMetricSettings::new(
        0, 8, 255.0, 0.01, 0.03, 0.01, 30.0, 0.95, 120.0,
    ).is_err());
    let runtime = VisualRegressionRuntime::new(settings, &golden()).unwrap();
    assert_eq!(runtime.report()["width"], 8);
}

#[test]
fn visual_regression_replays() {
    let golden = golden();
    let mut first = VisualRegressionRuntime::new(settings(), &golden).unwrap();
    let mut replay = VisualRegressionRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(&golden).unwrap(), replay.step(&golden).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.metrics().mae, 0.0);
    assert_eq!(first.metrics().psnr, 120.0);
    assert_eq!(first.metrics().ssim, 1.0);
    assert!(first.metrics().pass);
}

#[test]
fn engine_exposes_visual_regression() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.visual_regression_report()["width"], 8);
}

#[test]
fn metrics_respond_to_perturbation() {
    let golden = golden();
    let mut runtime = VisualRegressionRuntime::new(settings(), &golden).unwrap();
    let identical = runtime.step(&golden).unwrap();

    let mut perturbed = golden.clone();
    perturbed[0] = 138;
    let bumped = runtime.step(&perturbed).unwrap();

    let inverted: Vec<u8> = golden.iter().map(|value| 255u8 - *value).collect();
    let flipped = runtime.step(&inverted).unwrap();

    let mae = |report: &serde_json::Value| report["mae"].as_f64().unwrap();
    let psnr = |report: &serde_json::Value| report["psnr"].as_f64().unwrap();
    assert!(mae(&bumped) > mae(&identical));
    assert!(psnr(&bumped) < psnr(&identical));
    assert!(mae(&flipped) > mae(&bumped));
    assert!(psnr(&flipped) < psnr(&bumped));
    assert!(flipped["ssim"].as_f64().unwrap() <= 1.0);

    let replay = VisualRegressionRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.to_json(), runtime.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "visual-regression-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("visual-regression-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "visual-regression-game".to_string() }
}
