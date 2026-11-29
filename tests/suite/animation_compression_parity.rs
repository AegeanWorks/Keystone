//! Deterministic animation compression contracts.

use keystone as k;
use k::animation_compression::{CompressedClip, QuantizedTrack};
use k::animation::{AnimationClip, Track};
use k::math3d::Vec3;

fn clip() -> AnimationClip {
    AnimationClip::new("walk",
        vec![("hips".to_string(), Track::vec(vec![0.0, 0.5, 1.0],
            vec![Vec3::ZERO, Vec3::new(0.5, 1.0, -0.5), Vec3::new(1.0, 0.0, 0.0)]).unwrap())],
        vec![], vec![], vec![]).unwrap()
}

#[test]
fn compressed_clips_serialize_and_replay() {
    let compressed = CompressedClip::from_clip(&clip(), 12).unwrap();
    let encoded = compressed.to_json();
    assert_eq!(CompressedClip::from_json(&encoded).unwrap(), compressed);
    assert_eq!(compressed.report()["tracks"], 1);
    let restored = compressed.decompress().unwrap();
    let replay = CompressedClip::from_json(&encoded).unwrap().decompress().unwrap();
    assert_eq!(restored.sample(0.25).unwrap(), replay.sample(0.25).unwrap());
    assert_eq!(restored.name, "walk");
}

#[test]
fn quantization_is_bounded() {
    let track = QuantizedTrack::from_vec(&[0.0, 0.5, 1.0], &[Vec3::ZERO, Vec3::ONE, Vec3::new(1.0, 0.5, -1.0)], 8).unwrap();
    assert_eq!(track.times.len(), 3);
    assert!(track.values.iter().all(|value| value.iter().all(|code| *code >= 0)));
    assert!(QuantizedTrack::from_vec(&[], &[], 8).is_err());
    assert!(QuantizedTrack::from_vec(&[0.0], &[Vec3::ONE], 0).is_err());
    assert!(k::animation_compression::CompressionSettings::new(0).is_err());
}

#[test]
fn engine_exposes_compression_settings() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.compression_report()["bits"], 12);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "compression-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("compression-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "compression-game".to_string() }
}
