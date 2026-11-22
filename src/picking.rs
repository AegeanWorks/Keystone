//! Scene picking: ray and overlap queries over visible world meshes.
//! Port of `keystone.picking`.

use crate::culling::world_bounds;
use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::physics::{
    aabb_overlap, raycast, sphere_aabb_overlap, AABB, Ray, Sphere,
};
use crate::scene::{Scene, OVERLAY_LAYER};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// One scene ray hit: node identity, distance, contact point and box.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneHit {
    pub node_id: String,
    pub node_name: String,
    pub distance: f64,
    pub point: Vec3,
    pub box_: AABB,
}

/// One node whose world bounds overlap the query shape.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneOverlap {
    pub node_id: String,
    pub node_name: String,
    pub distance: f64,
    pub box_: AABB,
}

fn ignored_names(ignore: &[String]) -> Result<BTreeSet<String>> {
    for name in ignore {
        if name.trim().is_empty() {
            return Err(KeystoneError::invalid("ignored node ids and names must be non-blank strings"));
        }
    }
    Ok(ignore.iter().cloned().collect())
}

fn scene_meshes(
    scene: &Scene, layer: Option<&str>, ignored: &BTreeSet<String>,
) -> Result<Vec<(String, String, AABB)>> {
    let mut nodes = Vec::new();
    scene.root.traverse(&mut nodes);
    let mut found = Vec::new();
    for node in nodes {
        if !node.visible || node.layer == OVERLAY_LAYER { continue; }
        if let Some(layer) = layer {
            if node.layer != layer { continue; }
        }
        let id = if node.id.is_empty() { node.name.clone() } else { node.id.clone() };
        if ignored.contains(&id) || ignored.contains(&node.name) { continue; }
        let Some(mesh) = &node.mesh else { continue; };
        let (low, high) = world_bounds(mesh, node.transform.matrix()?)?;
        found.push((
            id, node.name.clone(),
            AABB::new(
                Vec3::new((low.x + high.x) * 0.5, (low.y + high.y) * 0.5, (low.z + high.z) * 0.5),
                Vec3::new((high.x - low.x) * 0.5, (high.y - low.y) * 0.5, (high.z - low.z) * 0.5),
            )?,
        ));
    }
    Ok(found)
}

/// Return the nearest visible mesh hit, or `None`.
pub fn raycast_scene(
    scene: &Scene, ray: Ray, layer: Option<&str>, ignore: &[String], max_distance: Option<f64>,
) -> Result<Option<SceneHit>> {
    if let Some(layer) = layer {
        if layer.trim().is_empty() { return Err(KeystoneError::invalid("raycast layer must be a non-blank string")); }
    }
    let ignored = ignored_names(ignore)?;
    let mut limit = ray.t_max;
    if let Some(max_distance) = max_distance {
        let value = max_distance.max(0.0);
        if !value.is_finite() { return Err(KeystoneError::invalid("max distance must be finite")); }
        limit = limit.min(value);
    }
    let effective = if limit == ray.t_max { ray } else { Ray::new(ray.origin, ray.direction, limit)? };
    let boxes = scene_meshes(scene, layer, &ignored)?;
    let colliders: Vec<(String, AABB)> = boxes.iter().map(|(id, _, box_)| (id.clone(), *box_)).collect();
    let Some(hit) = raycast(effective, &colliders) else { return Ok(None); };
    let entry = boxes.iter().find(|(id, _, _)| *id == hit.key).unwrap();
    let unit = ray.direction / ray.direction.length();
    Ok(Some(SceneHit {
        node_id: hit.key,
        node_name: entry.1.clone(),
        distance: hit.distance,
        point: ray.origin + unit * hit.distance,
        box_: hit.box_,
    }))
}

/// A JSON-safe summary of one scene ray query.
pub fn hit_report(hit: Option<&SceneHit>) -> Value {
    let Some(hit) = hit else {
        return json!({
            "schema": 1, "hit": false, "node_id": Value::Null,
            "node_name": Value::Null, "distance": Value::Null, "point": Value::Null,
        });
    };
    let r = |value: f64| (value * 1e6).round() / 1e6;
    json!({
        "schema": 1,
        "hit": true,
        "node_id": hit.node_id,
        "node_name": hit.node_name,
        "distance": r(hit.distance),
        "point": [r(hit.point.x), r(hit.point.y), r(hit.point.z)],
    })
}

