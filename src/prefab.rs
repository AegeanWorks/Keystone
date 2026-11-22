//! Deterministic prefabs: capture, persist and instantiate reusable subtrees.
//! Port of `keystone.prefab`.

use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use crate::persistence::{read_json, write_json_atomic};
use crate::scene::{Node, PrefabLink, Scene, Sprite, Transform};
use crate::schema::PREFAB_SCHEMA_VERSION;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

fn transform_to_json(transform: &Transform) -> Value {
    json!({
        "position": transform.position.as_array(),
        "rotation": [
            transform.rotation.x, transform.rotation.y,
            transform.rotation.z, transform.rotation.w,
        ],
        "scale": transform.scale.as_array(),
    })
}

fn transform_from(value: Option<&Value>) -> Result<Transform> {
    let obj = match value {
        None | Some(Value::Null) => return Ok(Transform::default()),
        Some(Value::Object(obj)) => obj,
        _ => return Err(KeystoneError::invalid("prefab transform must be a mapping")),
    };
    let vec = |key: &str, len: usize, default: &[f64]| -> Result<Vec<f64>> {
        match obj.get(key) {
            None => Ok(default.to_vec()),
            Some(Value::Array(items)) if items.len() == len => items.iter().map(|v| v.as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| KeystoneError::invalid(format!("prefab transform {key} must be finite")))).collect(),
            _ => Err(KeystoneError::invalid(format!("prefab transform {key} must have {len} values"))),
        }
    };
    let position = vec("position", 3, &[0.0, 0.0, 0.0])?;
    let scale = vec("scale", 3, &[1.0, 1.0, 1.0])?;
    let rotation = vec("rotation", 4, &[0.0, 0.0, 0.0, 1.0])?;
    Transform::new(
        Vec3::new(position[0], position[1], position[2]),
        Quat::new(rotation[3], rotation[0], rotation[1], rotation[2]),
        Vec3::new(scale[0], scale[1], scale[2]),
    )
}

fn normalize_template(node: &mut Node, inherited: Option<&str>, prefab_name: &str, is_root: bool) -> Result<()> {
    let link = node.prefab_link.clone();
    let effective_owned = link.as_ref().map(|link| link.instance.clone());
    let effective = effective_owned.as_deref().or(inherited);
    if let Some(prefix) = effective {
        if !node.id.is_empty() {
            let marker = format!("{prefix}:");
            if let Some(rest) = node.id.strip_prefix(&marker) { node.id = rest.to_string(); }
        }
    }
    if let Some(link) = link {
        if is_root {
            node.prefab_link = None;
        } else {
            if link.name == prefab_name { return Err(KeystoneError::invalid(format!("prefab {prefab_name:?} cannot reference itself"))); }
            let mut instance = link.instance.clone();
            if let Some(parent) = inherited {
                if instance == parent { return Err(KeystoneError::invalid("nested prefab instance cannot reuse its parent prefix")); }
                let marker = format!("{parent}.");
                if !instance.starts_with(&marker) { return Err(KeystoneError::invalid("nested prefab instance must be inside its parent instance")); }
                instance = instance[marker.len()..].to_string();
            }
            node.prefab_link = Some(PrefabLink::new(&link.name, &instance)?);
        }
    }
    let inherited_child = effective.map(str::to_string);
    for child in &mut node.children {
        normalize_template(child, inherited_child.as_deref(), prefab_name, false)?;
    }
    Ok(())
}

fn capture_template(node: &Node, prefab_name: &str) -> Result<Node> {
    let root_prefix = node.prefab_link.as_ref().map(|link| link.instance.clone());
    let mut clone = node.clone_tree();
    normalize_template(&mut clone, root_prefix.as_deref(), prefab_name, true)?;
    Ok(clone)
}

fn collect_ids(node: &Node, out: &mut Vec<String>) {
    if !node.id.is_empty() { out.push(node.id.clone()); }
    for child in &node.children { collect_ids(child, out); }
}

fn allocate_instance_prefix(scene: &Scene, base: &str) -> String {
    let mut used_instances = BTreeSet::new();
    let mut used_ids = BTreeSet::new();
    for node in scene.nodes() {
        if let Some(link) = &node.prefab_link { used_instances.insert(link.instance.clone()); }
        if !node.id.is_empty() { used_ids.insert(node.id.clone()); }
    }
    let mut candidate = base.to_string();
    let mut counter = 2;
    let marker = format!("{candidate}:");
    while used_instances.contains(&candidate) || used_ids.iter().any(|id| id.starts_with(&marker)) {
        candidate = format!("{base}-{counter}");
        counter += 1;
    }
    candidate
}

