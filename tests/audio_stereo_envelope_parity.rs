//! Deterministic stereo panning and ADSR envelope contracts.

use keystone::audio::{sine, AudioClip, SAMPLE_RATE};
use keystone::audio_voice::{
    apply_envelope, mix_stereo, pan_mono, stereo_report, AdsrEnvelope, StereoClip,
};
use serde_json::json;

fn constant(count: usize, value: f64) -> AudioClip {
    AudioClip::new(vec![value; count], 1000, "constant").unwrap()
}

#[test]
fn equal_power_pan_hard_limits_and_balances_center() {
    let clip = constant(32, 0.5);
    let left = pan_mono(&clip, -1.0).unwrap();
    assert_eq!(left.left, clip.samples);
    assert!(left.right.iter().all(|sample| sample.abs() < 1e-12));
    let right = pan_mono(&clip, 1.0).unwrap();
    assert_eq!(right.right, clip.samples);
    assert!(right.left.iter().all(|sample| sample.abs() < 1e-12));
    let center = pan_mono(&clip, 0.0).unwrap();
    assert_eq!(center.left, center.right);
    assert!((center.left[0] - 0.5 * 2.0_f64.sqrt() / 2.0).abs() < 1e-12);
    assert!(pan_mono(&clip, 1.1).is_err());
}

#[test]
fn adsr_envelope_shapes_discrete_ramps() {
    let clip = constant(100, 0.5);
    let envelope = AdsrEnvelope::new(0.01, 0.02, 0.5, 0.01).unwrap();
    let shaped = apply_envelope(&clip, &envelope).unwrap();
    assert_eq!(shaped.samples[0], 0.0);
    assert!((shaped.samples[9] - 0.45).abs() < 1e-12);
    assert!((shaped.samples[10] - 0.5).abs() < 1e-12);
    assert!((shaped.samples[30] - 0.25).abs() < 1e-12);
    assert!((shaped.samples[89] - 0.25).abs() < 1e-12);
    assert_eq!(shaped.samples[99], 0.0);
    assert!(AdsrEnvelope::new(0.2, 0.0, 0.5, 0.0).unwrap().validate(100, 1000).is_err());
    assert!(AdsrEnvelope::new(0.0, 0.0, 1.5, 0.0).is_err());
}

#[test]
fn stereo_mix_is_deterministic_and_validated() {
    let a = pan_mono(&sine(220.0, 0.01, SAMPLE_RATE).unwrap(), -0.5).unwrap();
    let b = pan_mono(&sine(330.0, 0.01, SAMPLE_RATE).unwrap(), 0.5).unwrap();
    let mixed = mix_stereo(&[(a.clone(), 0.5), (b.clone(), 0.25)]).unwrap();
    assert_eq!(mixed, mix_stereo(&[(a.clone(), 0.5), (b.clone(), 0.25)]).unwrap());
    assert_eq!(mixed.left.len(), a.left.len());
    assert!(mixed.samples_within_range());
    assert!(mix_stereo(&[(a.clone(), -1.0)]).is_err());
}

#[test]
fn stereo_clips_round_trip_through_json() {
    let clip = pan_mono(&constant(8, 0.25), 0.25).unwrap();
    let restored = StereoClip::from_json(&clip.to_json()).unwrap();
    assert_eq!(restored, clip);
    let report = stereo_report(&clip);
    assert_eq!(report["schema"], 1);
    assert_eq!(report["frames"], 8);
    assert!(StereoClip::new(vec![0.0; 4], vec![0.0; 3], 1000, "bad").is_err());
    assert!(StereoClip::from_json(&json!({"schema": 2})).is_err());
}
