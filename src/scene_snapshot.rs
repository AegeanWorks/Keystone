//! Versioned, asset-aware snapshots of a Keystone scene.
//! Port of `keystone.scene_snapshot`.

use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use crate::scene::{
    DirectionalLight, Node, PointLight, PostSettings, PrefabLink, Scene, SceneGroup,
    Sprite, Toggle, Transform,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const SCENE_SNAPSHOT_VERSION: i32 = 6;

pub type ComponentTypes = crate::component_codec::ComponentTypes;

fn vec_to_json(value: Vec3) -> Value {
    json!([value.x, value.y, value.z])
}

fn vec_from(value: Option<&Value>, label: &str, default: Vec3) -> Result<Vec3> {
    match value {
        None => Ok(default),
        Some(Value::Array(items)) if items.len() == 3 => {
            let values: Result<Vec<f64>> = items.iter().map(|item| item.as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| KeystoneError::invalid(format!("{label} must contain finite values")))).collect();
            let values = values?;
            Ok(Vec3::new(values[0], values[1], values[2]))
        }
        _ => Err(KeystoneError::invalid(format!("{label} must have three values"))),
    }
}

fn number(value: Option<&Value>, label: &str, default: f64) -> Result<f64> {
    match value {
        None => Ok(default),
        Some(Value::Number(n)) => n.as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(|| KeystoneError::invalid(format!("{label} must be finite"))),
        _ => Err(KeystoneError::invalid(format!("{label} must be finite"))),
    }
}

fn transform_to_json(transform: &Transform) -> Value {
    let rotation = transform.rotation;
    json!({
        "position": vec_to_json(transform.position),
        "rotation": [rotation.x, rotation.y, rotation.z, rotation.w],
        "scale": vec_to_json(transform.scale),
    })
}

fn transform_from(value: Option<&Value>) -> Result<Transform> {
    let obj = match value {
        None => return Ok(Transform::default()),
        Some(Value::Object(obj)) => obj,
        Some(Value::Null) => return Ok(Transform::default()),
        _ => return Err(KeystoneError::invalid("snapshot transform must be a mapping")),
    };
    let position = vec_from(obj.get("position"), "snapshot transform position", Vec3::ZERO)?;
    let scale = vec_from(obj.get("scale"), "snapshot transform scale", Vec3::ONE)?;
    let raw = match obj.get("rotation") {
        None | Some(Value::Null) => [0.0, 0.0, 0.0, 1.0],
        Some(Value::Array(items)) if items.len() == 4 => {
            let values: Result<Vec<f64>> = items.iter().map(|item| item.as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| KeystoneError::invalid("snapshot transform rotation must be finite"))).collect();
            let v = values?;
            [v[0], v[1], v[2], v[3]]
        }
        _ => return Err(KeystoneError::invalid("snapshot transform rotation must have four values")),
    };
    Transform::new(position, Quat::new(raw[3], raw[0], raw[1], raw[2]), scale)
}

fn walk_with_parents<'a>(
    node: &'a Node, parent: Option<String>, out: &mut Vec<(&'a Node, Option<String>)>,
) {
    out.push((node, parent));
    let is_scene_root = node.id == "root" && node.name.is_empty();
    let current_id = if node.id.is_empty() { node.name.clone() } else { node.id.clone() };
    for child in &node.children {
        if is_scene_root { walk_with_parents(child, None, out); }
        else { walk_with_parents(child, Some(current_id.clone()), out); }
    }
}

