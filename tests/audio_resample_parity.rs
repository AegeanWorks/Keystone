//! Deterministic audio resampling contracts.

use keystone as k;
use k::audio::{AudioClip, SAMPLE_RATE};
use k::audio_voice::{resample, resample_mix};

fn ramp(rate: usize) -> AudioClip {
    AudioClip::new((0..rate).map(|index| index as f64 / rate as f64).collect(), rate, "ramp").unwrap()
}

#[test]
fn upsample_preserves_duration_and_endpoints() {
    let source = ramp(8);
    let up = resample(&source, 16).unwrap();
    assert_eq!(up.samples.len(), 16);
    assert_eq!(up.sample_rate, 16);
    assert_eq!(up.samples[0], 0.0);
    assert!((up.samples[15] - source.samples[7]).abs() < 1e-12);
    assert_eq!(up, resample(&source, 16).unwrap());
}

#[test]
fn downsample_preserves_duration_and_endpoints() {
    let source = ramp(16);
    let down = resample(&source, 8).unwrap();
    assert_eq!(down.samples.len(), 8);
    assert_eq!(down.samples[0], 0.0);
    assert!((down.samples[7] - source.samples[15]).abs() < 1e-12);
}

#[test]
fn cross_rate_mix_is_deterministic_and_validated() {
    let low = ramp(8);
    let high = ramp(16);
    let mixed = resample_mix(&[(low.clone(), 0.5), (high.clone(), 0.25)]).unwrap();
    assert_eq!(mixed.sample_rate, 8);
    assert_eq!(mixed.samples.len(), 8);
    assert_eq!(mixed, resample_mix(&[(low, 0.5), (high, 0.25)]).unwrap());
    assert!(resample(&AudioClip::silence(), 0).is_err());
    assert!(resample_mix(&[(ramp(8), -1.0)]).is_err());
    assert!(resample_mix(&[]).unwrap().samples.is_empty());
}

#[test]
fn resample_preserves_constant_and_named_rate() {
    let constant = AudioClip::new(vec![0.25; 10], 10, "hold").unwrap();
    let converted = resample(&constant, SAMPLE_RATE).unwrap();
    assert!(converted.samples.iter().all(|sample| (*sample - 0.25).abs() < 1e-12));
    assert_eq!(converted.sample_rate, SAMPLE_RATE);
    assert_eq!(converted.name, "hold-resampled");
}
