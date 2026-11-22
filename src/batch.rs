//! Static batch planner: group draw nodes to cut draw calls.
//! Port of `keystone.batch`.

use crate::content::{material_digest, mesh_digest};
use crate::error::Result;
use crate::mesh_builder::MeshBuilder;
use crate::scene::{Scene, OVERLAY_LAYER};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Report visible mesh groups and the draw-call savings a renderer could realize.
pub fn plan_batches(scene: &Scene) -> Result<Value> {
    let mut groups: BTreeMap<(String, Option<String>), (Vec<String>, usize)> = BTreeMap::new();
    let mut skin_groups: BTreeSet<String> = BTreeSet::new();
    let mut total_triangles = 0usize;
    let mut skin_calls = 0usize;
    let mut skin_triangles = 0usize;
    let mut overlay_calls = 0usize;
    let mut overlay_triangles = 0usize;
    let mut nodes = Vec::new();
    scene.root.traverse(&mut nodes);
    for node in nodes {
        if !node.visible { continue; }
        let Some(mesh) = &node.mesh else { continue; };
        if node.layer == OVERLAY_LAYER {
            overlay_calls += 1;
            overlay_triangles += mesh.triangle_count();
            continue;
        }
        let material_digest = node.material.as_ref().map(material_digest).transpose()?;
        let id = if node.id.is_empty() { node.name.clone() } else { node.id.clone() };
        if mesh.skinned() {
            let key = format!("{:?}", (
                material_digest,
                &mesh.skin_joints,
                &mesh.skin_inverse_bind,
                node.transform.matrix()?.flat(),
            ));
            skin_groups.insert(key);
            skin_calls += 1;
            skin_triangles += mesh.triangle_count();
            continue;
        }
        let key = (mesh_digest(mesh)?, material_digest);
        let entry = groups.entry(key).or_insert_with(|| (Vec::new(), 0));
        entry.0.push(id);
        entry.1 += mesh.triangle_count();
        total_triangles += mesh.triangle_count();
    }
    let mut batches: Vec<Value> = groups.into_values().map(|(mut ids, triangles)| {
        ids.sort();
        json!({"nodes": ids, "count": ids.len(), "triangles": triangles})
    }).collect();
    batches.sort_by(|a, b| {
        let count_a = a["count"].as_u64().unwrap_or(0);
        let count_b = b["count"].as_u64().unwrap_or(0);
        count_b.cmp(&count_a).then_with(|| {
            let node_a = a["nodes"][0].as_str().unwrap_or("");
            let node_b = b["nodes"][0].as_str().unwrap_or("");
            node_a.cmp(node_b)
        })
    });
    let nodes_total: u64 = batches.iter().map(|batch| batch["count"].as_u64().unwrap_or(0)).sum();
    let group_count = batches.len();
    Ok(json!({
        "schema": 1,
        "draw_calls": nodes_total,
        "node_draws": nodes_total,
        "groups": group_count,
        "batched_calls": group_count,
        "instanced_calls": group_count,
        "saved_calls": nodes_total.saturating_sub(group_count as u64),
        "triangles": total_triangles,
        "batches": batches,
        "skin_groups": skin_groups.len(),
        "skin_calls": skin_calls,
        "skin_triangles": skin_triangles,
        "overlay_calls": overlay_calls,
        "overlay_triangles": overlay_triangles,
    }))
}