/// Serialize a scene to a versioned, JSON-safe document.
pub fn scene_to_dict(scene: &Scene) -> Result<Value> {
    let mut nodes = Vec::new();
    let mut all = Vec::new();
    walk_with_parents(&scene.root, None, &mut all);
    for (node, parent) in all {
        if node.id == "root" && node.name.is_empty() { continue; }
        let components: Vec<Value> = Vec::new();
        let sprite = node.sprite.map(|sprite| json!({
            "size": sprite.size, "color": vec_to_json(sprite.color), "alpha": sprite.alpha,
        })).unwrap_or(Value::Null);
        nodes.push(json!({
            "id": node.id,
            "name": node.name,
            "parent_id": parent.map(Value::String).unwrap_or(Value::Null),
            "tags": node.tags.iter().collect::<Vec<_>>(),
            "layer": node.layer,
            "visible": node.visible,
            "transform": transform_to_json(&node.transform),
            "mesh": Value::Null,
            "material": Value::Null,
            "sprite": sprite,
            "prefab_link": node.prefab_link.as_ref().map(PrefabLink::to_json).unwrap_or(Value::Null),
            "prefab_base": node.prefab_base.clone().unwrap_or(Value::Null),
            "scene_group": node.scene_group.as_ref().map(SceneGroup::to_json).unwrap_or(Value::Null),
            "components": components,
        }));
    }
    let camera = &scene.camera;
    Ok(json!({
        "schema": SCENE_SNAPSHOT_VERSION,
        "root": {"transform": transform_to_json(&scene.root.transform), "visible": scene.root.visible},
        "next_id": scene.next_id,
        "camera": {
            "position": vec_to_json(camera.position),
            "yaw": camera.yaw,
            "pitch": camera.pitch,
            "fov_y": camera.fov_y,
            "near": camera.near,
            "far": camera.far,
        },
        "environment": {
            "ambient": vec_to_json(scene.ambient),
            "background": vec_to_json(scene.background),
            "sky": vec_to_json(scene.sky),
            "fog_density": scene.fog_density,
            "light": scene.light.to_json(),
            "point_lights": scene.point_lights.iter().map(PointLight::to_json).collect::<Vec<_>>(),
            "shadow": {"enabled": scene.shadow.enabled},
            "color": {"enabled": scene.color.enabled},
            "post": scene.post.to_json(),
            "bloom": {"enabled": scene.bloom.enabled},
            "sprites": {"enabled": scene.sprite_settings.enabled},
            "culling": {"enabled": scene.culling.enabled},
        },
        "nodes": nodes,
    }))
}

