//! Winit event routing into editor dispatch and widget picking.

use keystone as k;
use k::editor_interaction::PointerButton;
use k::window_surface::{EditorPanel, EditorSurface, WindowConfig};
use k::winit_event_router::{key_combo, key_name, mouse_button};

fn surface() -> EditorSurface {
    let mut surface = EditorSurface::new(WindowConfig::new("Routing", 800, 600).unwrap());
    surface.rebuild_workspace_gui(800, 600).unwrap();
    surface
}

#[test]
fn winit_key_names_map_to_binding_keys() {
    assert_eq!(key_name("KeyS"), "s");
    assert_eq!(key_name("Digit1"), "1");
    assert_eq!(key_name("Space"), "space");
    assert_eq!(key_combo("s", true, false, false), "ctrl+s");
    assert_eq!(key_combo("z", true, false, true), "ctrl+shift+z");
    assert!(key_combo("", false, false, false).is_empty());
    assert_eq!(mouse_button("left"), PointerButton::Left);
    assert_eq!(mouse_button("right"), PointerButton::Right);
}

#[test]
fn routed_keyboard_events_dispatch_commands() {
    let mut surface = surface();
    assert_eq!(surface.route_key("s", true, false, false).unwrap(), Some("file.save".to_string()));
    assert_eq!(surface.report()["last_command"], "file.save");
    assert_eq!(surface.route_key("z", true, false, false).unwrap(), Some("edit.undo".to_string()));
    assert_eq!(surface.report()["workspace"]["commands"]["history"][1], "edit.undo");
    assert_eq!(surface.route_key("q", false, false, false).unwrap(), None);
}

#[test]
fn routed_pointer_events_pick_workspace_widgets() {
    let mut surface = surface();
    let hovered = surface.route_pointer(400.0, 300.0, false, PointerButton::Left).unwrap();
    assert!(hovered.is_some());
    assert_eq!(surface.report()["hovered_widget"], serde_json::json!(hovered));
    let pressed = surface.route_pointer(400.0, 300.0, true, PointerButton::Left).unwrap();
    assert_eq!(pressed, hovered);
}

#[test]
fn resize_reroutes_layout_and_workspace_gui() {
    let mut surface = surface();
    surface.route_resize(400, 300).unwrap();
    assert_eq!(surface.report()["window"]["width"], 400);
    assert!(surface.report()["workspace_gui"]["widgets"].as_u64().unwrap() > 0);
    assert!(surface.route_resize(0, 300).is_err());
}

#[test]
fn workspace_panel_state_survives_routing() {
    let mut surface = surface();
    surface.workspace.layout_mut().dock(EditorPanel::Console, k::editor_workspace::DockPosition::Right, 200.0).unwrap();
    surface.route_key("s", true, false, false).unwrap();
    surface.route_pointer(400.0, 300.0, false, PointerButton::Left).unwrap();
    assert_eq!(surface.report()["workspace"]["layout"]["docks"][3], "right");
}

#[cfg(feature = "window")]
#[test]
fn winit_types_map_into_router() {
    use winit::event::MouseButton as WinitButton;
    use winit::keyboard::KeyCode;
    assert_eq!(k::winit_event_router::winit_key_code_name(KeyCode::KeyS), "s");
    assert_eq!(k::winit_event_router::winit_key_code_name(KeyCode::Digit1), "1");
    assert_eq!(k::winit_event_router::winit_mouse_button(WinitButton::Left), PointerButton::Left);
    assert_eq!(k::winit_event_router::winit_mouse_button(WinitButton::Right), PointerButton::Right);
}

