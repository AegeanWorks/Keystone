//! Retained-mode GUI widget layout, picking and rendering contracts.

use keystone as k;
use k::editor_widgets::{AssetCard, TimelineView, WidgetFrame, WidgetRow};
use k::gui_widgets::{build_gui_frame, pick_gui_widget};
use k::window_surface::EditorSurface;

fn widget_frame() -> WidgetFrame {
    WidgetFrame {
        rows: vec![
            WidgetRow { label: "position".to_string(), value: "[1, 2, 3]".to_string(),
                rect: [8.0, 8.0, 240.0, 18.0] },
            WidgetRow { label: "metallic".to_string(), value: "0.250".to_string(),
                rect: [8.0, 30.0, 240.0, 18.0] },
        ],
        timeline: TimelineView {
            width: 320, height: 240, playhead: 120.0,
            ticks: vec![0.0, 80.0, 160.0, 240.0, 320.0],
            tracks: vec!["walk".to_string(), "jump".to_string()],
        },
        cards: vec![
            AssetCard { name: "mesh".to_string(), kind: "mesh".to_string(),
                rect: [8.0, 8.0, 88.0, 28.0] },
            AssetCard { name: "swatch".to_string(), kind: "texture".to_string(),
                rect: [104.0, 8.0, 88.0, 28.0] },
        ],
    }
}

#[test]
fn gui_layout_is_deterministic_and_bounded() {
    let frame = build_gui_frame(&widget_frame(), 320, 240).unwrap();
    assert!(frame.widgets.len() >= 8);
    assert_eq!(frame, build_gui_frame(&widget_frame(), 320, 240).unwrap());
    assert!(frame.widgets.iter().all(|w| w.rect[0] >= 0.0 && w.rect[1] >= 0.0
        && w.rect[0] + w.rect[2] <= 320.0 && w.rect[1] + w.rect[3] <= 240.0));
    assert_eq!(frame.report()["widgets"], frame.widgets.len());
    let mesh = frame.mesh();
    assert_eq!(mesh.vertices.len(), frame.widgets.len() * 4);
    assert_eq!(mesh.indices.len(), frame.widgets.len() * 6);
    assert!(build_gui_frame(&widget_frame(), 0, 0).is_err());
}

#[test]
fn gui_picking_returns_a_visible_widget() {
    let frame = build_gui_frame(&widget_frame(), 320, 240).unwrap();
    let target = frame.widgets.iter().find(|w| w.label == "swatch").unwrap();
    let x = target.rect[0] + target.rect[2] * 0.5;
    let y = target.rect[1] + target.rect[3] * 0.5;
    assert_eq!(pick_gui_widget(&frame, x, y), Some(target.index));
    assert_eq!(pick_gui_widget(&frame, -10.0, -10.0), None);
}

#[test]
fn surface_rebuilds_and_reports_gui() {
    let mut surface = EditorSurface::default();
    surface.widgets = widget_frame();
    surface.rebuild_gui(320, 240).unwrap();
    assert_eq!(surface.report()["gui"]["widgets"], surface.gui.widgets.len());
    let target = surface.gui.widgets.iter().find(|w| w.label == "position").unwrap();
    let x = target.rect[0] + 1.0;
    let y = target.rect[1] + 1.0;
    assert!(surface.pick_gui(x, y).is_some());
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_gui_screenshot_is_deterministic() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else {
        println!("no GPU adapter; skipping GUI screenshot check");
        return;
    };
    let frame = build_gui_frame(&widget_frame(), 320, 240).unwrap();
    let first = device.render_editor_gui(&frame, 320, 240).unwrap();
    let second = device.render_editor_gui(&frame, 320, 240).unwrap();
    assert_eq!(first.len(), 320 * 240 * 3);
    assert_eq!(first, second);
    assert!(first.chunks_exact(3).any(|pixel| pixel[0] > 0 || pixel[1] > 0 || pixel[2] > 0));
}
