//! Editor workspace layout and keybinding dispatch contracts.

use keystone as k;
use k::editor_workspace::{CommandDispatcher, DockPosition, EditorWorkspace, PanelDock, WorkspaceLayout};
use k::window_surface::EditorPanel;

fn patched_layout() -> WorkspaceLayout {
    let mut layout = WorkspaceLayout::new("primary").unwrap();
    layout.dock(EditorPanel::Console, DockPosition::Right, 240.0).unwrap();
    layout.set_visible(EditorPanel::Scene, false).unwrap();
    layout.activate(EditorPanel::Viewport).unwrap();
    layout
}

#[test]
fn layouts_serialize_and_dock_deterministically() {
    let mut layout = patched_layout();
    assert_eq!(WorkspaceLayout::from_json(&layout.to_json()).unwrap(), layout);
    assert_eq!(WorkspaceLayout::from_json(&layout.to_json()).unwrap().report(), layout.report());
    assert_eq!(layout.report()["name"], "primary");
    assert_eq!(layout.report()["active"], "viewport");
    assert_eq!(layout.panels.len(), 4);
    assert!(layout.dock(EditorPanel::Console, DockPosition::Top, -1.0).is_err());
    assert!(layout.set_visible(EditorPanel::Console, true).is_ok());
}

#[test]
fn layout_gui_rects_are_bounded_and_pickable() {
    let layout = patched_layout();
    let frame = layout.to_gui_frame(800.0, 600.0).unwrap();
    assert_eq!(frame.widgets.len(), 3);
    assert!(frame.widgets.iter().all(|widget| widget.rect[0] >= 0.0
        && widget.rect[1] >= 0.0
        && widget.rect[0] + widget.rect[2] <= 800.0 + 1e-9
        && widget.rect[1] + widget.rect[3] <= 600.0 + 1e-9));
    assert!(frame.report()["kinds"].as_array().unwrap().contains(&serde_json::json!("panel")));
    assert!(k::gui_widgets::pick_gui_widget(&frame, 400.0, 300.0).is_some());
    assert!(layout.to_gui_frame(0.0, 600.0).is_err());
    assert!(PanelDock::new(EditorPanel::Scene, DockPosition::Left, f64::NAN).is_err());
}

#[test]
fn keybindings_dispatch_commands_in_order() {
    let mut bindings = CommandDispatcher::new();
    assert_eq!(bindings.dispatch("ctrl+s").unwrap(), "file.save");
    assert_eq!(bindings.dispatch("ctrl+z").unwrap(), "edit.undo");
    assert!(bindings.dispatch("unknown").is_err());
    bindings.bind("ctrl+alt+t", "view.terminal").unwrap();
    assert_eq!(bindings.dispatch("ctrl+alt+t").unwrap(), "view.terminal");
    assert_eq!(bindings.report()["history"][2], "view.terminal");
    assert_eq!(CommandDispatcher::from_json(&bindings.to_json()).unwrap(), bindings);
    assert!(bindings.bind("", "bad").is_err());
}

#[test]
fn workspace_wires_layout_and_dispatch() {
    let mut workspace = EditorWorkspace::new("authoring").unwrap();
    workspace.layout_mut().dock(EditorPanel::Console, DockPosition::Bottom, 160.0).unwrap();
    assert_eq!(workspace.dispatch_key("ctrl+s").unwrap(), "file.save");
    let frame = workspace.to_gui_frame(800.0, 600.0).unwrap();
    assert_eq!(frame.widgets.len(), 4);
    assert_eq!(EditorWorkspace::from_json(&workspace.to_json()).unwrap(), workspace);
}

#[test]
fn editor_surface_rebuilds_workspace_gui() {
    let mut surface = k::window_surface::EditorSurface::default();
    assert_eq!(surface.dispatch_key("ctrl+z").unwrap(), "edit.undo");
    surface.rebuild_workspace_gui(800, 600).unwrap();
    assert_eq!(surface.report()["workspace_gui"]["widgets"], 4);
    assert_eq!(surface.report()["workspace"]["commands"]["history"][0], "edit.undo");
    assert!(surface.rebuild_workspace_gui(0, 600).is_err());
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_workspace_layout_renders_through_gui_overlay() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let layout = patched_layout();
    let frame = layout.to_gui_frame(64.0, 48.0).unwrap();
    let pixels = device.render_editor_gui(&frame, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_editor_gui(&frame, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
}

