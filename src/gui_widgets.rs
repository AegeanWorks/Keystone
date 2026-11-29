//! Deterministic retained-mode GUI widget layout for the editor surface.

use crate::editor_gizmo_render::GizmoMesh;
use crate::editor_widgets::WidgetFrame;
use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiKind { Panel, Field, Card, Track, Playhead, ScriptNode, ScriptLink }

impl GuiKind {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Panel => "panel", Self::Field => "field", Self::Card => "card",
            Self::Track => "track", Self::Playhead => "playhead",
            Self::ScriptNode => "script-node", Self::ScriptLink => "script-link" }
    }
}

/// One drawable widget with its screen rectangle.
#[derive(Debug, Clone, PartialEq)]
pub struct GuiWidget {
    pub index: usize,
    pub kind: GuiKind,
    pub label: String,
    pub value: String,
    pub rect: [f64; 4],
    pub color: [u8; 3],
}

/// The retained-mode frame drawn by the wgpu editor overlay.
#[derive(Debug, Clone, PartialEq)]
pub struct GuiFrame {
    pub widgets: Vec<GuiWidget>,
}

impl Default for GuiFrame {
    fn default() -> Self { Self { widgets: Vec::new() } }
}

fn push(
    widgets: &mut Vec<GuiWidget>, kind: GuiKind, label: &str, value: &str,
    rect: [f64; 4], color: [u8; 3],
) {
    let index = widgets.len();
    widgets.push(GuiWidget {
        index, kind, label: label.to_string(), value: value.to_string(), rect, color,
    });
}

/// Lay out inspector fields, asset cards and timeline tracks in screen pixels.
pub fn build_gui_frame(frame: &WidgetFrame, width: usize, height: usize) -> Result<GuiFrame> {
    if width == 0 || height == 0 { return Err(KeystoneError::invalid("GUI dimensions must be positive")); }
    let w = width as f64;
    let h = height as f64;
    let mut widgets = Vec::new();
    push(&mut widgets, GuiKind::Panel, "inspector", "", [0.0, 0.0, 260.0_f64.min(w), h * 0.6], [30, 35, 45]);
    for row in &frame.rows {
        push(&mut widgets, GuiKind::Field, &row.label, &row.value, row.rect, [70, 80, 100]);
    }
    let assets_x = (w - 220.0).max(0.0);
    push(&mut widgets, GuiKind::Panel, "assets", "", [assets_x, 0.0, 220.0_f64.min(w), h * 0.6], [28, 32, 42]);
    for card in &frame.cards {
        let rect = [
            (assets_x + card.rect[0]).min(w - card.rect[2].max(0.0)),
            card.rect[1],
            card.rect[2].min(w),
            card.rect[3],
        ];
        push(&mut widgets, GuiKind::Card, &card.name, &card.kind, rect, [60, 110, 90]);
    }
    let timeline_y = h * 0.7;
    push(&mut widgets, GuiKind::Panel, "timeline", "", [0.0, timeline_y, w, h * 0.3], [25, 30, 40]);
    for (index, track) in frame.timeline.tracks.iter().enumerate() {
        let y = timeline_y + 20.0 + index as f64 * 16.0;
        if y + 14.0 > h { continue; }
        push(&mut widgets, GuiKind::Track, track, "", [8.0, y, (w - 16.0).max(0.0), 14.0], [90, 90, 120]);
    }
    let playhead = frame.timeline.playhead.clamp(0.0, w);
    push(&mut widgets, GuiKind::Playhead, "playhead", "",
        [playhead, timeline_y, 2.0, h * 0.3], [240, 180, 60]);
    Ok(GuiFrame { widgets })
}

impl GuiFrame {
    pub fn report(&self) -> Value {
        json!({
            "widgets": self.widgets.len(),
            "labels": self.widgets.iter().map(|w| w.label.clone()).collect::<Vec<_>>(),
            "kinds": self.widgets.iter().map(|w| w.kind.as_str()).collect::<Vec<_>>(),
        })
    }

    /// Convert the retained widgets into coloured quads for the GPU overlay.
    pub fn mesh(&self) -> GizmoMesh {
        let mut mesh = GizmoMesh::default();
        for widget in &self.widgets {
            let base = mesh.vertices.len() as u32;
            let [x, y, w, h] = widget.rect;
            let color = widget.color;
            mesh.vertices.extend_from_slice(&[
                crate::editor_gizmo_render::GizmoVertex { x, y, color },
                crate::editor_gizmo_render::GizmoVertex { x: x + w, y, color },
                crate::editor_gizmo_render::GizmoVertex { x, y: y + h, color },
                crate::editor_gizmo_render::GizmoVertex { x: x + w, y: y + h, color },
            ]);
            mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
        }
        mesh
    }
}

/// Hit-test the topmost widget under a pointer position.
pub fn pick_gui_widget(frame: &GuiFrame, x: f64, y: f64) -> Option<usize> {
    frame.widgets.iter().rev().find(|widget| {
        x >= widget.rect[0] && x <= widget.rect[0] + widget.rect[2]
            && y >= widget.rect[1] && y <= widget.rect[1] + widget.rect[3]
    }).map(|widget| widget.index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_widget_frame_has_no_hits() {
        let frame = GuiFrame::default();
        assert_eq!(pick_gui_widget(&frame, 0.0, 0.0), None);
    }
}
