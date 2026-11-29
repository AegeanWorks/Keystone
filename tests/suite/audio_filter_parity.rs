//! Deterministic biquad audio filter parity contracts.

use keystone as k;
use k::audio_filter::{FilterKind, FilterRuntime, FilterSettings};

fn settings() -> FilterSettings {
    FilterSettings::new(FilterKind::LowPass, 8000.0, 0.7071, 22050).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(FilterSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["kind"], "lowpass");
    assert_eq!(s.report()["cutoff"], 8000.0);
    assert_eq!(s.report()["sample_rate"], 22050);
    assert_eq!(FilterKind::from_str("bandpass").unwrap(), FilterKind::BandPass);
    assert_eq!(FilterKind::HighPass.as_str(), "highpass");
    assert!(FilterSettings::new(FilterKind::LowPass, 11025.0, 0.7071, 22050).is_err());
    assert!(FilterSettings::new(FilterKind::LowPass, 8000.0, 0.0, 22050).is_err());
}

#[test]
fn filter_replays() {
    let mut first = FilterRuntime::new(settings()).unwrap();
    let mut replay = FilterRuntime::new(settings()).unwrap();
    let input: Vec<f64> = (0..64).map(|i| (i as f64 * 0.1).sin() * 0.5).collect();
    let mut outputs = Vec::new();
    for _ in 0..3 {
        let a = first.process(&input).unwrap();
        let b = replay.process(&input).unwrap();
        assert_eq!(a, b);
        outputs = a;
    }
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report()["tick"], 3);
    assert!(outputs.iter().all(|v| v.is_finite() && (-1.0..=1.0).contains(v)));
    assert!(first.process(&[f64::NAN]).is_err());
}

#[test]
fn engine_exposes_audio_filter() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.audio_filter_report()["kind"], "lowpass");
}

#[test]
fn chunked_equals_whole_and_highpass_attenuates() {
    let lp = FilterSettings::new(FilterKind::LowPass, 2000.0, 0.7071, 22050).unwrap();
    let hp = FilterSettings::new(FilterKind::HighPass, 2000.0, 0.7071, 22050).unwrap();
    let rate = 22050.0;
    let input: Vec<f64> = (0..2048)
        .map(|i| (2.0 * std::f64::consts::PI * 50.0 * (i as f64) / rate).sin() * 0.9)
        .collect();

    let mut whole = FilterRuntime::new(lp.clone()).unwrap();
    let whole_output = whole.process(&input).unwrap();
    let mut chunked = FilterRuntime::new(lp).unwrap();
    let mut chunk_output = Vec::new();
    for chunk in input.chunks(16) {
        chunk_output.extend(chunked.process(chunk).unwrap());
    }
    assert_eq!(chunk_output, whole_output);
    assert_eq!(chunked.frames(), 2048);

    let mut highpass = FilterRuntime::new(hp).unwrap();
    let high_output = highpass.process(&input).unwrap();
    let rms = |values: &[f64]| {
        let tail = &values[values.len() / 2..];
        (tail.iter().map(|v| v * v).sum::<f64>() / tail.len() as f64).sqrt()
    };
    assert!(rms(&high_output) < rms(&whole_output));

    let snapshot = whole.to_json();
    let mut restored = FilterRuntime::from_json(&snapshot).unwrap();
    assert_eq!(restored.to_json(), snapshot);
    let tail = &input[input.len() / 2..];
    assert_eq!(restored.process(tail).unwrap(), whole.process(tail).unwrap());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "audio-filter-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("audio-filter-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "audio-filter-game".to_string() }
}
