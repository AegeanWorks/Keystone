//! Deterministic view-binned impostor LOD selection (CPU-only).
//!
//! Selection is a pure function of the camera and the reported candidate
//! radii: screen-space size picks mesh / impostor / culled levels, the azimuth
//! around the camera is quantised into view bins, and hysteresis keeps a level
//! from thrashing near the switch threshold. No GPU or asset-format changes.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

const SCHEMA: u32 = 1;
const EPS: f64 = 1e-9;

/// Validated configuration for impostor selection.
#[derive(Debug, Clone, PartialEq)]
pub struct ImpostorSettings {
    pub bins: usize,
    pub screen_height: usize,
    pub fov_y_degrees: f64,
    pub switch_pixels: f64,
    pub min_pixels: f64,
    pub hysteresis: f64,
    pub max_candidates: usize,
}

impl ImpostorSettings {
    pub fn new(
        bins: usize, screen_height: usize, fov_y_degrees: f64,
        switch_pixels: f64, min_pixels: f64, hysteresis: f64,
        max_candidates: usize,
    ) -> Result<Self> {
        if !(4..=32).contains(&bins) {
            return Err(KeystoneError::invalid("impostor bins must be in 4..=32"));
        }
        if screen_height == 0 {
            return Err(KeystoneError::invalid("impostor screen height must be positive"));
        }
        if !fov_y_degrees.is_finite() || !(1.0..=170.0).contains(&fov_y_degrees) {
            return Err(KeystoneError::invalid("impostor vertical FOV must be finite and in 1..=170"));
        }
        if !switch_pixels.is_finite() || !min_pixels.is_finite() || switch_pixels <= min_pixels {
            return Err(KeystoneError::invalid("switch pixels must be finite and greater than min pixels"));
        }
        if min_pixels < 0.0 {
            return Err(KeystoneError::invalid("impostor min pixels must be non-negative"));
        }
        if !hysteresis.is_finite() || !(0.0..=0.25).contains(&hysteresis) {
            return Err(KeystoneError::invalid("impostor hysteresis must be in 0..=0.25"));
        }
        if max_candidates == 0 {
            return Err(KeystoneError::invalid("impostor candidate capacity must be positive"));
        }
        Ok(Self { bins, screen_height, fov_y_degrees, switch_pixels, min_pixels, hysteresis, max_candidates })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "bins": self.bins,
            "screen_height": self.screen_height,
            "fov_y_degrees": self.fov_y_degrees,
            "switch_pixels": self.switch_pixels,
            "min_pixels": self.min_pixels,
            "hysteresis": self.hysteresis,
            "max_candidates": self.max_candidates,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            usize_field(value, "bins")?,
            usize_field(value, "screen_height")?,
            f64_field(value, "fov_y_degrees")?,
            f64_field(value, "switch_pixels")?,
            f64_field(value, "min_pixels")?,
            f64_field(value, "hysteresis")?,
            usize_field(value, "max_candidates")?,
        )
    }

    /// Public subset of the settings shown in reports.
    pub fn report(&self) -> Value {
        json!({
            "bins": self.bins,
            "screen_height": self.screen_height,
            "switch_pixels": self.switch_pixels,
        })
    }
}

/// One object that can be drawn as a mesh, an impostor, or be culled.
#[derive(Debug, Clone, PartialEq)]
pub struct ImpostorCandidate {
    pub id: String,
    pub position: [f64; 3],
    pub radius: f64,
}

impl ImpostorCandidate {
    pub fn new(id: &str, position: [f64; 3], radius: f64) -> Result<Self> {
        let candidate = Self { id: id.to_string(), position, radius };
        candidate.validate()?;
        Ok(candidate)
    }

    fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty() {
            return Err(KeystoneError::invalid("impostor candidate id must be non-blank"));
        }
        for axis in self.position {
            if !axis.is_finite() {
                return Err(KeystoneError::invalid("impostor candidate position must be finite"));
            }
        }
        if !self.radius.is_finite() || self.radius <= 0.0 {
            return Err(KeystoneError::invalid("impostor candidate radius must be positive and finite"));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "position": self.position, "radius": self.radius})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let candidate = Self {
            id: value.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            position: array3(value, "position")?,
            radius: f64_field(value, "radius")?,
        };
        candidate.validate()?;
        Ok(candidate)
    }
}

/// Selected level for one candidate in the current frame.
/// Level 0 is mesh, 1 is impostor and 2 is culled; bin is 0..bins.
#[derive(Debug, Clone, PartialEq)]
pub struct ImpostorView {
    pub id: String,
    pub level: u8,
    pub bin: u8,
    pub pixels: f64,
}

impl ImpostorView {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "level": self.level, "bin": self.bin, "pixels": self.pixels})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let view = Self {
            id: value.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            level: usize_field(value, "level")? as u8,
            bin: usize_field(value, "bin")? as u8,
            pixels: f64_field(value, "pixels")?,
        };
        if view.id.trim().is_empty() || view.level > 2 || !view.pixels.is_finite() {
            return Err(KeystoneError::invalid("invalid impostor view"));
        }
        Ok(view)
    }
}