/// An immutable-name, detached template of one or more scene subtrees.
#[derive(Debug, Clone, PartialEq)]
pub struct Prefab {
    pub name: String,
    pub roots: Vec<Node>,
}

impl Prefab {
    pub fn new(name: &str, roots: Vec<Node>) -> Result<Self> {
        if name.trim().is_empty() { return Err(KeystoneError::invalid("prefab name must be non-blank")); }
        if roots.is_empty() { return Err(KeystoneError::invalid("prefab needs at least one root node")); }
        let mut ids = Vec::new();
        for root in &roots {
            if root.prefab_link.is_some() { return Err(KeystoneError::invalid("prefab roots must not carry prefab links")); }
            let mut links = Vec::new();
            collect_links(root, &mut links);
            if links.iter().any(|link| link.name == name) {
                return Err(KeystoneError::invalid(format!("prefab {name:?} cannot reference itself")));
            }
            collect_ids(root, &mut ids);
        }
        let unique: BTreeSet<&String> = ids.iter().collect();
        if unique.len() != ids.len() { return Err(KeystoneError::invalid("prefab node ids must be unique across roots")); }
        Ok(Self { name: name.to_string(), roots })
    }

    /// Capture one detached subtree.
    pub fn from_node(node: &Node, name: Option<&str>) -> Result<Self> {
        let selected = name.unwrap_or(if node.name.is_empty() { "prefab" } else { &node.name });
        Self::new(selected, vec![capture_template(node, selected)?])
    }

    /// Capture several subtrees as a deterministic multi-root prefab.
    pub fn from_nodes(nodes: &[Node], name: Option<&str>) -> Result<Self> {
        if nodes.is_empty() { return Err(KeystoneError::invalid("prefab needs at least one source node")); }
        let selected = name.unwrap_or(if nodes[0].name.is_empty() { "prefab" } else { &nodes[0].name });
        let roots = nodes.iter().map(|node| capture_template(node, selected)).collect::<Result<Vec<_>>>()?;
        Self::new(selected, roots)
    }

    /// Capture every child of a scene root as a multi-root prefab.
    pub fn from_scene(scene: &Scene, name: &str) -> Result<Self> {
        let roots = scene.root.children.iter()
            .map(|child| capture_template(child, name)).collect::<Result<Vec<_>>>()?;
        Self::new(name, roots)
    }

    pub fn copy(&self, name: Option<&str>) -> Result<Self> {
        Self::new(name.unwrap_or(&self.name), self.roots.iter().map(Node::clone_tree).collect())
    }

    pub fn node_count(&self) -> usize {
        self.roots.iter().map(|root| {
            let mut nodes = Vec::new();
            root.traverse(&mut nodes);
            nodes.len()
        }).sum()
    }

