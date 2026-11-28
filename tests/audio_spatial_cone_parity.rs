//! Directional spatial-audio cone contracts.

use keystone as k;
use k::audio::{sine, SAMPLE_RATE};
use k::audio_spatial::{cone_gain, spatial_mix, spatial_report, SoundSource};
use k::audio_spatial_stereo::{spatial_stereo_mix, spatial_stereo_report};
use k::math3d::Vec3;

fn source() -> SoundSource {
    SoundSource::new(
        Vec3::ZERO, sine(220.0, 0.01, SAMPLE_RATE).unwrap(),
        1.0, 1.0, 1.0, 10.0, "sfx",
    ).unwrap()
}

fn directional() -> SoundSource {
    source().with_cone(Vec3::new(1.0, 0.0, 0.0), 0.3, 0.8, 0.25).unwrap()
}

#[test]
fn cone_gain_interpolates_between_inner_and_outer_angles() {
    assert_eq!(cone_gain(Vec3::new(10.0, 0.0, 0.0), &source()).unwrap(), 1.0);
    assert_eq!(cone_gain(Vec3::new(10.0, 0.0, 0.0), &directional()).unwrap(), 1.0);
    assert_eq!(cone_gain(Vec3::new(-10.0, 0.0, 0.0), &directional()).unwrap(), 0.25);
    let edge = Vec3::new(10.0 * 0.5_f64.cos(), 10.0 * 0.5_f64.sin(), 0.0);
    let gain = cone_gain(edge, &directional()).unwrap();
    assert!(gain > 0.25 && gain < 1.0);
    assert_eq!(cone_gain(edge, &directional()).unwrap(), gain);
}

#[test]
fn cone_parameters_are_validated_before_mutation() {
    assert!(source().with_cone(Vec3::ZERO, 0.3, 0.8, 0.25).is_err());
    assert!(source().with_cone(Vec3::new(1.0, 0.0, 0.0), 0.9, 0.8, 0.25).is_err());
    assert!(source().with_cone(Vec3::new(1.0, 0.0, 0.0), 0.3, 4.0, 0.25).is_err());
    assert!(source().with_cone(Vec3::new(1.0, 0.0, 0.0), 0.3, 0.8, -0.1).is_err());
    let source = source();
    assert!(cone_gain(Vec3::new(f64::NAN, 0.0, 0.0), &directional()).is_err());
    assert_eq!(source.clip.name, "sine");
}

#[test]
fn cone_attenuates_mono_and_stereo_spatial_mixes() {
    let plain = spatial_mix(Vec3::new(5.0, 0.0, 0.0), &[source()], None, SAMPLE_RATE).unwrap();
    let away = spatial_mix(Vec3::new(-5.0, 0.0, 0.0), &[directional()], None, SAMPLE_RATE).unwrap();
    let peak = |clip: &k::audio::AudioClip| clip.samples.iter().map(|v| v.abs()).fold(0.0_f64, f64::max);
    assert!(peak(&plain) > peak(&away));

    let stereo = spatial_stereo_mix(Vec3::new(-5.0, 0.0, 0.0), &[directional()], None, SAMPLE_RATE).unwrap();
    let stereo_center = spatial_stereo_mix(Vec3::new(5.0, 0.0, 0.0), &[directional()], None, SAMPLE_RATE).unwrap();
    let peak_stereo = |clip: &k::audio_voice::StereoClip| clip.left.iter().chain(clip.right.iter())
        .map(|v| v.abs()).fold(0.0_f64, f64::max);
    assert!(peak_stereo(&stereo_center) > peak_stereo(&stereo));
}

#[test]
fn spatial_reports_expose_cone_gain() {
    let listener = Vec3::new(-10.0, 0.0, 0.0);
    let sources = [directional()];
    let report = spatial_report(listener, &sources).unwrap();
    assert_eq!(report["sources"][0]["cone_gain"], 0.25);
    let stereo = spatial_stereo_report(listener, &sources).unwrap();
    assert_eq!(stereo["sources"][0]["cone_gain"], 0.25);
}
