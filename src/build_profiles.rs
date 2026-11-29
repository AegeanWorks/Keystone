//! Deterministic named build profiles and import presets.
//!
//! Pure CPU state: a bounded registry of build profiles and import presets,
//! one active selection for each, and a fixed-step tick. Two runtimes fed the
//! same registrations and selections always report and serialize identically.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// A named, reproducible build configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildProfile {
    pub name: String,
    pub optimization: u8,
    pub debug_info: bool,
    pub target: String,
}

impl BuildProfile {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "optimization": self.optimization,
            "debug_info": self.debug_info,
            "target": self.target,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("profile name is required"))?
            .to_string();
        let optimization = value.get("optimization").and_then(Value::as_u64)
            .and_then(|level| u8::try_from(level).ok())
            .ok_or_else(|| KeystoneError::invalid("profile optimization must be a byte"))?;
        let debug_info = value.get("debug_info").and_then(Value::as_bool).unwrap_or(false);
        let target = value.get("target").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("profile target is required"))?
            .to_string();
        Ok(Self { name, optimization, debug_info, target })
    }
}

/// A named, reproducible asset import configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportPreset {
    pub name: String,
    pub max_texture_size: usize,
    pub compression: String,
    pub generate_mips: bool,
}

impl ImportPreset {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "max_texture_size": self.max_texture_size,
            "compression": self.compression,
            "generate_mips": self.generate_mips,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("preset name is required"))?
            .to_string();
        let max_texture_size = value.get("max_texture_size").and_then(Value::as_u64)
            .and_then(|size| usize::try_from(size).ok())
            .ok_or_else(|| KeystoneError::invalid("preset max_texture_size must be an integer"))?;
        let compression = value.get("compression").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("preset compression is required"))?
            .to_string();
        let generate_mips = value.get("generate_mips").and_then(Value::as_bool).unwrap_or(false);
        Ok(Self { name, max_texture_size, compression, generate_mips })
    }
}

/// Validated capacity bounds for a profile runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileSettings {
    pub max_profiles: usize,
    pub max_presets: usize,
}

impl ProfileSettings {
    pub fn new(max_profiles: usize, max_presets: usize) -> Result<Self> {
        if max_profiles == 0 || max_presets == 0 {
            return Err(KeystoneError::invalid("profile and preset capacities must be positive"));
        }
        Ok(Self { max_profiles, max_presets })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_profiles": self.max_profiles,
            "max_presets": self.max_presets,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_profiles = value.get("max_profiles").and_then(Value::as_u64)
            .and_then(|limit| usize::try_from(limit).ok())
            .unwrap_or(0);
        let max_presets = value.get("max_presets").and_then(Value::as_u64)
            .and_then(|limit| usize::try_from(limit).ok())
            .unwrap_or(0);
        Self::new(max_profiles, max_presets)
    }

    pub fn report(&self) -> Value {
        json!({
            "max_profiles": self.max_profiles,
            "max_presets": self.max_presets,
        })
    }
}

/// Fixed-step owner of the profile/preset registry and active selections.
pub struct ProfileRuntime {
    settings: ProfileSettings,
    profiles: BTreeMap<String, BuildProfile>,
    presets: BTreeMap<String, ImportPreset>,
    active_profile: Option<String>,
    active_preset: Option<String>,
    tick: u64,
}

impl ProfileRuntime {
    pub fn new(settings: ProfileSettings) -> Self {
        Self {
            settings,
            profiles: BTreeMap::new(),
            presets: BTreeMap::new(),
            active_profile: None,
            active_preset: None,
            tick: 0,
        }
    }

    pub fn settings(&self) -> &ProfileSettings { &self.settings }
    pub fn profiles(&self) -> &BTreeMap<String, BuildProfile> { &self.profiles }
    pub fn presets(&self) -> &BTreeMap<String, ImportPreset> { &self.presets }
    pub fn active_profile(&self) -> Option<&str> { self.active_profile.as_deref() }
    pub fn active_preset(&self) -> Option<&str> { self.active_preset.as_deref() }

