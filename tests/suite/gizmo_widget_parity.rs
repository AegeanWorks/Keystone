//! Gizmo widget geometry, picking and winit/wgpu surface contracts.

use keystone as k;
use k::editor_authoring::{gizmo_handles, GizmoMode, ViewportCamera};
use k::editor_gizmo_render::{build_gizmo_mesh, pick_gizmo};
use k::editor_state::EditorState;
use k::math3d::Vec3;
use k::scene::{Scene, Transform};
use k::window_surface::EditorSurface;
#[cfg(feature = "window")]
use k::window_surface::WindowConfig;

fn handles() -> Vec<k::editor_authoring::GizmoHandle> {
    gizmo_handles(&ViewportCamera::default(), GizmoMode::Translate, &Transform::default(), 320, 240).unwrap()
}

#[test]
fn gizmo_mesh_builds_three_coloured_axis_quads() {
    let mesh = build_gizmo_mesh(&handles(), 320, 240).unwrap();
    assert_eq!(mesh.vertices.len(), 12);
    assert_eq!(mesh.indices.len(), 18);
    assert_eq!(mesh.vertices[0].color, [255, 80, 80]);
    assert_eq!(mesh.vertices[4].color, [80, 255, 80]);
    assert_eq!(mesh.vertices[8].color, [80, 80, 255]);
    assert_eq!(mesh, build_gizmo_mesh(&handles(), 320, 240).unwrap());
    assert_eq!(mesh.report()["vertices"], 12);
    assert!(build_gizmo_mesh(&handles(), 0, 0).is_err());
}

#[test]
fn gizmo_picking_uses_nearest_axis_with_stable_ties() {
    let handles = handles();
    let midpoint = [(handles[0].from[0] + handles[0].to[0]) * 0.5,
        (handles[0].from[1] + handles[0].to[1]) * 0.5];
    assert_eq!(pick_gizmo(&handles, midpoint[0], midpoint[1], 6.0), Some(0));
    assert_eq!(pick_gizmo(&handles, -500.0, -500.0, 6.0), None);
    assert_eq!(pick_gizmo(&[], midpoint[0], midpoint[1], 6.0), None);
    let both = (handles[0].from[0] + handles[1].from[0]) * 0.5;
    let picked = pick_gizmo(&handles, both, handles[0].from[1], 100.0);
    assert_eq!(picked, pick_gizmo(&handles, both, handles[0].from[1], 100.0));
}

fn editor_state() -> EditorState {
    let mut scene = Scene::new("gizmo");
    let mut node = k::scene::Node::new("cube").with_id("cube").unwrap();
    node.transform = Transform::with_position(Vec3::new(1.0, 0.0, 0.0)).unwrap();
    scene.add(node).unwrap();
    let mut state = EditorState::new(scene);
    state.dispatch("/api/gizmo", "POST", Some(&serde_json::json!({"mode": "rotate"}))).unwrap();
    state
}

#[test]
fn editor_surface_mirrors_authoring_state_and_picks() {
    let state = editor_state();
    let mut surface = EditorSurface::default();
    surface.sync_from_editor(&state);
    assert_eq!(surface.viewport(), &state.viewport);
    assert_eq!(surface.gizmo_mode(), GizmoMode::Rotate);
    assert_eq!(surface.selection(), state.selection());
    let mesh = surface.gizmo_mesh(320, 240).unwrap();
    let midpoint = [(mesh.vertices[0].x + mesh.vertices[1].x) * 0.5,
        (mesh.vertices[0].y + mesh.vertices[1].y) * 0.5];
    assert!(surface.pick(midpoint[0], midpoint[1], 320, 240).is_some());
    let report = surface.report();
    assert!(report["viewport"].is_object());
    assert_eq!(report["gizmo"]["mode"], "rotate");
    surface.tick();
    assert_eq!(surface.frames(), 1);
}

#[cfg(feature = "window")]
#[test]
fn native_window_forwards_pointer_picking() {
    let config = WindowConfig::new("gizmo-test", 320, 240).unwrap();
    let Some(window) = k::window_surface::NativeWindow::new(&config) else {
        println!("no display; skipping native window pick check");
        return;
    };
    let mut surface = EditorSurface::new(config.clone());
    surface.sync_from_editor(&editor_state());
    let mesh = surface.gizmo_mesh(config.width as usize, config.height as usize).unwrap();
    let midpoint = [(mesh.vertices[0].x + mesh.vertices[1].x) * 0.5,
        (mesh.vertices[0].y + mesh.vertices[1].y) * 0.5];
    assert!(window.pick(&mut surface, midpoint[0], midpoint[1]).is_some());
}

#[cfg(feature = "shader")]
#[test]
fn gizmo_shader_validates_with_naga() {
    let source = include_str!("../../assets/shaders/gizmo.wgsl");
    naga::front::wgsl::parse_str(source).unwrap_or_else(|error| panic!("invalid WGSL: {error}"));
}

#[cfg(feature = "gpu")]
#[test]
fn wgpu_renders_gizmo_widget_deterministically() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else {
        println!("no GPU adapter; skipping gizmo render check");
        return;
    };
    let gpu_handles = gizmo_handles(
        &ViewportCamera::default(), GizmoMode::Translate, &Transform::default(), 64, 48).unwrap();
    let mesh = build_gizmo_mesh(&gpu_handles, 64, 48).unwrap();
    let first = device.render_editor_gizmos(&mesh, 64, 48).unwrap();
    let second = device.render_editor_gizmos(&mesh, 64, 48).unwrap();
    assert_eq!(first.len(), 64 * 48 * 3);
    assert_eq!(first, second);
    let empty = device.render_editor_gizmos(&k::editor_gizmo_render::GizmoMesh::default(), 64, 48).unwrap();
    assert_ne!(first, empty, "gizmo geometry must change rendered pixels");
}
