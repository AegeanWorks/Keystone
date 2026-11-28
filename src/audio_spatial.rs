//! Positional audio sources with linear distance attenuation.
//! Port of `keystone.audio_spatial`.

use crate::audio::{AudioClip, Mixer, MIN_PITCH};
use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Optional directional emitter cone measured from the source's forward axis.
#[derive(Debug, Clone, Copy)]
struct Cone {
    forward: Vec3,
    inner_cos: f64,
    outer_cos: f64,
    outer_gain: f64,
}

/// One positional mono source with a linear distance range.
#[derive(Debug, Clone)]
pub struct SoundSource {
    pub position: Vec3,
    pub clip: AudioClip,
    pub gain: f64,
    pub pitch: f64,
    pub min_distance: f64,
    pub max_distance: f64,
    pub bus: String,
    cone: Option<Cone>,
}

impl SoundSource {
    pub fn new(
        position: Vec3, clip: AudioClip, gain: f64, pitch: f64,
        min_distance: f64, max_distance: f64, bus: &str,
    ) -> Result<Self> {
        position.require_finite("sound position")?;
        if !gain.is_finite() || gain < 0.0 { return Err(KeystoneError::invalid("sound gain must be non-negative")); }
        if !pitch.is_finite() || pitch < MIN_PITCH { return Err(KeystoneError::invalid("sound pitch must be positive")); }
        if !min_distance.is_finite() || min_distance < 0.0 { return Err(KeystoneError::invalid("sound near distance must be non-negative")); }
        if !max_distance.is_finite() || max_distance <= min_distance { return Err(KeystoneError::invalid("sound far distance must exceed near distance")); }
        if bus.trim().is_empty() { return Err(KeystoneError::invalid("sound bus must be non-blank")); }
        Ok(Self { position, clip, gain, pitch, min_distance, max_distance, bus: bus.to_string(), cone: None })
    }

    /// Make the source directional with inner/outer half-angles in radians.
    pub fn with_cone(
        mut self,
        forward: Vec3,
        inner: f64,
        outer: f64,
        outer_gain: f64,
    ) -> Result<Self> {
        forward.require_finite("sound cone forward")?;
        if forward.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("sound cone forward must be non-zero"));
        }
        let valid_angle = |angle: f64| angle.is_finite() && (0.0..=std::f64::consts::PI).contains(&angle);
        if !valid_angle(inner) || !valid_angle(outer) || inner > outer {
            return Err(KeystoneError::invalid("sound cone angles must be ordered and within [0, PI]"));
        }
        if !outer_gain.is_finite() || !(0.0..=1.0).contains(&outer_gain) {
            return Err(KeystoneError::invalid("sound cone outer gain must be within [0, 1]"));
        }
        self.cone = Some(Cone {
            forward: forward.normalized(),
            inner_cos: inner.cos(),
            outer_cos: outer.cos(),
            outer_gain,
        });
        Ok(self)
    }
}

/// Linear attenuation: 1 inside the near radius, 0 at the far radius.
pub fn distance_gain(listener: Vec3, source: &SoundSource) -> Result<f64> {
    listener.require_finite("listener position")?;
    let distance = (source.position - listener).length();
    if distance <= source.min_distance { return Ok(1.0); }
    if distance >= source.max_distance { return Ok(0.0); }
    Ok(1.0 - (distance - source.min_distance) / (source.max_distance - source.min_distance))
}

/// Directional cone gain for a listener; sources without a cone return 1.0.
pub fn cone_gain(listener: Vec3, source: &SoundSource) -> Result<f64> {
    listener.require_finite("listener position")?;
    let Some(cone) = &source.cone else { return Ok(1.0); };
    let offset = source.position - listener;
    let toward_source = if offset.length_squared() < 1e-18 {
        return Ok(1.0);
    } else {
        offset.normalized()
    };
    let alignment = (-cone.forward.dot(toward_source)).clamp(-1.0, 1.0);
    if alignment >= cone.inner_cos {
        return Ok(1.0);
    }
    if alignment <= cone.outer_cos {
        return Ok(cone.outer_gain);
    }
    let span = cone.inner_cos - cone.outer_cos;
    let factor = if span <= 0.0 { 0.0 } else { (alignment - cone.outer_cos) / span };
    Ok(cone.outer_gain + (1.0 - cone.outer_gain) * factor)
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

/// Mix every source through distance attenuation and named buses.
pub fn spatial_mix(
    listener: Vec3, sources: &[SoundSource], bus_overrides: Option<&BTreeMap<String, f64>>,
    sample_rate: usize,
) -> Result<AudioClip> {
    listener.require_finite("listener position")?;
    if sample_rate == 0 { return Err(KeystoneError::invalid("spatial mix sample rate must be positive")); }
    let gains = bus_gains(bus_overrides)?;
    let mut mixer = Mixer::with_buses(sample_rate, gains);
    for source in sources {
        mixer.play(
            source.clip.clone(), &source.bus,
            source.gain * distance_gain(listener, source)? * cone_gain(listener, source)?,
            source.pitch,
        )?;
    }
    let mut mixed = mixer.render()?;
    mixed.name = "spatial-mix".to_string();
    Ok(mixed)
}

/// A JSON-safe per-source attenuation summary.
pub fn spatial_report(listener: Vec3, sources: &[SoundSource]) -> Result<Value> {
    listener.require_finite("listener position")?;
    let r = |value: f64| (value * 1e6).round() / 1e6;
    let mut entries = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        let attenuation = distance_gain(listener, source)?;
        let cone = cone_gain(listener, source)?;
        let gain = source.gain;
        entries.push(json!({
            "index": index,
            "distance": r((source.position - listener).length()),
            "attenuation": r(attenuation),
            "cone_gain": r(cone),
            "gain": gain,
            "effective_gain": r(gain * attenuation * cone),
            "bus": source.bus,
            "audible": attenuation > 0.0 && cone > 0.0 && gain > 0.0,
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

    fn source(at: f64) -> SoundSource {
        SoundSource::new(
            Vec3::new(at, 0.0, 0.0), sine(220.0, 0.01, SAMPLE_RATE).unwrap(),
            1.0, 1.0, 1.0, 10.0, "sfx",
        ).unwrap()
    }

    #[test]
    fn attenuates_by_distance() {
        assert_eq!(distance_gain(Vec3::ZERO, &source(0.5)).unwrap(), 1.0);
        assert_eq!(distance_gain(Vec3::ZERO, &source(20.0)).unwrap(), 0.0);
        assert!((distance_gain(Vec3::ZERO, &source(5.5)).unwrap() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn mixes_and_reports() {
        let sources = vec![source(0.0), source(20.0)];
        let mixed = spatial_mix(Vec3::ZERO, &sources, None, SAMPLE_RATE).unwrap();
        assert_eq!(mixed.name, "spatial-mix");
        assert_eq!(mixed.sample_rate, SAMPLE_RATE);
        let report = spatial_report(Vec3::ZERO, &sources).unwrap();
        assert_eq!(report["audible"], 1);
        assert_eq!(report["silent"], 1);
        assert_eq!(report["sources"][0]["attenuation"], 1.0);
    }
}