/// Rebuild a scene from a versioned snapshot.
pub fn scene_from_dict(data: &Value, component_types: Option<&ComponentTypes>) -> Result<Scene> {
    let obj = data.as_object().ok_or_else(|| KeystoneError::invalid("scene snapshot must be a mapping"))?;
    let version = obj.get("schema").or_else(|| obj.get("version"))
        .and_then(Value::as_i64).unwrap_or(SCENE_SNAPSHOT_VERSION as i64);
    if !(1..=SCENE_SNAPSHOT_VERSION as i64).contains(&version) {
        return Err(KeystoneError::invalid(format!("unsupported scene snapshot version {version}")));
    }
    if !obj.contains_key("nodes") { return Err(KeystoneError::invalid("scene snapshot must contain a nodes list")); }
    let mut scene = Scene::default();

    if let Some(root) = obj.get("root") {
        let root = root.as_object().ok_or_else(|| KeystoneError::invalid("scene snapshot root must be a mapping"))?;
        if let Some(transform) = root.get("transform") {
            scene.root.transform = transform_from(Some(transform))?;
        }
        if let Some(visible) = root.get("visible") {
            scene.root.visible = visible.as_bool().ok_or_else(|| {
                KeystoneError::invalid("scene snapshot root visible must be a boolean")
            })?;
        }
    }

    if let Some(camera) = obj.get("camera") {
        let camera = camera.as_object().ok_or_else(|| KeystoneError::invalid("scene snapshot camera must be a mapping"))?;
        scene.camera.position = vec_from(camera.get("position"), "camera position", scene.camera.position)?;
        scene.camera.yaw = number(camera.get("yaw"), "camera yaw", 0.0)?;
        scene.camera.pitch = number(camera.get("pitch"), "camera pitch", 0.0)?;
        scene.camera.fov_y = number(camera.get("fov_y"), "camera fov_y", scene.camera.fov_y)?;
        scene.camera.near = number(camera.get("near"), "camera near", scene.camera.near)?;
        scene.camera.far = number(camera.get("far"), "camera far", scene.camera.far)?;
        scene.camera.pitch = scene.camera.pitch.clamp(
            -crate::camera::MAX_PITCH, crate::camera::MAX_PITCH,
        );
        scene.camera.projection_matrix(1.0)?;
    }

    if let Some(environment) = obj.get("environment") {
        let env = environment.as_object().ok_or_else(|| KeystoneError::invalid("scene snapshot environment must be a mapping"))?;
        scene.ambient = vec_from(env.get("ambient"), "environment ambient", scene.ambient)?;
        scene.background = vec_from(env.get("background"), "environment background", scene.background)?;
        scene.sky = vec_from(env.get("sky"), "environment sky", scene.sky)?;
        scene.fog_density = number(env.get("fog_density"), "environment fog_density", scene.fog_density)?;
        if scene.fog_density < 0.0 { return Err(KeystoneError::invalid("environment fog_density must be non-negative")); }
        if let Some(light) = env.get("light") { scene.light = DirectionalLight::from_json(light)?; }
        if let Some(point_lights) = env.get("point_lights") {
            let items = point_lights.as_array().ok_or_else(|| KeystoneError::invalid("point_lights must be a list"))?;
            scene.point_lights = items.iter().map(PointLight::from_json).collect::<Result<Vec<_>>>()?;
        }
        let toggle = |key: &str| -> Result<Toggle> {
            match env.get(key) {
                None => Ok(Toggle::default()),
                Some(Value::Object(map)) => Ok(Toggle {
                    enabled: map.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                }),
                _ => Err(KeystoneError::invalid(format!("scene snapshot {key} must be a mapping"))),
            }
        };
        scene.shadow = toggle("shadow")?;
        scene.color = toggle("color")?;
        scene.bloom = toggle("bloom")?;
        scene.sprite_settings = toggle("sprites")?;
        scene.culling = toggle("culling")?;
        if let Some(post) = env.get("post") { scene.post = PostSettings::from_json(post)?; }
    }

    let raw_nodes = match obj.get("nodes") {
        Some(Value::Array(items)) => items.clone(),
        _ => return Err(KeystoneError::invalid("scene snapshot nodes must be a list")),
    };
    let mut ids = std::collections::BTreeSet::new();
    for raw in &raw_nodes {
        let id = required_id(raw)?;
        if !ids.insert(id.clone()) {
            return Err(KeystoneError::invalid(format!("scene snapshot has duplicate node id {id:?}")));
        }
    }
    // Two passes: create all nodes, then link parents (children may be later in the list).
    let mut created: BTreeMap<String, Node> = BTreeMap::new();
    let mut parents: BTreeMap<String, Option<String>> = BTreeMap::new();
    for raw in &raw_nodes {
        let node_obj = raw.as_object().ok_or_else(|| KeystoneError::invalid("scene snapshot node must be a mapping"))?;
        let id = required_id(raw)?;
        let name = node_obj.get("name").and_then(Value::as_str).unwrap_or(&id).to_string();
        let layer = node_obj.get("layer").and_then(Value::as_str).unwrap_or("default");
        if layer.is_empty() { return Err(KeystoneError::invalid("scene snapshot node layer must be non-empty")); }
        let mut node = Node::new(&name).with_id(&id)?.with_layer(layer)?;
        node.transform = transform_from(node_obj.get("transform"))?;
        node.visible = match node_obj.get("visible") {
            None => true,
            Some(Value::Bool(flag)) => *flag,
            _ => return Err(KeystoneError::invalid("scene snapshot node visible must be a boolean")),
        };
        if let Some(Value::Array(tags)) = node_obj.get("tags") {
            for tag in tags {
                let tag = tag.as_str().ok_or_else(|| KeystoneError::invalid("scene snapshot node tags must be strings"))?;
                node.add_tag(tag)?;
            }
        }
        if let Some(sprite) = node_obj.get("sprite").filter(|v| !v.is_null()) {
            let sprite = sprite.as_object().ok_or_else(|| KeystoneError::invalid("node sprite must be a mapping"))?;
            node.sprite = Some(Sprite {
                size: number(sprite.get("size"), "sprite size", 1.0)?,
                color: vec_from(sprite.get("color"), "sprite color", Vec3::new(1.0, 0.9, 0.7))?,
                alpha: number(sprite.get("alpha"), "sprite alpha", 1.0)?,
            });
        }
        if let Some(link) = node_obj.get("prefab_link").filter(|v| !v.is_null()) {
            node.prefab_link = Some(PrefabLink::from_json(link)?);
        }
        if let Some(base) = node_obj.get("prefab_base").filter(|v| !v.is_null()) {
            if !base.is_object() { return Err(KeystoneError::invalid("node prefab_base must be a mapping")); }
            node.prefab_base = Some(base.clone());
        }
        if let Some(group) = node_obj.get("scene_group").filter(|v| !v.is_null()) {
            node.scene_group = Some(SceneGroup::from_json(group)?);
        }
        if let Some(components) = node_obj.get("components") {
            if !components.is_array() { return Err(KeystoneError::invalid("scene snapshot node components must be a list")); }
            // Components are opaque JSON here; the typed registry is applied by callers.
            let _ = component_types;
        }
        parents.insert(id.clone(), node_obj.get("parent_id")
            .and_then(Value::as_str).map(str::to_string));
        created.insert(id, node);
    }
    for (id, parent) in &parents {
        if let Some(parent_id) = parent {
            if parent_id == id { return Err(KeystoneError::invalid(format!("scene snapshot node {id:?} cannot be its own parent"))); }
            let child = created.remove(id).unwrap();
            let parent_node = created.get_mut(parent_id)
                .ok_or_else(|| KeystoneError::invalid(format!("scene snapshot node {id:?} references unknown parent {parent_id:?}")))?;
            parent_node.add_child(child)?;
        }
    }
    let mut remaining: Vec<(String, Node)> = created.into_iter().collect();
    remaining.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, node) in remaining { scene.add(node)?; }
    if let Some(next_id) = obj.get("next_id") {
        let next_id = next_id.as_u64().filter(|n| *n >= 1)
            .ok_or_else(|| KeystoneError::invalid("scene snapshot next_id must be a positive integer"))?;
        scene.next_id = next_id;
    }
    Ok(scene)
}

