//! Deterministic gizmo widget geometry and screen-space picking for the
//! windowed editor surface.

use crate::editor_authoring::GizmoHandle;
use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// One screen-space vertex of a gizmo quad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GizmoVertex {
    pub x: f64,
    pub y: f64,
    pub color: [u8; 3],
}

/// Indexed gizmo overlay mesh in top-down screen pixels.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GizmoMesh {
    pub vertices: Vec<GizmoVertex>,
    pub indices: Vec<u32>,
}

impl GizmoMesh {
    pub fn report(&self) -> Value {
        json!({"vertices": self.vertices.len(), "indices": self.indices.len()})
    }
}

fn axis_color(axis: usize) -> [u8; 3] {
    match axis { 0 => [255, 80, 80], 1 => [80, 255, 80], _ => [80, 80, 255] }
}

/// Expand each projected axis segment into a constant-width coloured quad.
pub fn build_gizmo_mesh(
    handles: &[GizmoHandle], width: usize, height: usize,
) -> Result<GizmoMesh> {
    if width == 0 || height == 0 {
        return Err(KeystoneError::invalid("gizmo viewport dimensions must be positive"));
    }
    let mut mesh = GizmoMesh::default();
    let half_width = 2.0f64;
    for handle in handles {
        let (ax, ay) = (handle.from[0], handle.from[1]);
        let (bx, by) = (handle.to[0], handle.to[1]);
        let dx = bx - ax;
        let dy = by - ay;
        let length = (dx * dx + dy * dy).sqrt();
        let (px, py) = if length < 1e-9 { (half_width, 0.0) }
            else { (-dy / length * half_width, dx / length * half_width) };
        let base = mesh.vertices.len() as u32;
        let color = axis_color(handle.axis);
        mesh.vertices.extend_from_slice(&[
            GizmoVertex { x: ax + px, y: ay + py, color },
            GizmoVertex { x: ax - px, y: ay - py, color },
            GizmoVertex { x: bx + px, y: by + py, color },
            GizmoVertex { x: bx - px, y: by - py, color },
        ]);
        mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
    }
    Ok(mesh)
}

fn segment_distance(
    x: f64, y: f64, ax: f64, ay: f64, bx: f64, by: f64,
) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let squared = dx * dx + dy * dy;
    let factor = if squared < 1e-12 { 0.0 } else {
        (((x - ax) * dx + (y - ay) * dy) / squared).clamp(0.0, 1.0)
    };
    let nearest_x = ax + factor * dx;
    let nearest_y = ay + factor * dy;
    ((x - nearest_x).powi(2) + (y - nearest_y).powi(2)).sqrt()
}

/// Nearest projected axis within a pixel radius; ties resolve to lower axes.
pub fn pick_gizmo(
    handles: &[GizmoHandle], x: f64, y: f64, radius: f64,
) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for handle in handles {
        let distance = segment_distance(
            x, y, handle.from[0], handle.from[1], handle.to[0], handle.to[1]);
        if distance <= radius && best.map_or(true, |(current, _)| distance < current) {
            best = Some((distance, handle.axis));
        }
    }
    best.map(|(_, axis)| axis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_mesh_reports_zero() {
        assert_eq!(GizmoMesh::default().report()["vertices"], 0);
    }

    #[test]
    fn picking_respects_radius() {
        let handle = GizmoHandle {
            axis: 0, kind: "translate", from: [10.0, 10.0], to: [20.0, 10.0],
        };
        assert_eq!(pick_gizmo(&[handle], 15.0, 10.0, 2.0), Some(0));
        assert_eq!(pick_gizmo(&[handle], 15.0, 30.0, 2.0), None);
    }
}
