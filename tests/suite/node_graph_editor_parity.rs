//! Node graph editor, property widgets and viewport preview contracts.

use keystone as k;
use k::editor_state::EditorState;
use k::node_graph_editor::{
    properties_for_light, properties_for_material, properties_for_transform,
    resolve_drop, GraphEdit, GraphHistory, GraphNode, NodeGraph, NodeKind,
};
use k::math3d::Vec3;
use k::scene::{DirectionalLight, Transform};

fn graph() -> NodeGraph {
    let mut graph = NodeGraph::new();
    graph.add_node(GraphNode::new("mesh", NodeKind::Mesh, [20.0, 40.0]).unwrap()).unwrap();
    graph.add_node(GraphNode::new("mat", NodeKind::Material, [220.0, 40.0]).unwrap()).unwrap();
    graph.add_node(GraphNode::new("out", NodeKind::Output, [420.0, 40.0]).unwrap()).unwrap();
    graph.connect("mesh", "mat", "surface").unwrap();
    graph
}

#[test]
fn graph_operations_are_validated_and_deterministic() {
    let mut g = graph();
    assert_eq!(g.nodes.len(), 3);
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g, graph());
    assert_eq!(g.report()["nodes"], 3);
    assert!(g.connect("out", "mesh", "loop").is_err());
    assert!(g.connect("missing", "mat", "surface").is_err());
    assert!(GraphNode::new("", NodeKind::Light, [0.0, 0.0]).is_err());
    let mut removed = g.clone();
    removed.remove_node("mat").unwrap();
    assert!(removed.edges.is_empty());
}

#[test]
fn graph_history_undo_redo_restores_snapshots() {
    let mut history = GraphHistory::new(graph());
    assert_eq!(history.undo_depth(), 0);
    history.apply(GraphEdit::RemoveNode("mat".to_string())).unwrap();
    assert_eq!(history.current().nodes.len(), 2);
    assert_eq!(history.undo_depth(), 1);
    history.undo().unwrap();
    assert_eq!(history.current(), &graph());
    history.redo().unwrap();
    assert_eq!(history.current().nodes.len(), 2);
    assert_eq!(history.report()["undo_depth"], 1);
    assert!(history.redo().is_err());
}

#[test]
fn property_widgets_cover_transform_material_and_light() {
    let transform = Transform::with_position(Vec3::new(1.0, 2.0, 3.0)).unwrap();
    let rows = properties_for_transform(&transform).unwrap();
    assert!(rows.iter().any(|row| row.label == "position"));
    let material = k::geometry::Material::default();
    let material_rows = properties_for_material(&material).unwrap();
    assert!(material_rows.iter().any(|row| row.label == "metallic"));
    let light = DirectionalLight::new(Vec3::FORWARD, Vec3::ONE, 2.0).unwrap();
    let light_rows = properties_for_light(&light).unwrap();
    assert!(light_rows.iter().any(|row| row.label == "intensity"));
    assert_eq!(rows, properties_for_transform(&transform).unwrap());
}

#[test]
fn drag_drop_resolves_to_nearest_node() {
    let g = graph();
    assert_eq!(resolve_drop(&g, "swatch", [225.0, 45.0], 60.0), Some("mat".to_string()));
    assert_eq!(resolve_drop(&g, "swatch", [1000.0, 1000.0], 10.0), None);
}

#[test]
fn editor_routes_and_graph_sync() {
    let mut state = EditorState::new(k::scene::Scene::new("graph"));
    let report = state.dispatch("/api/node-graph", "GET", None).unwrap();
    assert_eq!(report["schema"], 1);
    state.dispatch("/api/node-graph", "POST", Some(&serde_json::json!({
        "action": "add", "id": "cam", "kind": "camera", "x": 10.0, "y": 20.0,
    }))).unwrap();
    assert_eq!(state.graph.nodes.len(), 1);
    assert_eq!(state.report()["graph"]["nodes"], 1);
    assert_eq!(k::web_routes::ROUTES.len(), 35);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_viewport_preview_is_deterministic() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else {
        println!("no GPU adapter; skipping viewport preview check");
        return;
    };
    let mut scene = k::scene::Scene::new("preview");
    let mut node = k::scene::Node::new("cube");
    node.mesh = Some(k::primitives::cube_default());
    scene.add(node).unwrap();
    let nodes: Vec<&k::scene::Node> = scene.root.children.iter().collect();
    let camera = k::camera::PerspectiveCamera::new(Vec3::new(0.0, 2.0, 6.0), 0.0, 0.0);
    let lights = [DirectionalLight::default()];
    let first = device.render_node_graph_preview(&nodes, &camera, &lights, 64, 48).unwrap();
    let second = device.render_node_graph_preview(&nodes, &camera, &lights, 64, 48).unwrap();
    assert_eq!(first.len(), 64 * 48 * 3);
    assert_eq!(first, second);
    assert!(first.iter().any(|byte| *byte > 0), "preview screenshot must contain pixels");
}