    /// Serialize to versioned JSON (mesh/material references are null without a registry).
    pub fn to_json(&self) -> Value {
        fn entry(node: &Node) -> Value {
            let children: Vec<Value> = node.children.iter().map(entry).collect();
            json!({
                "id": node.id,
                "name": node.name,
                "visible": node.visible,
                "tags": node.tags.iter().collect::<Vec<_>>(),
                "layer": node.layer,
                "prefab_link": node.prefab_link.as_ref().map(PrefabLink::to_json).unwrap_or(Value::Null),
                "transform": transform_to_json(&node.transform),
                "mesh": Value::Null,
                "material": Value::Null,
                "sprite": node.sprite.map(|sprite| json!({
                    "size": sprite.size, "color": sprite.color.as_array(), "alpha": sprite.alpha,
                })).unwrap_or(Value::Null),
                "components": [],
                "children": children,
            })
        }
        json!({
            "schema": PREFAB_SCHEMA_VERSION,
            "name": self.name,
            "roots": self.roots.iter().map(entry).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("prefab document must be a mapping"))?;
        let schema = obj.get("schema").and_then(Value::as_i64)
            .ok_or_else(|| KeystoneError::invalid("prefab document needs a schema"))?;
        if schema != 1 && schema != PREFAB_SCHEMA_VERSION as i64 {
            return Err(KeystoneError::invalid(format!("unsupported prefab schema {schema}")));
        }
        let name = obj.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("prefab name must be a non-blank string"))?;
        let raw_roots = match obj.get("roots") {
            Some(Value::Array(items)) if !items.is_empty() => items,
            _ => return Err(KeystoneError::invalid("prefab roots must be a non-empty list")),
        };
        fn build(value: &Value) -> Result<Node> {
            let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("prefab node must be a mapping"))?;
            let id = obj.get("id").and_then(Value::as_str).unwrap_or("");
            let name = obj.get("name").and_then(Value::as_str).unwrap_or("");
            let visible = match obj.get("visible") {
                None => true, Some(Value::Bool(flag)) => *flag,
                _ => return Err(KeystoneError::invalid("prefab node visible must be a boolean")),
            };
            let layer = obj.get("layer").and_then(Value::as_str).unwrap_or("default");
            if layer.is_empty() { return Err(KeystoneError::invalid("prefab node layer must be non-empty")); }
            let mut node = Node::new(name).with_id(id)?.with_layer(layer)?;
            node.visible = visible;
            node.transform = transform_from(obj.get("transform"))?;
            if let Some(Value::Array(tags)) = obj.get("tags") {
                for tag in tags {
                    let tag = tag.as_str().ok_or_else(|| KeystoneError::invalid("prefab node tags must be strings"))?;
                    node.add_tag(tag)?;
                }
            }
            if let Some(link) = obj.get("prefab_link").filter(|v| !v.is_null()) {
                node.prefab_link = Some(PrefabLink::from_json(link)?);
            }
            if let Some(sprite) = obj.get("sprite").filter(|v| !v.is_null()) {
                let sprite = sprite.as_object().ok_or_else(|| KeystoneError::invalid("prefab sprite must be a mapping"))?;
                let number = |key: &str, default: f64| -> Result<f64> {
                    match sprite.get(key) {
                        None => Ok(default),
                        Some(Value::Number(n)) => n.as_f64().ok_or_else(|| KeystoneError::invalid(format!("sprite {key} must be finite"))),
                        _ => Err(KeystoneError::invalid(format!("sprite {key} must be finite"))),
                    }
                };
                let color = match sprite.get("color") {
                    Some(Value::Array(items)) if items.len() == 3 => {
                        let v: Result<Vec<f64>> = items.iter().map(|x| x.as_f64()
                            .filter(|n| n.is_finite())
                            .ok_or_else(|| KeystoneError::invalid("sprite color must be finite"))).collect();
                        let v = v?;
                        Vec3::new(v[0], v[1], v[2])
                    }
                    _ => Vec3::new(1.0, 0.9, 0.7),
                };
                node.sprite = Some(Sprite { size: number("size", 1.0)?, color, alpha: number("alpha", 1.0)? });
            }
            if let Some(Value::Array(children)) = obj.get("children") {
                for child in children { node.add_child(build(child)?)?; }
            }
            Ok(node)
        }
        Self::new(name, raw_roots.iter().map(build).collect::<Result<Vec<_>>>()?)
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        write_json_atomic(path, &self.to_json(), false)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        Self::from_json(&read_json(path)?)
    }

    /// Attach fresh copies to a scene, returning the new root nodes.
    pub fn instantiate(
        &self, scene: &mut Scene, parent: Option<&mut Node>, instance: Option<&str>,
    ) -> Result<Vec<Node>> {
        let has_links = self.roots.iter().any(|root| {
            let mut nodes = Vec::new();
            root.traverse(&mut nodes);
            nodes.iter().any(|node| node.prefab_link.is_some())
        });
        let allocated;
        let instance = match instance {
            Some(value) => {
                if value.trim().is_empty() { return Err(KeystoneError::invalid("instance prefix must be non-blank")); }
                if value.contains(':') { return Err(KeystoneError::invalid("instance prefix must not contain ':'")); }
                Some(value)
            }
            None if has_links => { allocated = allocate_instance_prefix(scene, "prefab"); Some(allocated.as_str()) }
            None => None,
        };
        let mut counter = 0usize;
        fn clone_for_instance(node: &Node, inherited: Option<&str>, instance: Option<&str>, counter: &mut usize) -> Result<Node> {
            let link = node.prefab_link.as_ref();
            let effective = match link {
                Some(link) => Some(match inherited {
                    Some(prefix) if !prefix.is_empty() => format!("{prefix}.{}", link.instance),
                    _ => link.instance.clone(),
                }),
                None => inherited.map(str::to_string),
            };
            let new_id = match instance {
                None => String::new(),
                Some(_) if !node.id.is_empty() => format!("{}:{}", effective.as_deref().unwrap_or(""), node.id),
                Some(_) => {
                    *counter += 1;
                    format!("{}:node-{}", effective.as_deref().unwrap_or(""), counter)
                }
            };
            let mut clone = node.clone_tree();
            clone.id = new_id;
            clone.prefab_link = match (link, effective.as_ref()) {
                (Some(link), Some(effective)) => Some(PrefabLink::new(&link.name, effective)?),
                _ => None,
            };
            let children = node.children.iter()
                .map(|child| clone_for_instance(child, effective.as_deref(), instance, counter))
                .collect::<Result<Vec<_>>>()?;
            clone.children = children;
            Ok(clone)
        }
        let mut created = Vec::new();
        for root in &self.roots {
            let clone = clone_for_instance(root, instance, instance, &mut counter)?;
            created.push(clone);
        }
        match parent {
            None => { for clone in &created { scene.add(clone.clone_tree())?; } }
            Some(parent) => { for clone in &created { parent.add_child(clone.clone_tree())?; } }
        }
        Ok(created)
    }

    /// A JSON-safe structural summary for AI clients and tooling.
    pub fn describe(&self) -> Value {
        fn entry(node: &Node) -> Value {
            let children: Vec<Value> = node.children.iter().map(entry).collect();
            json!({
                "id": node.id, "name": node.name,
                "tags": node.tags.iter().collect::<Vec<_>>(),
                "layer": node.layer,
                "prefab_link": node.prefab_link.as_ref().map(PrefabLink::to_json).unwrap_or(Value::Null),
                "components": [],
                "children": children,
            })
        }
        json!({
            "schema": PREFAB_SCHEMA_VERSION,
            "name": self.name,
            "node_count": self.node_count(),
            "nodes": self.roots.iter().map(entry).collect::<Vec<_>>(),
        })
    }
}