/// Deterministic, replayable selection state.
pub struct ImpostorRuntime {
    settings: ImpostorSettings,
    candidates: BTreeMap<String, ImpostorCandidate>,
    views: Vec<ImpostorView>,
    camera: [f64; 3],
    tick: u64,
}

impl ImpostorRuntime {
    pub fn new(settings: ImpostorSettings) -> Self {
        Self { settings, candidates: BTreeMap::new(), views: Vec::new(), camera: [0.0; 3], tick: 0 }
    }

    pub fn settings(&self) -> &ImpostorSettings { &self.settings }
    pub fn candidates(&self) -> &BTreeMap<String, ImpostorCandidate> { &self.candidates }
    pub fn views(&self) -> &[ImpostorView] { &self.views }

    pub fn add_candidate(&mut self, candidate: ImpostorCandidate) -> Result<()> {
        candidate.validate()?;
        if self.candidates.contains_key(&candidate.id) {
            return Err(KeystoneError::invalid("duplicate impostor candidate id"));
        }
        if self.candidates.len() >= self.settings.max_candidates {
            return Err(KeystoneError::state("impostor candidate capacity exceeded"));
        }
        self.candidates.insert(candidate.id.clone(), candidate);
        Ok(())
    }

    /// Select levels for one frame and return the report for that frame.
    pub fn step(&mut self, camera: [f64; 3]) -> Result<Value> {
        for axis in camera {
            if !axis.is_finite() {
                return Err(KeystoneError::invalid("impostor camera must be finite"));
            }
        }

        let previous: BTreeMap<String, u8> = self.views.iter()
            .map(|view| (view.id.clone(), view.level.min(2)))
            .collect();
        self.views.clear();

        let fov_radians = self.settings.fov_y_degrees.to_radians();
        let focal = self.settings.screen_height as f64 / (2.0 * (fov_radians / 2.0).tan());
        let bins = self.settings.bins as f64;

        for (id, candidate) in &self.candidates {
            // Direction from the object to the camera: +Z maps to bins/2 and
            // -Z maps to bin 0.
            let dx = camera[0] - candidate.position[0];
            let dy = camera[1] - candidate.position[1];
            let dz = camera[2] - candidate.position[2];
            let distance = (dx * dx + dy * dy + dz * dz).sqrt();
            let pixels = 2.0 * candidate.radius * focal / distance.max(EPS);

            let azimuth = dx.atan2(dz);
            let bin = (((azimuth + PI).rem_euclid(TAU)) / TAU * bins).floor() as usize % self.settings.bins;

            let prior = previous.get(id).copied().unwrap_or(0);
            let level = if pixels < self.settings.min_pixels {
                2
            } else if prior == 2 {
                // Re-entering after a cull starts from the mesh level.
                0
            } else if prior == 0 && pixels <= self.settings.switch_pixels * (1.0 - self.settings.hysteresis) {
                1
            } else if prior == 1 && pixels >= self.settings.switch_pixels * (1.0 + self.settings.hysteresis) {
                0
            } else {
                prior
            };

            self.views.push(ImpostorView {
                id: id.clone(), level, bin: bin as u8, pixels,
            });
        }

        self.camera = camera;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        let meshes = self.views.iter().filter(|view| view.level == 0).count();
        let impostors = self.views.iter().filter(|view| view.level == 1).count();
        let culled = self.views.iter().filter(|view| view.level == 2).count();
        json!({
            "schema": SCHEMA,
            "tick": self.tick,
            "candidates": self.candidates.len(),
            "meshes": meshes,
            "impostors": impostors,
            "culled": culled,
            "bins": self.settings.bins,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA,
            "settings": self.settings.to_json(),
            "candidates": self.candidates.values().map(|candidate| candidate.to_json()).collect::<Vec<_>>(),
            "views": self.views.iter().map(|view| view.to_json()).collect::<Vec<_>>(),
            "camera": self.camera,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64).unwrap_or(0);
        if schema != SCHEMA as u64 {
            return Err(KeystoneError::invalid("unsupported impostor runtime schema"));
        }
        let settings = ImpostorSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("impostor settings are required"))?,
        )?;
        let mut runtime = Self::new(settings);