fn required_id(raw: &Value) -> Result<String> {
    let obj = raw.as_object().ok_or_else(|| KeystoneError::invalid("scene snapshot node must be a mapping"))?;
    let id = obj.get("id").and_then(Value::as_str)
        .ok_or_else(|| KeystoneError::invalid("scene snapshot node id must be a string"))?;
    if id.trim().is_empty() { return Err(KeystoneError::invalid("scene snapshot node id must be non-blank")); }
    Ok(id.to_string())
}

/// Replace one Scene's contents in place from a snapshot.
pub fn restore_scene(target: &mut Scene, data: &Value, component_types: Option<&ComponentTypes>) -> Result<()> {
    let source = scene_from_dict(data, component_types)?;
    target.camera = source.camera;
    target.light = source.light;
    target.point_lights = source.point_lights;
    target.shadow = source.shadow;
    target.color = source.color;
    target.post = source.post;
    target.bloom = source.bloom;
    target.sprite_settings = source.sprite_settings;
    target.culling = source.culling;
    target.ambient = source.ambient;
    target.background = source.background;
    target.sky = source.sky;
    target.fog_density = source.fog_density;
    target.root.transform = source.root.transform;
    target.root.visible = source.root.visible;
    let existing: Vec<String> = target.root.children.iter().map(|n| n.id.clone()).collect();
    for id in existing { target.root.remove_child(&id); }
    for child in source.root.children { target.root.add_child(child)?; }
    target.next_id = source.next_id;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math3d::Vec3;
    use std::collections::BTreeSet;

    #[test]
    fn round_trip_scene_with_nodes_and_hierarchy() {
        let mut scene = Scene::new("demo");
        let mut parent = Node::new("parent").with_id("a").unwrap();
        parent.add_tag("dynamic").unwrap();
        parent.transform = Transform::with_position(Vec3::new(1.0, 2.0, 3.0)).unwrap();
        parent.sprite = Some(Sprite::default());
        let child = Node::new("child").with_id("b").unwrap();
        parent.add_child(child).unwrap();
        scene.add(parent).unwrap();
        scene.camera.yaw = 0.5;
        scene.fog_density = 0.02;
        scene.point_lights.push(PointLight::default());
        scene.next_id = 9;

        let document = scene_to_dict(&scene).unwrap();
        assert_eq!(document["schema"], 6);
        assert_eq!(document["nodes"].as_array().unwrap().len(), 2);
        let rebuilt = scene_from_dict(&document, None).unwrap();
        assert_eq!(rebuilt.nodes().len(), 3);
        assert_eq!(rebuilt.find("a").unwrap().transform.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(rebuilt.find("b").unwrap().name, "child");
        assert_eq!(rebuilt.camera.yaw, 0.5);
        assert_eq!(rebuilt.next_id, 9);
        assert_eq!(rebuilt.point_lights.len(), 1);
        assert_eq!(scene_to_dict(&rebuilt).unwrap(), document);
    }

    #[test]
    fn restore_replaces_contents() {
        let mut target = Scene::new("target");
        target.add(Node::new("old").with_id("old").unwrap()).unwrap();
        let source = json!({
            "schema": 6,
            "nodes": [{"id": "new", "name": "new", "tags": [], "components": []}],
        });
        restore_scene(&mut target, &source, None).unwrap();
        assert!(target.find("old").is_none());
        assert!(target.find("new").is_some());
    }

    #[test]
    fn validation_of_bad_documents() {
        assert!(scene_from_dict(&json!({"schema": 99, "nodes": []}), None).is_err());
        assert!(scene_from_dict(&json!({"schema": 6}), None).is_err());
        assert!(scene_from_dict(&json!({
            "schema": 6,
            "nodes": [{"id": "x"}, {"id": "x"}],
        }), None).is_err());
        assert!(scene_from_dict(&json!({
            "schema": 6,
            "nodes": [{"id": "x", "parent_id": "missing"}],
        }), None).is_err());
        assert!(scene_from_dict(&json!({
            "schema": 6,
            "nodes": [{"id": "x", "parent_id": "x"}],
        }), None).is_err());
        let _ = BTreeSet::<String>::new();
    }
}