    /// Register a build profile. Rejects malformed, duplicate or over-capacity entries.
    pub fn add_profile(&mut self, profile: BuildProfile) -> Result<()> {
        if profile.name.trim().is_empty() {
            return Err(KeystoneError::invalid("profile name must be non-blank"));
        }
        if profile.optimization > 3 {
            return Err(KeystoneError::invalid("profile optimization must be at most 3"));
        }
        if profile.target.trim().is_empty() {
            return Err(KeystoneError::invalid("profile target must be non-blank"));
        }
        if self.profiles.contains_key(&profile.name) {
            return Err(KeystoneError::invalid(format!(
                "duplicate build profile: {}", profile.name
            )));
        }
        if self.profiles.len() >= self.settings.max_profiles {
            return Err(KeystoneError::invalid("build profile capacity exceeded"));
        }
        self.profiles.insert(profile.name.clone(), profile);
        Ok(())
    }

    /// Register an import preset. Rejects malformed, duplicate or over-capacity entries.
    pub fn add_preset(&mut self, preset: ImportPreset) -> Result<()> {
        if preset.name.trim().is_empty() {
            return Err(KeystoneError::invalid("preset name must be non-blank"));
        }
        if preset.max_texture_size == 0 {
            return Err(KeystoneError::invalid("preset max_texture_size must be positive"));
        }
        if preset.compression.trim().is_empty() {
            return Err(KeystoneError::invalid("preset compression must be non-blank"));
        }
        if self.presets.contains_key(&preset.name) {
            return Err(KeystoneError::invalid(format!(
                "duplicate import preset: {}", preset.name
            )));
        }
        if self.presets.len() >= self.settings.max_presets {
            return Err(KeystoneError::invalid("import preset capacity exceeded"));
        }
        self.presets.insert(preset.name.clone(), preset);
        Ok(())
    }

    /// Activate a registered profile and preset together.
    pub fn select(&mut self, profile: &str, preset: &str) -> Result<()> {
        if !self.profiles.contains_key(profile) {
            return Err(KeystoneError::invalid(format!("unknown build profile: {profile}")));
        }
        if !self.presets.contains_key(preset) {
            return Err(KeystoneError::invalid(format!("unknown import preset: {preset}")));
        }
        self.active_profile = Some(profile.to_string());
        self.active_preset = Some(preset.to_string());
        Ok(())
    }

    /// Advance one deterministic tick.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("profile step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "profiles": self.profiles.len(),
            "presets": self.presets.len(),
            "active_profile": self.active_profile,
            "active_preset": self.active_preset,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "profiles": self.profiles.values().map(BuildProfile::to_json).collect::<Vec<_>>(),
            "presets": self.presets.values().map(ImportPreset::to_json).collect::<Vec<_>>(),
            "active_profile": self.active_profile,
            "active_preset": self.active_preset,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64).unwrap_or(0);
        if schema != 1 {
            return Err(KeystoneError::invalid("build profile schema must be 1"));
        }
        let settings = ProfileSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("settings are required"))?
        )?;
        let mut runtime = Self::new(settings);
        if let Some(items) = value.get("profiles").and_then(Value::as_array) {
            for item in items {
                runtime.add_profile(BuildProfile::from_json(item)?)?;
            }
        }
        if let Some(items) = value.get("presets").and_then(Value::as_array) {
            for item in items {
                runtime.add_preset(ImportPreset::from_json(item)?)?;
            }
        }
        runtime.active_profile = value.get("active_profile").and_then(Value::as_str)
            .map(str::to_string);
        runtime.active_preset = value.get("active_preset").and_then(Value::as_str)
            .map(str::to_string);
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(ProfileSettings::new(0, 8).is_err());
        assert!(ProfileSettings::new(8, 0).is_err());
        let settings = ProfileSettings::new(8, 8).unwrap();
        assert_eq!(ProfileSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_profiles"], 8);
        assert_eq!(settings.report()["max_presets"], 8);
    }

    #[test]
    fn select_requires_registered_names() {
        let mut runtime = ProfileRuntime::new(ProfileSettings::new(8, 8).unwrap());
        runtime.add_profile(BuildProfile {
            name: "release".to_string(), optimization: 3,
            debug_info: false, target: "win64".to_string(),
        }).unwrap();
        runtime.add_preset(ImportPreset {
            name: "mobile".to_string(), max_texture_size: 1024,
            compression: "etc1".to_string(), generate_mips: true,
        }).unwrap();
        assert!(runtime.select("unknown", "mobile").is_err());
        assert!(runtime.select("release", "unknown").is_err());
        assert_eq!(runtime.active_profile(), None);
        assert_eq!(runtime.active_preset(), None);
        runtime.select("release", "mobile").unwrap();
        assert_eq!(runtime.active_profile(), Some("release"));
        assert_eq!(runtime.active_preset(), Some("mobile"));
    }
}