/// Bake static material groups into world-space meshes without mutating the scene.
pub fn merge_batches(scene: &Scene, exclude: &BTreeSet<String>) -> Result<Value> {
    let mut material_groups: BTreeMap<Option<String>, (Vec<String>, MeshBuilder)> = BTreeMap::new();
    let mut skin_groups: BTreeMap<String, (Vec<String>, MeshBuilder)> = BTreeMap::new();
    let mut included_static = 0usize;
    let mut included_skin = 0usize;
    let mut overlay_calls = 0usize;
    let mut all_nodes = Vec::new();
    scene.root.traverse(&mut all_nodes);
    for node in all_nodes {
        if !node.visible { continue; }
        let Some(mesh) = &node.mesh else { continue; };
        if node.layer == OVERLAY_LAYER { overlay_calls += 1; continue; }
        let id = if node.id.is_empty() { node.name.clone() } else { node.id.clone() };
        if exclude.contains(&id) || exclude.contains(&node.name) { continue; }
        let material_digest = node.material.as_ref().map(material_digest).transpose()?;
        let world = node.transform.matrix()?;
        if mesh.skinned() {
            included_skin += 1;
            let key = format!("{:?}", (
                material_digest, &mesh.skin_joints,
                &mesh.skin_inverse_bind, world.flat(),
            ));
            let entry = skin_groups.entry(key).or_insert_with(|| (Vec::new(), MeshBuilder::new()));
            entry.0.push(id);
            entry.1.add_skinned_mesh(mesh)?;
            continue;
        }
        included_static += 1;
        let entry = material_groups.entry(material_digest).or_insert_with(|| (Vec::new(), MeshBuilder::new()));
        entry.0.push(id);
        entry.1.add_mesh_matrix(mesh, world, [1.0, 1.0, 1.0])?;
    }
    let mut merged = Vec::new();
    let mut skin_merged = 0usize;
    for (_, (mut ids, builder)) in material_groups {
        if builder.is_empty() { continue; }
        let mesh = builder.build()?;
        ids.sort();
        merged.push(json!({
            "nodes": ids, "count": ids.len(), "triangles": mesh.triangle_count(),
        }));
    }
    let mut skin_entries = Vec::new();
    for (_, (mut ids, builder)) in skin_groups {
        if builder.is_empty() { continue; }
        let mesh = builder.build()?;
        skin_merged += 1;
        ids.sort();
        skin_entries.push(json!({
            "nodes": ids, "count": ids.len(), "triangles": mesh.triangle_count(),
        }));
    }
    merged.extend(skin_entries);
    merged.sort_by(|a, b| {
        b["count"].as_u64().unwrap_or(0).cmp(&a["count"].as_u64().unwrap_or(0))
            .then_with(|| a["nodes"][0].as_str().unwrap_or("").cmp(b["nodes"][0].as_str().unwrap_or("")))
    });
    let total_triangles: u64 = merged.iter().map(|item| item["triangles"].as_u64().unwrap_or(0)).sum();
    let group_count = merged.len();
    let static_merged = group_count.saturating_sub(skin_merged);
    Ok(json!({
        "schema": 1,
        "groups": group_count,
        "merged_calls": group_count,
        "saved_calls": included_static.saturating_sub(static_merged),
        "triangles": total_triangles,
        "merged": merged,
        "skin_merged_calls": skin_merged,
        "skin_saved_calls": included_skin.saturating_sub(skin_merged),
        "overlay_calls": overlay_calls,
        "plan": plan_batches(scene)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Material;
    use crate::math3d::Vec3;
    use crate::primitives;
    use crate::scene::{Node, Transform};

    fn scene() -> Scene {
        let mut scene = Scene::new("demo");
        for (name, x) in [("a", 0.0), ("b", 2.0)] {
            let mut node = Node::new(name).with_id(name).unwrap();
            node.transform = Transform::with_position(Vec3::new(x, 0.0, 0.0)).unwrap();
            node.mesh = Some(primitives::cube(1.0).unwrap());
            node.material = Some(Material::default());
            scene.add(node).unwrap();
        }
        let mut overlay = Node::new("hud").with_layer(OVERLAY_LAYER).unwrap();
        overlay.mesh = Some(primitives::plane(1.0).unwrap());
        scene.add(overlay).unwrap();
        scene
    }

    #[test]
    fn plan_batches_groups_identical_payloads() {
        let plan = plan_batches(&scene()).unwrap();
        assert_eq!(plan["draw_calls"], 2);
        assert_eq!(plan["groups"], 1);
        assert_eq!(plan["saved_calls"], 1);
        assert_eq!(plan["overlay_calls"], 1);
        assert_eq!(plan["batches"][0]["count"], 2);
    }

    #[test]
    fn merge_batches_bakes_geometry_and_honors_exclusions() {
        let scene = scene();
        let merged = merge_batches(&scene, &BTreeSet::new()).unwrap();
        assert_eq!(merged["groups"], 1);
        assert_eq!(merged["merged"][0]["triangles"], 24);
        let excluded: BTreeSet<String> = ["a".to_string()].into_iter().collect();
        let merged = merge_batches(&scene, &excluded).unwrap();
        assert_eq!(merged["groups"], 1);
        assert_eq!(merged["saved_calls"], 0);
    }

    #[test]
    fn skinned_and_plain_geometry_are_counted_separately() {
        let mut scene = scene();
        let node = scene.find_mut("a").unwrap();
        let mut mesh = primitives::cube(1.0).unwrap();
        mesh.joints = vec![vec![0]; mesh.vertex_count()];
        mesh.weights = vec![vec![1.0]; mesh.vertex_count()];
        mesh.skin_joints = vec!["root".to_string()];
        mesh.skin_inverse_bind = vec![[0.0; 16]];
        node.mesh = Some(mesh);
        let plan = plan_batches(&scene).unwrap();
        assert_eq!(plan["skin_calls"], 1);
        assert_eq!(plan["skin_groups"], 1);
        assert_eq!(plan["draw_calls"], 1);
    }
}
