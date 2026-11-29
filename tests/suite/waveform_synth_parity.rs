//! Deterministic advanced waveform synthesis parity contracts.

use keystone as k;
use k::waveform_synth::{SynthRuntime, SynthSettings, WaveformKind};

fn settings(kind: WaveformKind) -> SynthSettings {
    SynthSettings::new(kind, 440.0, 22_050, 0.8, 64).unwrap()
}

#[test]
fn settings_round_trip() {
    let config = settings(WaveformKind::Sine);
    assert_eq!(SynthSettings::from_json(&config.to_json()).unwrap(), config);
    let runtime = SynthRuntime::new(config.clone()).unwrap();
    assert_eq!(runtime.report()["kind"], "sine");
    assert_eq!(config.report()["frequency"], 440.0);
    assert!(SynthSettings::new(WaveformKind::Sine, 0.0, 22_050, 1.0, 64).is_err());
    assert!(SynthSettings::new(WaveformKind::Sine, 11_025.0, 22_050, 1.0, 64).is_err());
}

#[test]
fn waveform_replays() {
    let mut first = SynthRuntime::new(settings(WaveformKind::Sine)).unwrap();
    let mut replay = SynthRuntime::new(settings(WaveformKind::Sine)).unwrap();
    for _ in 0..3 {
        assert_eq!(first.render(64).unwrap(), replay.render(64).unwrap());
    }
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report()["tick"], 3);
    assert!(first.phase().is_finite());
    let samples = first.render(64).unwrap();
    assert!(samples.iter().all(|v| v.is_finite() && (-1.0..=1.0).contains(v)));
    assert!(first.render(0).is_err());
}

#[test]
fn engine_exposes_waveform_synth() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.waveform_report()["kind"], "sine");
}

#[test]
fn waveforms_are_distinct() {
    let kinds = [
        WaveformKind::Sine,
        WaveformKind::Square,
        WaveformKind::Saw,
        WaveformKind::Triangle,
    ];
    let outputs: Vec<Vec<f64>> = kinds.iter().map(|kind| {
        SynthRuntime::new(settings(*kind)).unwrap().render(64).unwrap()
    }).collect();
    for (index, samples) in outputs.iter().enumerate() {
        assert!(samples.iter().all(|v| v.is_finite() && (-1.0..=1.0).contains(v)));
        for other in outputs.iter().skip(index + 1) {
            assert_ne!(samples, other);
        }
    }

    let mut wavetable = SynthRuntime::new(settings(WaveformKind::Wavetable)).unwrap();
    let table_samples = wavetable.render(64).unwrap();
    assert!(table_samples.iter().all(|v| v.is_finite() && (-1.0..=1.0).contains(v)));

    let mut replay = SynthRuntime::from_json(&wavetable.to_json()).unwrap();
    assert_eq!(replay.settings(), wavetable.settings());
    assert_eq!(replay.render(64).unwrap(), wavetable.render(64).unwrap());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "waveform-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("waveform-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "waveform-game".to_string() }
}
