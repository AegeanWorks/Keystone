//! Deterministic visual-editor authoring core: viewport camera, gizmo
//! projection and status snapshots shared by editor state, web routes and engine.

use crate::error::{KeystoneError, Result};
use crate::math3d::{Mat4, Vec3};
use crate::scene::Transform;
use serde_json::{json, Value};

/// Orbit camera used by the authoring viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportCamera {
    pub target: Vec3,
    pub distance: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub fov_y_degrees: f64,
}

impl Default for ViewportCamera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO, distance: 6.0, yaw: 0.0, pitch: 0.0,
            fov_y_degrees: 60.0,
        }
    }
}

impl ViewportCamera {
    pub fn new(
        target: Vec3, distance: f64, yaw: f64, pitch: f64, fov_y_degrees: f64,
    ) -> Result<Self> {
        target.require_finite("viewport target")?;
        if !distance.is_finite() || distance <= 0.0 {
            return Err(KeystoneError::invalid("viewport distance must be positive and finite"));
        }
        if !fov_y_degrees.is_finite() || fov_y_degrees <= 0.0 || fov_y_degrees >= 180.0 {
            return Err(KeystoneError::invalid("viewport field of view must be between 0 and 180"));
        }
        if !yaw.is_finite() || !pitch.is_finite() || pitch.abs() > std::f64::consts::FRAC_PI_2 {
            return Err(KeystoneError::invalid("viewport angles must be finite with clamped pitch"));
        }
        Ok(Self { target, distance, yaw, pitch, fov_y_degrees })
    }

    pub fn position(&self) -> Vec3 {
        let horizontal = self.distance * self.pitch.cos();
        self.target + Vec3::new(
            horizontal * self.yaw.sin(), self.distance * self.pitch.sin(),
            horizontal * self.yaw.cos(),
        )
    }

    pub fn view_projection(&self, aspect: f64) -> Result<Mat4> {
        if !aspect.is_finite() || aspect <= 0.0 {
            return Err(KeystoneError::invalid("viewport aspect must be positive"));
        }
        let view = Mat4::look_at(self.position(), self.target, Vec3::UP)?;
        let projection = Mat4::perspective(self.fov_y_degrees, aspect, 0.1, 1000.0)?;
        Ok(projection * view)
    }

    /// World point to top-down screen pixels.
    pub fn project(&self, point: Vec3, width: usize, height: usize) -> Result<[f64; 2]> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("viewport dimensions must be positive"));
        }
        let ndc = self.view_projection(width as f64 / height as f64)?.project_point(point)?;
        let round = |value: f64| (value * 1e6).round() / 1e6;
        Ok([
            round((ndc.x + 1.0) * 0.5 * width as f64),
            round((1.0 - ndc.y) * 0.5 * height as f64),
        ])
    }

    /// Screen pixel to a deterministic world-space view ray.
    pub fn screen_ray(
        &self, x: f64, y: f64, width: usize, height: usize,
    ) -> Result<(Vec3, Vec3)> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("viewport dimensions must be positive"));
        }
        let ndc_x = 2.0 * x / width as f64 - 1.0;
        let ndc_y = 1.0 - 2.0 * y / height as f64;
        let eye = self.position();
        let forward = (self.target - eye).normalized();
        let right = forward.cross(Vec3::UP).normalized();
        let up = right.cross(forward).normalized();
        let tangent = (self.fov_y_degrees.to_radians() * 0.5).tan();
        let aspect = width as f64 / height as f64;
        let direction = (
            forward + right * (ndc_x * tangent * aspect) + up * (ndc_y * tangent)
        ).normalized();
        Ok((eye, direction))
    }

    pub fn report(&self) -> Value {
        let round = |value: f64| (value * 1e6).round() / 1e6;
        json!({
            "target": self.target.as_array(), "distance": self.distance,
            "yaw": round(self.yaw), "pitch": round(self.pitch),
            "fov_y_degrees": self.fov_y_degrees,
            "position": self.position().as_array(),
        })
    }
}

/// Editable transform mode for the viewport gizmo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoMode {
    Translate,
    Rotate,
    Scale,
}

impl GizmoMode {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Translate => "translate", Self::Rotate => "rotate", Self::Scale => "scale" }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "translate" => Ok(Self::Translate),
            "rotate" => Ok(Self::Rotate),
            "scale" => Ok(Self::Scale),
            other => Err(KeystoneError::invalid(format!("unknown gizmo mode: {other}"))),
        }
    }
}

/// One projected axis of a transform gizmo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GizmoHandle {
    pub axis: usize,
    pub kind: &'static str,
    pub from: [f64; 2],
    pub to: [f64; 2],
}

impl GizmoHandle {
    pub fn report(&self) -> Value {
        json!({"axis": self.axis, "kind": self.kind, "from": self.from, "to": self.to})
    }
}

/// Project the three local axes of a transform into screen space.
pub fn gizmo_handles(
    viewport: &ViewportCamera, mode: GizmoMode, transform: &Transform,
    width: usize, height: usize,
) -> Result<Vec<GizmoHandle>> {
    let origin = transform.position;
    let mut handles = Vec::with_capacity(3);
    for axis in 0..3 {
        let unit = match axis { 0 => Vec3::RIGHT, 1 => Vec3::UP, _ => Vec3::FORWARD };
        let tip = transform.rotation.rotate(unit * 0.5)? + origin;
        handles.push(GizmoHandle {
            axis, kind: mode.as_str(),
            from: viewport.project(origin, width, height)?,
            to: viewport.project(tip, width, height)?,
        });
    }
    Ok(handles)
}

/// Immutable inspector/viewport status projection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EditorStatusSnapshot {
    pub revision: u64,
    pub undo_depth: usize,
    pub redo_depth: usize,
    pub selection: usize,
}

impl EditorStatusSnapshot {
    pub fn new(revision: u64, undo_depth: usize, redo_depth: usize, selection: usize) -> Self {
        Self { revision, undo_depth, redo_depth, selection }
    }

    pub fn report(&self) -> Value {
        json!({
            "revision": self.revision, "undo_depth": self.undo_depth,
            "redo_depth": self.redo_depth, "selection": self.selection,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gizmo_mode_round_trips_through_strings() {
        for mode in [GizmoMode::Translate, GizmoMode::Rotate, GizmoMode::Scale] {
            assert_eq!(GizmoMode::from_str(mode.as_str()).unwrap(), mode);
        }
        assert!(GizmoMode::from_str("bogus").is_err());
    }

    #[test]
    fn status_report_is_stable() {
        let status = EditorStatusSnapshot::new(1, 2, 3, 4);
        assert_eq!(status.report(), status.report());
    }
}