        let candidates = value.get("candidates").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("impostor candidate list is required"))?;
        for entry in candidates {
            runtime.add_candidate(ImpostorCandidate::from_json(entry)?)?;
        }

        let views = value.get("views").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("impostor view list is required"))?;
        runtime.views = views.iter().map(ImpostorView::from_json).collect::<Result<Vec<_>>>()?;
        runtime.camera = array3(value, "camera")?;
        runtime.tick = usize_field(value, "tick")? as u64;
        Ok(runtime)
    }

    /// Camera-facing quad corners, counter-clockwise as seen from the camera.
    pub fn billboard_corners(
        center: [f64; 3], camera: [f64; 3], up: [f64; 3], half_size: f64,
    ) -> Result<[[f64; 3]; 4]> {
        for point in [center, camera, up] {
            for axis in point {
                if !axis.is_finite() {
                    return Err(KeystoneError::invalid("billboard inputs must be finite"));
                }
            }
        }
        if !half_size.is_finite() || half_size <= 0.0 {
            return Err(KeystoneError::invalid("billboard half size must be positive and finite"));
        }
        let forward = normalize(sub(camera, center), "camera-center vector")?;
        let right = normalize(cross(forward, up), "billboard right vector")?;
        let cam_up = cross(right, forward);
        for axis in cam_up {
            if !axis.is_finite() {
                return Err(KeystoneError::invalid("billboard up vector is degenerate"));
            }
        }

        let corner = |sign_right: f64, sign_up: f64| -> [f64; 3] {
            [
                center[0] + half_size * (sign_right * right[0] + sign_up * cam_up[0]),
                center[1] + half_size * (sign_right * right[1] + sign_up * cam_up[1]),
                center[2] + half_size * (sign_right * right[2] + sign_up * cam_up[2]),
            ]
        };
        Ok([
            corner(1.0, -1.0),
            corner(-1.0, -1.0),
            corner(-1.0, 1.0),
            corner(1.0, 1.0),
        ])
    }
}

fn usize_field(value: &Value, key: &str) -> Result<usize> {
    value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("{} must be an unsigned integer", key)))
        .map(|number| number as usize)
}

fn f64_field(value: &Value, key: &str) -> Result<f64> {
    value.get(key).and_then(Value::as_f64)
        .ok_or_else(|| KeystoneError::invalid(format!("{} must be numeric", key)))
}

fn array3(value: &Value, key: &str) -> Result<[f64; 3]> {
    let array = value.get(key).and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid(format!("{} must be a three-axis array", key)))?;
    if array.len() != 3 {
        return Err(KeystoneError::invalid(format!("{} needs three axes", key)));
    }
    let mut out = [0.0; 3];
    for index in 0..3 {
        out[index] = array[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid(format!("{} axes must be numeric", key)))?;
        if !out[index].is_finite() {
            return Err(KeystoneError::invalid(format!("{} axes must be finite", key)));
        }
    }
    Ok(out)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(vector: [f64; 3], label: &str) -> Result<[f64; 3]> {
    let length = dot(vector, vector).sqrt();
    if !length.is_finite() || length <= EPS {
        return Err(KeystoneError::invalid(format!("{} must be non-degenerate", label)));
    }
    Ok([vector[0] / length, vector[1] / length, vector[2] / length])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> ImpostorSettings {
        ImpostorSettings::new(8, 48, 60.0, 96.0, 2.0, 0.1, 16).unwrap()
    }

    #[test]
    fn settings_reject_invalid_bins() {
        assert!(ImpostorSettings::new(3, 48, 60.0, 96.0, 2.0, 0.1, 16).is_err());
        assert!(ImpostorSettings::new(33, 48, 60.0, 96.0, 2.0, 0.1, 16).is_err());
        assert!(ImpostorSettings::new(8, 48, 60.0, 96.0, 2.0, 0.1, 16).is_ok());
        let config = settings();
        assert_eq!(config.to_json()["bins"], 8);
        assert_eq!(ImpostorSettings::from_json(&config.to_json()).unwrap(), config);
        assert!(ImpostorSettings::new(8, 0, 60.0, 96.0, 2.0, 0.1, 16).is_err());
        assert!(ImpostorSettings::new(8, 48, 0.0, 96.0, 2.0, 0.1, 16).is_err());
        assert!(ImpostorSettings::new(8, 48, 60.0, 2.0, 2.0, 0.1, 16).is_err());
        assert!(ImpostorSettings::new(8, 48, 60.0, 96.0, -1.0, 0.1, 16).is_err());
        assert!(ImpostorSettings::new(8, 48, 60.0, 96.0, 2.0, 0.3, 16).is_err());
        assert!(ImpostorSettings::new(8, 48, 60.0, 96.0, 2.0, 0.1, 0).is_err());
    }

    #[test]
    fn billboard_corners_face_camera() {
        let center = [0.0, 0.0, 0.0];
        let camera = [0.0, 0.0, 5.0];
        let corners = ImpostorRuntime::billboard_corners(center, camera, [0.0, 1.0, 0.0], 0.5).unwrap();
        assert_eq!(corners.len(), 4);
        for corner in corners {
            for axis in corner {
                assert!(axis.is_finite());
            }
            assert!(dot(sub(corner, center), [0.0, 0.0, 1.0]).abs() < 1e-9);
        }
        let normal = cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]));
        assert!(dot(normal, sub(camera, center)) > 0.0, "quad must face the camera");
        assert!(ImpostorRuntime::billboard_corners(center, center, [0.0, 1.0, 0.0], 0.5).is_err());
        assert!(ImpostorRuntime::billboard_corners(center, camera, [0.0, 0.0, 1.0], 0.5).is_err());
    }
}