/// Visible meshes whose world bounds overlap a sphere or box.
pub fn overlap_scene(
    scene: &Scene, shape: &Shape, layer: Option<&str>, ignore: &[String],
) -> Result<Vec<SceneOverlap>> {
    if let Some(layer) = layer {
        if layer.trim().is_empty() { return Err(KeystoneError::invalid("overlap layer must be a non-blank string")); }
    }
    let ignored = ignored_names(ignore)?;
    let centre = shape.center();
    let mut found = Vec::new();
    for (id, node_name, box_) in scene_meshes(scene, layer, &ignored)? {
        let overlaps = match shape {
            Shape::Sphere(sphere) => sphere_aabb_overlap(*sphere, box_),
            Shape::AABB(box_shape) => aabb_overlap(*box_shape, box_),
        };
        if overlaps {
            found.push(SceneOverlap {
                node_id: id, node_name,
                distance: (box_.center - centre).length(),
                box_,
            });
        }
    }
    found.sort_by(|a, b| a.distance.total_cmp(&b.distance).then_with(|| a.node_id.cmp(&b.node_id)));
    Ok(found)
}

/// A sphere or AABB query shape.
#[derive(Debug, Clone, Copy)]
pub enum Shape {
    Sphere(Sphere),
    AABB(AABB),
}

impl Shape {
    pub fn center(&self) -> Vec3 {
        match self { Shape::Sphere(sphere) => sphere.center, Shape::AABB(box_) => box_.center }
    }
}

/// A JSON-safe summary of overlap query results.
pub fn overlap_report(hits: &[SceneOverlap]) -> Value {
    let r = |value: f64| (value * 1e6).round() / 1e6;
    json!({
        "schema": 1,
        "count": hits.len(),
        "nodes": hits.iter().map(|hit| json!({
            "node_id": hit.node_id,
            "node_name": hit.node_name,
            "distance": r(hit.distance),
            "center": [r(hit.box_.center.x), r(hit.box_.center.y), r(hit.box_.center.z)],
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;
    use crate::scene::{Node, Transform};

    fn scene() -> Scene {
        let mut scene = Scene::new("demo");
        let mut near = Node::new("near").with_id("a").unwrap();
        near.transform = Transform::with_position(Vec3::ZERO).unwrap();
        near.mesh = Some(primitives::cube(1.0).unwrap());
        let mut far = Node::new("far").with_id("b").unwrap();
        far.transform = Transform::with_position(Vec3::new(5.0, 0.0, 0.0)).unwrap();
        far.mesh = Some(primitives::cube(1.0).unwrap());
        let mut hidden = Node::new("hidden").with_id("c").unwrap();
        hidden.visible = false;
        hidden.mesh = Some(primitives::cube(1.0).unwrap());
        scene.add(near).unwrap();
        scene.add(far).unwrap();
        scene.add(hidden).unwrap();
        scene
    }

    #[test]
    fn raycast_returns_nearest_and_ignores_hidden_nodes() {
        let scene = scene();
        let ray = Ray::new(Vec3::new(-5.0, 0.0, 0.0), Vec3::RIGHT, 20.0).unwrap();
        let hit = raycast_scene(&scene, ray, None, &[], None).unwrap().unwrap();
        assert_eq!(hit.node_id, "a");
        assert!((hit.distance - 4.5).abs() < 1e-9);
        assert_eq!(hit_report(Some(&hit))["hit"], true);
        let ignored = raycast_scene(&scene, ray, None, &["a".to_string()], None).unwrap().unwrap();
        assert_eq!(ignored.node_id, "b");
        let capped = raycast_scene(&scene, ray, None, &[], Some(1.0)).unwrap();
        assert!(capped.is_none());
        assert_eq!(hit_report(None)["hit"], false);
    }

    #[test]
    fn overlap_sorting_and_layer_filtering() {
        let scene = scene();
        let shape = Shape::Sphere(Sphere::new(Vec3::new(4.0, 0.0, 0.0), 1.5).unwrap());
        let hits = overlap_scene(&scene, &shape, None, &[]).unwrap();
        assert_eq!(hits[0].node_id, "b");
        assert_eq!(overlap_report(&hits)["count"], 1);
        let none = overlap_scene(&scene, &shape, Some("overlay"), &[]).unwrap();
        assert!(none.is_empty());
        assert!(raycast_scene(&scene, Ray::new(Vec3::ZERO, Vec3::RIGHT, 1.0).unwrap(), Some(""), &[], None).is_err());
    }
}
