//! Spatial audio stereo placement contracts.

use keystone as k;
use k::audio::{AudioClip, SAMPLE_RATE};
use k::audio_spatial::SoundSource;
use k::audio_spatial_stereo::{listener_pan, spatial_stereo_mix, spatial_stereo_report};
use k::math3d::Vec3;
use serde_json::json;
use std::collections::BTreeMap;

fn source(at: Vec3) -> SoundSource {
    SoundSource::new(
        at,
        AudioClip::new(vec![0.5; 64], SAMPLE_RATE, "tone").unwrap(),
        1.0, 1.0, 1.0, 10.0, "sfx",
    ).unwrap()
}

fn overrides() -> BTreeMap<String, f64> {
    BTreeMap::from([("master".to_string(), 1.0), ("sfx".to_string(), 1.0)])
}

#[test]
fn listener_pan_follows_horizontal_offset() {
    assert_eq!(listener_pan(Vec3::ZERO, &source(Vec3::new(5.0, 0.0, 0.0))).unwrap(), 0.5);
    assert_eq!(listener_pan(Vec3::ZERO, &source(Vec3::new(-5.0, 0.0, 0.0))).unwrap(), -0.5);
    assert_eq!(listener_pan(Vec3::ZERO, &source(Vec3::new(0.0, 0.0, 5.0))).unwrap(), 0.0);
    assert_eq!(listener_pan(Vec3::new(5.0, 0.0, 0.0), &source(Vec3::new(5.0, 0.0, 0.0))).unwrap(), 0.0);
    assert_eq!(listener_pan(Vec3::ZERO, &source(Vec3::new(500.0, 0.0, 0.0))).unwrap(), 1.0);
}

#[test]
fn spatial_stereo_mix_places_sources_and_is_deterministic() {
    let sources = vec![
        source(Vec3::new(5.0, 0.0, 0.0)),
        source(Vec3::new(-5.0, 0.0, 0.0)),
    ];
    let mixed = spatial_stereo_mix(Vec3::ZERO, &sources, Some(&overrides()), SAMPLE_RATE).unwrap();
    assert_eq!(mixed.left.len(), 64);
    assert_eq!(mixed.right.len(), 64);
    assert!(mixed.left[0] > mixed.right[0]);
    assert_eq!(mixed, spatial_stereo_mix(Vec3::ZERO, &sources, Some(&overrides()), SAMPLE_RATE).unwrap());
}

#[test]
fn out_of_range_sources_are_silent() {
    let sources = vec![source(Vec3::new(100.0, 0.0, 0.0))];
    let mixed = spatial_stereo_mix(Vec3::ZERO, &sources, Some(&overrides()), SAMPLE_RATE).unwrap();
    assert!(mixed.left.iter().all(|sample| *sample == 0.0));
    assert!(mixed.right.iter().all(|sample| *sample == 0.0));
    let report = spatial_stereo_report(Vec3::ZERO, &sources).unwrap();
    assert_eq!(report["audible"], 0);
    assert_eq!(report["silent"], 1);
}

#[test]
fn spatial_stereo_report_exposes_pan_and_rejects_bad_input() {
    let sources = vec![source(Vec3::new(5.0, 0.0, 0.0))];
    let report = spatial_stereo_report(Vec3::ZERO, &sources).unwrap();
    assert_eq!(report["schema"], 1);
    assert_eq!(report["sources"][0]["pan"], 0.5);
    assert_eq!(report["sources"][0]["attenuation"], json!(1.0 - 4.0 / 9.0));
    assert!(spatial_stereo_mix(Vec3::ZERO, &sources, Some(&overrides()), 0).is_err());
    let bad_pan = BTreeMap::from([("master".to_string(), -1.0)]);
    assert!(spatial_stereo_mix(Vec3::ZERO, &sources, Some(&bad_pan), SAMPLE_RATE).is_err());
}
