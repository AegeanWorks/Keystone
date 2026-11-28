//! Stereo placement for positional audio sources.
//!
//! A source's horizontal offset from the listener is normalized by its far
//! distance and clamped to `[-1, 1]`, then fed through the equal-power pan law.
//! Distance attenuation and bus routing remain identical to `audio_spatial`.

use crate::audio_spatial::{cone_gain, distance_gain, SoundSource};
use crate::audio_voice::{mix_stereo, pan_mono, StereoClip};
use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Horizontal pan derived from a source's far distance.
pub fn listener_pan(listener: Vec3, source: &SoundSource) -> Result<f64> {
    listener.require_finite("listener position")?;
    Ok(((source.position.x - listener.x) / source.max_distance).clamp(-1.0, 1.0))
}

fn bus_gains(overrides: Option<&BTreeMap<String, f64>>) -> Result<BTreeMap<String, f64>> {
    let mut gains = BTreeMap::new();
    gains.insert("master".to_string(), 1.0);
    gains.insert("music".to_string(), 0.8);
    gains.insert("sfx".to_string(), 0.9);
    if let Some(overrides) = overrides {
        for (bus, gain) in overrides {
            if bus.trim().is_empty() || !gain.is_finite() || *gain < 0.0 {
                return Err(KeystoneError::invalid("bus gains must be named and non-negative"));
            }
            gains.insert(bus.clone(), *gain);
        }
    }
    Ok(gains)
}

/// Mix positional sources into a deterministic stereo clip.
pub fn spatial_stereo_mix(
    listener: Vec3,
    sources: &[SoundSource],
    bus_overrides: Option<&BTreeMap<String, f64>>,
    sample_rate: usize,
) -> Result<StereoClip> {
    listener.require_finite("listener position")?;
    if sample_rate == 0 {
        return Err(KeystoneError::invalid("spatial stereo sample rate must be positive"));
    }
    let gains = bus_gains(bus_overrides)?;
    let master = gains.get("master").copied().unwrap_or(1.0);
    let mut voices = Vec::with_capacity(sources.len());
    for source in sources {
        if source.clip.sample_rate != sample_rate {
            return Err(KeystoneError::invalid("source sample rate must match the spatial mix"));
        }
        let attenuation = distance_gain(listener, source)?;
        let bus_gain = if source.bus == "master" {
            master
        } else {
            gains.get(&source.bus).copied().unwrap_or(0.0) * master
        };
        let panned = pan_mono(&source.clip, listener_pan(listener, source)?)?;
        voices.push((panned, source.gain * attenuation * cone_gain(listener, source)? * bus_gain));
    }
    let mut mixed = mix_stereo(&voices)?;
    mixed.name = "spatial-stereo-mix".to_string();
    if mixed.sample_rate != sample_rate {
        mixed = StereoClip::new(mixed.left, mixed.right, sample_rate, &mixed.name)?;
    }
    Ok(mixed)
}

/// A JSON-safe per-source pan and attenuation summary.
pub fn spatial_stereo_report(listener: Vec3, sources: &[SoundSource]) -> Result<Value> {
    listener.require_finite("listener position")?;
    let rounded = |value: f64| (value * 1e6).round() / 1e6;
    let mut entries = Vec::with_capacity(sources.len());
    for (index, source) in sources.iter().enumerate() {
        let attenuation = distance_gain(listener, source)?;
        let cone = cone_gain(listener, source)?;
        let pan = listener_pan(listener, source)?;
        let audible = attenuation > 0.0 && cone > 0.0 && source.gain > 0.0;
        entries.push(json!({
            "index": index,
            "pan": rounded(pan),
            "attenuation": attenuation,
            "cone_gain": rounded(cone),
            "gain": source.gain,
            "effective_gain": rounded(source.gain * attenuation * cone),
            "bus": source.bus,
            "audible": audible,
        }));
    }
    let audible = entries.iter().filter(|entry| entry["audible"] == true).count();
    Ok(json!({
        "schema": 1,
        "listener": listener.as_array(),
        "sources": entries,
        "audible": audible,
        "silent": sources.len() - audible,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{sine, SAMPLE_RATE};

    #[test]
    fn report_and_mix_use_the_same_pan_rule() {
        let source = SoundSource::new(
            Vec3::new(5.0, 0.0, 0.0), sine(220.0, 0.01, SAMPLE_RATE).unwrap(),
            1.0, 1.0, 1.0, 10.0, "sfx",
        ).unwrap();
        assert_eq!(listener_pan(Vec3::ZERO, &source).unwrap(), 0.5);
        let report = spatial_stereo_report(Vec3::ZERO, &[source.clone()]).unwrap();
        assert_eq!(report["sources"][0]["pan"], 0.5);
        assert_eq!(spatial_stereo_mix(Vec3::ZERO, &[source], None, SAMPLE_RATE).unwrap().sample_rate, SAMPLE_RATE);
    }
}
