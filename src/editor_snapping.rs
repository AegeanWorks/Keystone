//! Deterministic editor transform snapping policy.
//!
//! These pure helpers are shared by visual authoring tools and tests. They do
//! not mutate scenes or rendering state and add no wall-clock behavior.

use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use serde_json::{json, Value};

const MAX_STEP: f64 = 1_000_000.0;

/// Grid, angle and scale steps used by editor transform tools.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapSettings {
    pub translation_step: f64,
    pub rotation_step_degrees: f64,
    pub scale_step: f64,
}

/// Fully snapped editor transform in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnappedTransform {
    pub position: Vec3,
    pub euler_degrees: Vec3,
    pub scale: Vec3,
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self { translation_step: 0.25, rotation_step_degrees: 15.0, scale_step: 0.5 }
    }
}

impl SnapSettings {
    pub fn new(translation_step: f64, rotation_step_degrees: f64, scale_step: f64) -> Result<Self> {
        let settings = Self { translation_step, rotation_step_degrees, scale_step };
        settings.validate()?;
        Ok(settings)
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let fallback = Self::default();
        let settings = Self {
            translation_step: json_step(value, "translation_step", fallback.translation_step)?,
            rotation_step_degrees: json_step(
                value,
                "rotation_step_degrees",
                fallback.rotation_step_degrees,
            )?,
            scale_step: json_step(value, "scale_step", fallback.scale_step)?,
        };
        settings.validate()?;
        Ok(settings)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "translation_step": self.translation_step,
            "rotation_step_degrees": self.rotation_step_degrees,
            "scale_step": self.scale_step,
        })
    }

    pub fn snap_position(&self, position: Vec3) -> Result<Vec3> {
        position.require_finite("snap position")?;
        Ok(Vec3::new(
            snap_component(position.x, self.translation_step),
            snap_component(position.y, self.translation_step),
            snap_component(position.z, self.translation_step),
        ))
    }

    pub fn snap_euler_degrees(&self, euler_degrees: Vec3) -> Result<Vec3> {
        euler_degrees.require_finite("snap euler angles")?;
        Ok(Vec3::new(
            wrap_degrees(snap_component(euler_degrees.x, self.rotation_step_degrees)),
            wrap_degrees(snap_component(euler_degrees.y, self.rotation_step_degrees)),
            wrap_degrees(snap_component(euler_degrees.z, self.rotation_step_degrees)),
        ))
    }

    pub fn snap_scale(&self, scale: Vec3) -> Result<Vec3> {
        scale.require_finite("snap scale")?;
        Ok(Vec3::new(
            snap_component(scale.x, self.scale_step),
            snap_component(scale.y, self.scale_step),
            snap_component(scale.z, self.scale_step),
        ))
    }

    pub fn snap_quaternion(&self, rotation: Quat) -> Result<Quat> {
        rotation.require_finite("snap rotation")?;
        let w = rotation.w.clamp(-1.0, 1.0);
        let sine = (1.0 - w * w).max(0.0).sqrt();
        let angle_degrees = 2.0 * w.acos().to_degrees();
        let snapped = wrap_degrees(snap_component(angle_degrees, self.rotation_step_degrees));
        if snapped == 0.0 {
            return Ok(Quat::IDENTITY);
        }
        let axis = if sine < 1e-9 {
            Vec3::UP
        } else {
            Vec3::new(rotation.x / sine, rotation.y / sine, rotation.z / sine).normalized()
        };
        Ok(Quat::from_axis_angle(axis, snapped.to_radians())?)
    }

    pub fn snap_transform(
        &self,
        position: Vec3,
        euler_degrees: Vec3,
        scale: Vec3,
    ) -> Result<SnappedTransform> {
        Ok(SnappedTransform {
            position: self.snap_position(position)?,
            euler_degrees: self.snap_euler_degrees(euler_degrees)?,
            scale: self.snap_scale(scale)?,
        })
    }

    fn validate(&self) -> Result<()> {
        for (name, step) in [
            ("translation step", self.translation_step),
            ("rotation step", self.rotation_step_degrees),
            ("scale step", self.scale_step),
        ] {
            if !step.is_finite() || step <= 0.0 || step > MAX_STEP {
                return Err(KeystoneError::invalid(format!("{name} must be finite and positive")));
            }
        }
        Ok(())
    }
}

fn json_step(value: &Value, key: &str, fallback: f64) -> Result<f64> {
    match value.get(key) {
        None => Ok(fallback),
        Some(Value::Number(number)) => number.as_f64()
            .filter(|step| step.is_finite())
            .ok_or_else(|| KeystoneError::invalid(format!("{key} must be a finite number"))),
        Some(_) => Err(KeystoneError::invalid(format!("{key} must be a number"))),
    }
}

fn snap_component(value: f64, step: f64) -> f64 {
    let snapped = (value / step).round() * step;
    if snapped == 0.0 { 0.0 } else { snapped }
}

fn wrap_degrees(value: f64) -> f64 {
    let mut wrapped = value % 360.0;
    if wrapped < 0.0 {
        wrapped += 360.0;
    }
    if wrapped >= 360.0 {
        wrapped -= 360.0;
    }
    if wrapped == 0.0 { 0.0 } else { wrapped }
}