fn collect_links(node: &Node, out: &mut Vec<PrefabLink>) {
    if let Some(link) = &node.prefab_link { out.push(link.clone()); }
    for child in &node.children { collect_links(child, out); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Transform;

    fn source_scene() -> Scene {
        let mut scene = Scene::new("demo");
        let mut root = Node::new("root-node").with_id("root-id").unwrap();
        root.transform = Transform::with_position(Vec3::new(1.0, 2.0, 3.0)).unwrap();
        root.add_tag("prefabbed").unwrap();
        root.add_child(Node::new("child").with_id("child-id").unwrap()).unwrap();
        scene.add(root).unwrap();
        scene
    }

    #[test]
    fn capture_and_instantiate_with_prefix() {
        let scene = source_scene();
        let root = scene.find("root-id").unwrap();
        let prefab = Prefab::from_node(root, Some("crate")).unwrap();
        assert_eq!(prefab.node_count(), 2);
        assert_eq!(prefab.roots[0].id, "root-id");
        let mut target = Scene::new("target");
        let created = prefab.instantiate(&mut target, None, Some("set-1")).unwrap();
        assert_eq!(created[0].id, "set-1:root-id");
        assert_eq!(created[0].children[0].id, "set-1:child-id");
        assert!(target.find("set-1:root-id").is_some());
    }

    #[test]
    fn json_round_trip_and_describe() {
        let scene = source_scene();
        let prefab = Prefab::from_scene(&scene, "kit").unwrap();
        let restored = Prefab::from_json(&prefab.to_json()).unwrap();
        assert_eq!(restored, prefab);
        assert_eq!(restored.describe()["node_count"], 2);
        assert!(Prefab::from_json(&json!({"name": "x", "roots": []})).is_err());
    }

    #[test]
    fn rejects_self_references_and_duplicate_ids() {
        let mut node = Node::new("root").with_id("a").unwrap();
        node.prefab_link = Some(PrefabLink::new("self", "x").unwrap());
        assert!(Prefab::new("self", vec![node]).is_err());
        let first = Node::new("one").with_id("dup").unwrap();
        let second = Node::new("two").with_id("dup").unwrap();
        assert!(Prefab::new("kit", vec![first, second]).is_err());
        assert!(Prefab::new("", vec![Node::new("x")]).is_err());
    }
}
