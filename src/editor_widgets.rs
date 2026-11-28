//! Deterministic inspector, timeline and asset-browser widget layouts.
//!
//! Geometry is expressed in top-down screen pixels so the headless surface,
//! the JSON routes and the wgpu widget pass all consume the same data.

use crate::editor_gizmo_render::{GizmoMesh, GizmoVertex};
use crate::error::{KeystoneError, Result};
use crate::geometry::Material;
use crate::scene::Transform;
use serde_json::{json, Value};

/// One labelled inspector field.
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetRow {
    pub label: String,
    pub value: String,
    pub rect: [f64; 4],
}

impl WidgetRow {
    pub fn report(&self) -> Value {
        json!({"label": self.label, "value": self.value, "rect": self.rect})
    }
}

fn vector(values: [f64; 3]) -> String {
    format!("[{:.3}, {:.3}, {:.3}]", values[0], values[1], values[2])
}

/// Build stable inspector rows for a transform and optional material.
pub fn inspector_rows(
    transform: &Transform, material: Option<Material>,
) -> Result<Vec<WidgetRow>> {
    let mut rows = vec![
        WidgetRow {
            label: "position".to_string(),
            value: vector([transform.position.x, transform.position.y, transform.position.z]),
            rect: [8.0, 8.0, 184.0, 18.0],
        },
        WidgetRow {
            label: "rotation".to_string(),
            value: vector([transform.rotation.x, transform.rotation.y, transform.rotation.z]),
            rect: [8.0, 30.0, 184.0, 18.0],
        },
        WidgetRow {
            label: "scale".to_string(),
            value: vector([transform.scale.x, transform.scale.y, transform.scale.z]),
            rect: [8.0, 52.0, 184.0, 18.0],
        },
    ];
    if let Some(material) = material {
        rows.push(WidgetRow {
            label: "material".to_string(),
            value: format!("metallic={:.3} roughness={:.3}", material.metallic, material.roughness),
            rect: [8.0, 74.0, 184.0, 18.0],
        });
    }
    Ok(rows)
}

/// Timeline layout with a playhead, evenly spaced ticks and event tracks.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineView {
    pub width: usize,
    pub height: usize,
    pub playhead: f64,
    pub ticks: Vec<f64>,
    pub tracks: Vec<String>,
}

impl TimelineView {
    pub fn report(&self) -> Value {
        json!({
            "width": self.width, "height": self.height,
            "playhead": (self.playhead * 1e6).round() / 1e6,
            "ticks": self.ticks, "tracks": self.tracks,
        })
    }
}

pub fn timeline_layout(
    time: f64, duration: f64, events: &[(f64, String)], width: usize, height: usize,
) -> Result<TimelineView> {
    if !time.is_finite() || !duration.is_finite() || duration <= 0.0 {
        return Err(KeystoneError::invalid("timeline needs a finite time and positive duration"));
    }
    if width == 0 || height == 0 {
        return Err(KeystoneError::invalid("timeline dimensions must be positive"));
    }
    let fraction = (time / duration).clamp(0.0, 1.0);
    let ticks = (0..=4).map(|index| index as f64 * width as f64 / 4.0).collect();
    let tracks = events.iter().map(|(_, label)| label.clone()).collect();
    Ok(TimelineView {
        width, height, playhead: fraction * width as f64, ticks, tracks,
    })
}

/// Convert a pointer pixel position into a clamped timeline time.
pub fn scrub(x: f64, width: usize, duration: f64) -> Result<f64> {
    if width == 0 || !duration.is_finite() || duration <= 0.0 {
        return Err(KeystoneError::invalid("scrub needs a positive width and duration"));
    }
    Ok((x / width as f64).clamp(0.0, 1.0) * duration)
}

/// One sorted asset-browser card.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetCard {
    pub name: String,
    pub kind: String,
    pub rect: [f64; 4],
}

impl AssetCard {
    pub fn report(&self) -> Value {
        json!({"name": self.name, "kind": self.kind, "rect": self.rect})
    }
}

pub fn asset_cards(entries: &[(String, String)], width: usize, height: usize) -> Result<Vec<AssetCard>> {
    if width == 0 || height == 0 {
        return Err(KeystoneError::invalid("asset browser dimensions must be positive"));
    }
    let mut sorted = entries.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let cards = sorted.into_iter().enumerate().map(|(index, (name, kind))| {
        let column = (index % 2) as f64;
        let row = (index / 2) as f64;
        AssetCard {
            name, kind,
            rect: [8.0 + column * 96.0, 8.0 + row * 32.0, 88.0, 28.0],
        }
    }).collect();
    Ok(cards)
}

pub fn pick_card(cards: &[AssetCard], x: f64, y: f64) -> Option<usize> {
    cards.iter().position(|card| {
        x >= card.rect[0] && x <= card.rect[2]
            && y >= card.rect[1] && y <= card.rect[3]
    })
}

/// Combined widget frame shared by reports and GPU rendering.
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetFrame {
    pub rows: Vec<WidgetRow>,
    pub timeline: TimelineView,
    pub cards: Vec<AssetCard>,
}

impl WidgetFrame {
    pub fn empty() -> Self {
        Self {
            rows: Vec::new(),
            timeline: TimelineView { width: 1, height: 1, playhead: 0.0, ticks: Vec::new(), tracks: Vec::new() },
            cards: Vec::new(),
        }
    }

    pub fn report(&self) -> Value {
        json!({
            "inspector": self.rows.iter().map(|row| row.report()).collect::<Vec<_>>(),
            "timeline": self.timeline.report(),
            "assets": {
                "cards": self.cards.len(),
                "entries": self.cards.iter().map(|card| card.report()).collect::<Vec<_>>(),
            },
        })
    }
}

fn push_quad(mesh: &mut GizmoMesh, rect: [f64; 4], color: [u8; 3]) {
    let base = mesh.vertices.len() as u32;
    let (x, y, w, h) = (rect[0], rect[1], rect[2], rect[3]);
    mesh.vertices.extend_from_slice(&[
        GizmoVertex { x, y, color }, GizmoVertex { x: x + w, y, color },
        GizmoVertex { x, y: y + h, color }, GizmoVertex { x: x + w, y: y + h, color },
    ]);
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
}

/// Build coloured quads for every visible widget.
pub fn widget_mesh(frame: &WidgetFrame, width: usize, height: usize) -> Result<GizmoMesh> {
    if width == 0 || height == 0 {
        return Err(KeystoneError::invalid("widget mesh dimensions must be positive"));
    }
    let mut mesh = GizmoMesh::default();
    for row in &frame.rows { push_quad(&mut mesh, row.rect, [70, 80, 100]); }
    for card in &frame.cards { push_quad(&mut mesh, card.rect, [60, 110, 90]); }
    let playhead = frame.timeline.playhead.clamp(0.0, width as f64);
    push_quad(&mut mesh, [playhead, frame.timeline.height as f64 * 0.5, 2.0,
        frame.timeline.height as f64 * 0.5], [240, 180, 60]);
    Ok(mesh)
}

impl From<&crate::window_surface::EditorSurface> for WidgetFrame {
    fn from(surface: &crate::window_surface::EditorSurface) -> Self { surface.widget_frame() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_frame_reports_zero_cards() {
        assert_eq!(WidgetFrame::empty().report()["assets"]["cards"], 0);
    }

    #[test]
    fn scrub_clamps_to_duration() {
        assert_eq!(scrub(1000.0, 100, 2.0).unwrap(), 2.0);
    }
}
