//! Scene graph: hierarchical transforms, identity, tags, components, camera.
//! Port of `keystone.scene` (Rust ownership replaces Python parent pointers).

use crate::camera::PerspectiveCamera;
use crate::error::{KeystoneError, Result};
use crate::geometry::{Material, MeshData};
use crate::math3d::{Mat4, Quat, Vec3};
use serde_json::{json, Value};
use std::any::{Any, TypeId};
use std::collections::{BTreeSet, HashMap};

/// Reserved layer for camera-relative content (depth-cleared, culling-exempt).
pub const OVERLAY_LAYER: &str = "overlay";

/// Translation, rotation and non-uniform scale composed as `T * R * S`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl Transform {
    pub fn new(position: Vec3, rotation: Quat, scale: Vec3) -> Result<Self> {
        position.require_finite("transform position")?;
        scale.require_finite("transform scale")?;
        rotation.require_finite("transform rotation")?;
        Ok(Self { position, rotation, scale })
    }

    pub fn with_position(position: Vec3) -> Result<Self> {
        Self::new(position, Quat::IDENTITY, Vec3::ONE)
    }

    pub fn matrix(&self) -> Result<Mat4> {
        Ok(Mat4::translation(self.position.x, self.position.y, self.position.z)
            * self.rotation.to_mat4()?
            * Mat4::scale(self.scale.x, self.scale.y, self.scale.z))
    }

    pub fn to_json(&self) -> Value {
        json!({
            "position": self.position.as_array(),
            "rotation": [self.rotation.w, self.rotation.x, self.rotation.y, self.rotation.z],
            "scale": self.scale.as_array(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("transform must be a mapping"))?;
        let vec = |key: &str| -> Result<Vec3> {
            let arr = obj.get(key).and_then(Value::as_array).ok_or_else(|| {
                KeystoneError::invalid(format!("transform {key} must be a 3-element array"))
            })?;
            if arr.len() != 3 {
                return Err(KeystoneError::invalid(format!("transform {key} must be a 3-element array")));
            }
            Ok(Vec3::new(finite(&arr[0], key)?, finite(&arr[1], key)?, finite(&arr[2], key)?))
        };
        let rot = obj.get("rotation").and_then(Value::as_array).ok_or_else(|| {
            KeystoneError::invalid("transform rotation must be a 4-element array")
        })?;
        if rot.len() != 4 {
            return Err(KeystoneError::invalid("transform rotation must be a 4-element array"));
        }
        let quat = Quat::new(
            finite(&rot[0], "rotation")?, finite(&rot[1], "rotation")?,
            finite(&rot[2], "rotation")?, finite(&rot[3], "rotation")?,
        );
        Self::new(vec("position")?, quat, vec("scale")?)
    }
}

fn finite(value: &Value, label: &str) -> Result<f64> {
    match value {
        Value::Number(n) => n.as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| KeystoneError::invalid(format!("{label} must be finite"))),
        _ => Err(KeystoneError::invalid(format!("{label} must be a real number"))),
    }
}

/// Editor-facing link from a scene node to the prefab instance it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefabLink {
    pub name: String,
    pub instance: String,
}

impl PrefabLink {
    pub fn new(name: &str, instance: &str) -> Result<Self> {
        if name.trim().is_empty() { return Err(KeystoneError::invalid("prefab link name must be non-blank")); }
        if instance.trim().is_empty() { return Err(KeystoneError::invalid("prefab link instance must be non-blank")); }
        if instance.contains(':') { return Err(KeystoneError::invalid("prefab link instance must not contain ':'")); }
        Ok(Self { name: name.to_string(), instance: instance.to_string() })
    }

    pub fn to_json(&self) -> Value {
        json!({"name": self.name, "instance": self.instance})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("prefab link must be a mapping"))?;
        if let Some(key) = obj.keys().find(|key| key.as_str() != "name" && key.as_str() != "instance") {
            return Err(KeystoneError::invalid(format!("prefab link has unknown fields: {key}")));
        }
        let name = obj.get("name").and_then(Value::as_str).unwrap_or("");
        let instance = obj.get("instance").and_then(Value::as_str).unwrap_or("");
        Self::new(name, instance)
    }
}

/// Editor-facing metadata for one additively loaded scene container.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneGroup {
    pub name: String,
    pub camera: Option<Value>,
    pub environment: Option<Value>,
}

impl SceneGroup {
    pub fn new(name: &str) -> Result<Self> {
        if name.trim().is_empty() { return Err(KeystoneError::invalid("scene group name must be non-blank")); }
        Ok(Self { name: name.to_string(), camera: None, environment: None })
    }

    pub fn to_json(&self) -> Value {
        let mut data = json!({"name": self.name});
        if let Some(camera) = &self.camera { data["camera"] = camera.clone(); }
        if let Some(environment) = &self.environment { data["environment"] = environment.clone(); }
        data
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("scene group must be a mapping"))?;
        if let Some(key) = obj.keys().find(|key| key.as_str() != "name" && key.as_str() != "camera" && key.as_str() != "environment") {
            return Err(KeystoneError::invalid(format!("scene group has unknown fields: {key}")));
        }
        let mut group = Self::new(obj.get("name").and_then(Value::as_str).unwrap_or(""))?;
        group.camera = obj.get("camera").filter(|v| !v.is_null()).cloned();
        group.environment = obj.get("environment").filter(|v| !v.is_null()).cloned();
        Ok(group)
    }
}

/// A direction the light travels, plus linear color and intensity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DirectionalLight {
    pub direction: Vec3,
    pub color: Vec3,
    pub intensity: f64,
}

impl Default for DirectionalLight {
    fn default() -> Self {
        Self {
            direction: Vec3::new(-0.4, -1.0, -0.6),
            color: Vec3::new(1.0, 0.97, 0.9),
            intensity: 1.0,
        }
    }
}

impl DirectionalLight {
    pub fn new(direction: Vec3, color: Vec3, intensity: f64) -> Result<Self> {
        direction.require_finite("directional light direction")?;
        color.require_finite("directional light color")?;
        if direction.length_squared() < 1e-12 { return Err(KeystoneError::invalid("directional light needs a non-zero direction")); }
        if !intensity.is_finite() || intensity < 0.0 { return Err(KeystoneError::invalid("light intensity must be finite and non-negative")); }
        Ok(Self { direction, color, intensity })
    }

    pub fn to_json(&self) -> Value {
        json!({"direction": self.direction.as_array(), "color": self.color.as_array(), "intensity": self.intensity})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("light must be a mapping"))?;
        let vec = |key: &str, default: Vec3| -> Result<Vec3> {
            match obj.get(key) {
                None => Ok(default),
                Some(Value::Array(items)) if items.len() == 3 => {
                    let values: Result<Vec<f64>> = items.iter().map(|v| v.as_f64()
                        .filter(|n| n.is_finite())
                        .ok_or_else(|| KeystoneError::invalid(format!("light {key} must be finite")))).collect();
                    let v = values?;
                    Ok(Vec3::new(v[0], v[1], v[2]))
                }
                _ => Err(KeystoneError::invalid(format!("light {key} must have three values"))),
            }
        };
        let intensity = match obj.get("intensity") {
            None => 1.0,
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            _ => return Err(KeystoneError::invalid("light intensity must be a number")),
        };
        Self::new(vec("direction", Self::default().direction)?, vec("color", Self::default().color)?, intensity)
    }
}

/// A local light with quadratic falloff.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointLight {
    pub position: Vec3,
    pub color: Vec3,
    pub intensity: f64,
    pub radius: f64,
}

impl Default for PointLight {
    fn default() -> Self {
        Self { position: Vec3::ZERO, color: Vec3::new(1.0, 0.8, 0.5), intensity: 1.0, radius: 10.0 }
    }
}

impl PointLight {
    pub fn new(position: Vec3, color: Vec3, intensity: f64, radius: f64) -> Result<Self> {
        position.require_finite("point light position")?;
        color.require_finite("point light color")?;
        if !intensity.is_finite() || intensity < 0.0 { return Err(KeystoneError::invalid("point light intensity must be finite and non-negative")); }
        if !radius.is_finite() || radius <= 0.0 { return Err(KeystoneError::invalid("point light radius must be positive")); }
        Ok(Self { position, color, intensity, radius })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "position": self.position.as_array(), "color": self.color.as_array(),
            "intensity": self.intensity, "radius": self.radius,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("point light must be a mapping"))?;
        let vec = |key: &str, default: Vec3| -> Result<Vec3> {
            match obj.get(key) {
                None => Ok(default),
                Some(Value::Array(items)) if items.len() == 3 => {
                    let values: Result<Vec<f64>> = items.iter().map(|v| v.as_f64()
                        .filter(|n| n.is_finite())
                        .ok_or_else(|| KeystoneError::invalid(format!("point light {key} must be finite")))).collect();
                    let v = values?;
                    Ok(Vec3::new(v[0], v[1], v[2]))
                }
                _ => Err(KeystoneError::invalid(format!("point light {key} must have three values"))),
            }
        };
        let number = |key: &str, default: f64| -> Result<f64> {
            match obj.get(key) {
                None => Ok(default),
                Some(Value::Number(n)) => n.as_f64().ok_or_else(|| KeystoneError::invalid(format!("point light {key} must be finite"))),
                _ => Err(KeystoneError::invalid(format!("point light {key} must be finite"))),
            }
        };
        Self::new(vec("position", Self::default().position)?, vec("color", Self::default().color)?,
            number("intensity", 1.0)?, number("radius", 10.0)?)
    }
}

/// Simple boolean render settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Toggle {
    pub enabled: bool,
}

impl Default for Toggle { fn default() -> Self { Self { enabled: true } } }

/// Deterministic post color grade settings.
#[derive(Debug, Clone, PartialEq)]
pub struct PostSettings {
    pub enabled: bool,
    pub tone: String,
    pub exposure: f64,
    pub vignette: f64,
    pub anti_alias: String,
}

impl Default for PostSettings {
    fn default() -> Self {
        Self { enabled: true, tone: "none".to_string(), exposure: 1.12, vignette: 0.28, anti_alias: "none".to_string() }
    }
}

impl PostSettings {
    pub fn new(enabled: bool, tone: &str, exposure: f64, vignette: f64, anti_alias: &str) -> Result<Self> {
        if !matches!(tone, "none" | "reinhard" | "aces") { return Err(KeystoneError::invalid("post tone must be one of none, reinhard, aces")); }
        if !matches!(anti_alias, "none" | "fxaa") { return Err(KeystoneError::invalid("post anti_alias must be one of none, fxaa")); }
        if !exposure.is_finite() || exposure < 0.0 { return Err(KeystoneError::invalid("post exposure must be finite and non-negative")); }
        if !vignette.is_finite() || !(0.0..=1.0).contains(&vignette) { return Err(KeystoneError::invalid("post vignette must be within [0, 1]")); }
        Ok(Self { enabled, tone: tone.to_string(), exposure, vignette, anti_alias: anti_alias.to_string() })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "enabled": self.enabled, "tone": self.tone, "exposure": self.exposure,
            "vignette": self.vignette, "anti_alias": self.anti_alias,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("post must be a mapping"))?;
        let string = |key: &str, default: &str| -> Result<String> {
            match obj.get(key) {
                None => Ok(default.to_string()),
                Some(Value::String(s)) => Ok(s.clone()),
                _ => Err(KeystoneError::invalid(format!("post {key} must be a string"))),
            }
        };
        let number = |key: &str, default: f64| -> Result<f64> {
            match obj.get(key) {
                None => Ok(default),
                Some(Value::Number(n)) => n.as_f64().ok_or_else(|| KeystoneError::invalid(format!("post {key} must be finite"))),
                _ => Err(KeystoneError::invalid(format!("post {key} must be finite"))),
            }
        };
        Self::new(
            obj.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            &string("tone", "none")?, number("exposure", 1.12)?,
            number("vignette", 0.28)?, &string("anti_alias", "none")?,
        )
    }
}

/// A billboard sprite payload attached to a node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub size: f64,
    pub color: Vec3,
    pub alpha: f64,
}

impl Default for Sprite {
    fn default() -> Self {
        Self { size: 1.0, color: Vec3::new(1.0, 0.9, 0.7), alpha: 1.0 }
    }
}

/// A named transform node with identity, tags, components and children.
pub struct Node {
    pub id: String,
    pub name: String,
    pub transform: Transform,
    pub visible: bool,
    pub layer: String,
    pub tags: BTreeSet<String>,
    pub mesh: Option<MeshData>,
    pub material: Option<Material>,
    pub sprite: Option<Sprite>,
    pub children: Vec<Node>,
    pub prefab_link: Option<PrefabLink>,
    pub prefab_base: Option<Value>,
    pub scene_group: Option<SceneGroup>,
    components: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
}

impl Clone for Node {
    fn clone(&self) -> Self { self.clone_tree() }
}

impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.name == other.name && self.transform == other.transform
            && self.visible == other.visible && self.layer == other.layer && self.tags == other.tags
            && self.mesh == other.mesh && self.material == other.material
            && self.sprite == other.sprite && self.prefab_link == other.prefab_link
            && self.prefab_base == other.prefab_base && self.scene_group == other.scene_group
            && self.children == other.children
    }
}

impl std::fmt::Debug for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Node")
            .field("id", &self.id).field("name", &self.name)
            .field("transform", &self.transform).field("visible", &self.visible)
            .field("layer", &self.layer).field("tags", &self.tags)
            .field("children", &self.children.len())
            .finish()
    }
}

impl Node {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: String::new(), name: name.into(), transform: Transform::default(),
            visible: true, layer: "default".to_string(), tags: BTreeSet::new(),
            mesh: None, material: None, sprite: None, children: Vec::new(),
            prefab_link: None, prefab_base: None, scene_group: None,
            components: HashMap::new(),
        }
    }

    pub fn with_id(mut self, id: impl Into<String>) -> Result<Self> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(KeystoneError::invalid("node id must not be blank"));
        }
        self.id = id;
        Ok(self)
    }

    pub fn with_transform(mut self, transform: Transform) -> Self {
        self.transform = transform;
        self
    }

    pub fn with_mesh(mut self, mesh: MeshData) -> Self {
        self.mesh = Some(mesh);
        self
    }

    pub fn with_material(mut self, material: Material) -> Self {
        self.material = Some(material);
        self
    }

    pub fn with_sprite(mut self, sprite: Sprite) -> Self {
        self.sprite = Some(sprite);
        self
    }

    pub fn with_layer(mut self, layer: impl Into<String>) -> Result<Self> {
        let layer = layer.into();
        if layer.is_empty() {
            return Err(KeystoneError::invalid("node layer must be a non-empty string"));
        }
        self.layer = layer;
        Ok(self)
    }

    pub fn add_child(&mut self, child: Node) -> Result<()> {
        if !child.id.is_empty() && self.find_by_id(&child.id).is_some() {
            return Err(KeystoneError::invalid("child subtree has a duplicate node id"));
        }
        self.children.push(child);
        Ok(())
    }

    /// Deep structural clone (components are opaque Rust values and are not cloned).
    pub fn clone_tree(&self) -> Node {
        Node {
            id: self.id.clone(),
            name: self.name.clone(),
            transform: self.transform,
            visible: self.visible,
            layer: self.layer.clone(),
            tags: self.tags.clone(),
            mesh: self.mesh.clone(),
            material: self.material,
            sprite: self.sprite,
            children: self.children.iter().map(Node::clone_tree).collect(),
            prefab_link: self.prefab_link.clone(),
            prefab_base: self.prefab_base.clone(),
            scene_group: self.scene_group.clone(),
            components: HashMap::new(),
        }
    }

    pub fn remove_child(&mut self, id: &str) -> Option<Node> {
        let position = self.children.iter().position(|child| child.id == id)?;
        Some(self.children.remove(position))
    }

    pub fn add_tag(&mut self, tag: impl Into<String>) -> Result<()> {
        let tag = tag.into();
        if tag.is_empty() {
            return Err(KeystoneError::invalid("tags must be non-empty strings"));
        }
        self.tags.insert(tag);
        Ok(())
    }

    pub fn remove_tag(&mut self, tag: &str) {
        self.tags.remove(tag);
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.contains(tag)
    }

    pub fn add_component<T: 'static + Send + Sync>(&mut self, component: T) {
        self.components.insert(TypeId::of::<T>(), Box::new(component));
    }

    pub fn get_component<T: 'static + Send + Sync>(&self) -> Option<&T> {
        self.components.get(&TypeId::of::<T>())
            .and_then(|boxed| boxed.downcast_ref::<T>())
    }

    pub fn get_component_mut<T: 'static + Send + Sync>(&mut self) -> Option<&mut T> {
        self.components.get_mut(&TypeId::of::<T>())
            .and_then(|boxed| boxed.downcast_mut::<T>())
    }

    pub fn has_component<T: 'static + Send + Sync>(&self) -> bool {
        self.components.contains_key(&TypeId::of::<T>())
    }

    pub fn remove_component<T: 'static + Send + Sync>(&mut self) -> Option<T> {
        self.components.remove(&TypeId::of::<T>())
            .and_then(|boxed| boxed.downcast::<T>().ok())
            .map(|boxed| *boxed)
    }

    /// Compose this node's local transform with the supplied parent world matrix.
    pub fn world_matrix(&self, parent: Mat4) -> Result<Mat4> {
        Ok(parent * self.transform.matrix()?)
    }

    /// Depth-first traversal of this subtree (self first).
    pub fn traverse<'a>(&'a self, out: &mut Vec<&'a Node>) {
        out.push(self);
        for child in &self.children {
            child.traverse(out);
        }
    }

    pub fn find_by_id(&self, id: &str) -> Option<&Node> {
        if self.id == id { return Some(self); }
        self.children.iter().find_map(|child| child.find_by_id(id))
    }

    pub fn find_by_name(&self, name: &str) -> Option<&Node> {
        if self.name == name { return Some(self); }
        self.children.iter().find_map(|child| child.find_by_name(name))
    }

    pub fn find_by_id_mut(&mut self, id: &str) -> Option<&mut Node> {
        if self.id == id { return Some(self); }
        self.children.iter_mut().find_map(|child| child.find_by_id_mut(id))
    }

    pub fn find_by_name_mut(&mut self, name: &str) -> Option<&mut Node> {
        if self.name == name { return Some(self); }
        self.children.iter_mut().find_map(|child| child.find_by_name_mut(name))
    }

    pub fn find_by_tag(&self, tag: &str) -> Vec<&Node> {
        let mut nodes = Vec::new();
        let mut all = Vec::new();
        self.traverse(&mut all);
        for node in all {
            if node.has_tag(tag) { nodes.push(node); }
        }
        nodes
    }

    /// Validate that the subtree has no duplicate non-empty ids.
    pub fn validate_ids(&self) -> Result<()> {
        let mut all = Vec::new();
        self.traverse(&mut all);
        let mut seen = BTreeSet::new();
        for node in all {
            if !node.id.is_empty() && !seen.insert(node.id.clone()) {
                return Err(KeystoneError::invalid(format!("duplicate node id: {}", node.id)));
            }
        }
        Ok(())
    }

    /// Serialize the structural portion of the subtree (components are opaque).
    pub fn to_json(&self) -> Value {
        let children: Vec<Value> = self.children.iter().map(Node::to_json).collect();
        json!({
            "id": self.id,
            "name": self.name,
            "transform": self.transform.to_json(),
            "visible": self.visible,
            "layer": self.layer,
            "tags": self.tags.iter().collect::<Vec<_>>(),
            "mesh": self.mesh.as_ref().map(|mesh| json!({
                "vertices": mesh.vertex_count(),
                "triangles": mesh.triangle_count(),
            })).unwrap_or(Value::Null),
            "material": self.material.map(|material| json!({
                "color": material.color.as_array(),
                "roughness": material.roughness,
            })).unwrap_or(Value::Null),
            "material_full": self.material.map(|material| {
                let mut full = json!({
                    "color": material.color.as_array(),
                    "specular": material.specular,
                    "shininess": material.shininess,
                    "checker_scale": material.checker_scale,
                    "metallic": material.metallic,
                    "roughness": material.roughness,
                    "emissive": material.emissive.as_array(),
                });
                if material.opacity != 1.0 {
                    full["opacity"] = json!(material.opacity);
                }
                full
            }).unwrap_or(Value::Null),
            "mesh_data": self.mesh.as_ref().map(MeshData::to_full_json).unwrap_or(Value::Null),
            "sprite": self.sprite.map(|sprite| json!({
                "size": sprite.size,
                "color": sprite.color.as_array(),
                "alpha": sprite.alpha,
            })).unwrap_or(Value::Null),
            "prefab_link": self.prefab_link.as_ref().map(PrefabLink::to_json).unwrap_or(Value::Null),
            "prefab_base": self.prefab_base.clone().unwrap_or(Value::Null),
            "scene_group": self.scene_group.as_ref().map(SceneGroup::to_json).unwrap_or(Value::Null),
            "children": children,
        })
    }

    /// Parse a node produced by `to_json`, including full mesh/material data.
    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let name = value.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let transform = value.get("transform")
            .ok_or_else(|| KeystoneError::invalid("node needs a transform"))?;
        let transform = Transform::from_json(transform)?;
        let visible = value.get("visible").and_then(Value::as_bool).unwrap_or(true);
        let layer = value.get("layer").and_then(Value::as_str).unwrap_or("default").to_string();
        let tags = value.get("tags").and_then(Value::as_array)
            .map(|entries| entries.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();

        let mesh = value.get("mesh_data").filter(|value| !value.is_null())
            .map(MeshData::from_full_json).transpose()?;
        let material = match value.get("material_full").filter(|value| !value.is_null()) {
            Some(full) => {
                let number = |key: &str| -> Result<f64> {
                    full.get(key).and_then(Value::as_f64)
                        .ok_or_else(|| KeystoneError::invalid(format!("material {key} must be a number")))
                };
                let opacity = match full.get("opacity") {
                    None => 1.0,
                    Some(value) => value.as_f64().filter(|number| number.is_finite())
                        .ok_or_else(|| KeystoneError::invalid("material opacity must be a finite number"))?,
                };
                Some(Material::new(
                    vec3_from(full, "color")?,
                    number("specular")?, number("shininess")?, number("checker_scale")?,
                    number("metallic")?, number("roughness")?, vec3_from(full, "emissive")?,
                )?.with_opacity(opacity)?)
            }
            None => None,
        };
        let sprite = match value.get("sprite").filter(|value| !value.is_null()) {
            Some(sprite) => Some(Sprite {
                size: sprite.get("size").and_then(Value::as_f64).unwrap_or(1.0),
                color: vec3_from(sprite, "color")?,
                alpha: sprite.get("alpha").and_then(Value::as_f64).unwrap_or(1.0),
            }),
            None => None,
        };
        let prefab_link = value.get("prefab_link").filter(|value| !value.is_null())
            .map(|value| PrefabLink::from_json(value)).transpose()?;
        let prefab_base = value.get("prefab_base").filter(|value| !value.is_null()).cloned();
        let scene_group = value.get("scene_group").filter(|value| !value.is_null())
            .map(|value| SceneGroup::from_json(value)).transpose()?;
        let children = value.get("children").and_then(Value::as_array)
            .map(|entries| entries.iter().map(Self::from_json).collect::<Result<Vec<_>>>())
            .transpose()?.unwrap_or_default();

        let node = Self {
            id, name, transform, visible, layer, tags,
            mesh, material, sprite,
            children, prefab_link, prefab_base, scene_group,
            components: std::collections::HashMap::new(),
        };
        node.validate_ids()?;
        Ok(node)
    }
}

/// Read a 3-number vector from an arbitrary object field.
fn vec3_from(value: &Value, key: &str) -> Result<Vec3> {
    let parts = value.get(key).and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid(format!("{key} must be an array")))?;
    if parts.len() != 3 { return Err(KeystoneError::invalid(format!("{key} needs three numbers"))); }
    Ok(Vec3::new(
        parts[0].as_f64().ok_or_else(|| KeystoneError::invalid("vector needs finite numbers"))?,
        parts[1].as_f64().ok_or_else(|| KeystoneError::invalid("vector needs finite numbers"))?,
        parts[2].as_f64().ok_or_else(|| KeystoneError::invalid("vector needs finite numbers"))?,
    ))
}

/// A camera in the scene: eye/target/up plus a perspective projection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov_y_degrees: f64,
    pub aspect: f64,
    pub near: f64,
    pub far: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: Vec3::new(0.0, 0.0, 5.0), target: Vec3::ZERO, up: Vec3::UP,
            fov_y_degrees: 60.0, aspect: 16.0 / 9.0, near: 0.1, far: 100.0,
        }
    }
}

impl Camera {
    pub fn view(&self) -> Result<Mat4> {
        Mat4::look_at(self.position, self.target, self.up)
    }

    pub fn projection(&self) -> Result<Mat4> {
        Mat4::perspective(self.fov_y_degrees, self.aspect, self.near, self.far)
    }
}

/// A scene graph with identity allocation, camera, lights and atmosphere.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub name: String,
    pub root: Node,
    pub camera: PerspectiveCamera,
    pub light: DirectionalLight,
    pub point_lights: Vec<PointLight>,
    pub shadow: Toggle,
    pub color: Toggle,
    pub post: PostSettings,
    pub bloom: Toggle,
    pub sprite_settings: Toggle,
    pub culling: Toggle,
    pub ambient: Vec3,
    pub background: Vec3,
    pub sky: Vec3,
    pub fog_density: f64,
    /// Ground-plane height used by the shadow receiver pass.
    pub shadow_ground_y: f64,
    pub next_id: u64,
}

impl Default for Scene {
    fn default() -> Self {
        let mut root = Node::new("");
        root.id = "root".to_string();
        Self {
            name: String::new(), root,
            camera: PerspectiveCamera::default(), light: DirectionalLight::default(),
            point_lights: Vec::new(), shadow: Toggle::default(), color: Toggle::default(),
            post: PostSettings::default(), bloom: Toggle::default(),
            sprite_settings: Toggle::default(), culling: Toggle::default(),
            ambient: Vec3::new(0.16, 0.17, 0.2),
            background: Vec3::new(0.045, 0.055, 0.075),
            sky: Vec3::new(0.01, 0.015, 0.04),
            fog_density: 0.012, shadow_ground_y: -0.6, next_id: 1,
        }
    }
}

impl Scene {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), ..Self::default() }
    }

    pub fn add(&mut self, node: Node) -> Result<()> {
        self.root.add_child(node)
    }

    pub fn find(&self, id: &str) -> Option<&Node> {
        self.root.find_by_id(id)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.root.find_by_id_mut(id)
    }

    pub fn nodes(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        self.root.traverse(&mut out);
        out
    }

    pub fn point_light(&self) -> Option<PointLight> { self.point_lights.first().copied() }

    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "root": self.root.to_json(),
            "camera": {
                "position": self.camera.position.as_array(),
                "yaw": self.camera.yaw,
                "pitch": self.camera.pitch,
                "fov_y": self.camera.fov_y,
                "near": self.camera.near,
                "far": self.camera.far,
            },
            "environment": {
                "ambient": self.ambient.as_array(),
                "background": self.background.as_array(),
                "sky": self.sky.as_array(),
                "fog_density": self.fog_density,
                "light": self.light.to_json(),
                "point_lights": self.point_lights.iter().map(PointLight::to_json).collect::<Vec<_>>(),
            },
        })
    }

    /// Parse a scene produced by `to_json`, restoring structural nodes, full
    /// mesh/material data, camera and environment. Toggles not present in the
    /// structural payload keep their defaults, so no hidden state leaks into
    /// the serialized contract.
    pub fn from_json(value: &Value) -> Result<Self> {
        let name = value.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let root = value.get("root")
            .ok_or_else(|| KeystoneError::invalid("scene needs a root node"))
            .and_then(Node::from_json)?;
        let camera_value = value.get("camera").ok_or_else(|| KeystoneError::invalid("scene needs a camera"))?;
        let camera = crate::camera::PerspectiveCamera {
            position: vec3_from(camera_value, "position")?,
            yaw: camera_value.get("yaw").and_then(Value::as_f64).unwrap_or(0.0),
            pitch: camera_value.get("pitch").and_then(Value::as_f64).unwrap_or(0.0),
            fov_y: camera_value.get("fov_y").and_then(Value::as_f64).unwrap_or(60.0),
            near: camera_value.get("near").and_then(Value::as_f64).unwrap_or(0.1),
            far: camera_value.get("far").and_then(Value::as_f64).unwrap_or(1000.0),
        };
        let environment = value.get("environment")
            .ok_or_else(|| KeystoneError::invalid("scene needs an environment"))?;
        let light = environment.get("light")
            .ok_or_else(|| KeystoneError::invalid("environment needs a light"))?;
        let light = DirectionalLight::from_json(light)?;
        let point_lights = environment.get("point_lights").and_then(Value::as_array)
            .map(|entries| entries.iter().map(|entry| PointLight::from_json(entry)).collect::<Result<Vec<_>>>())
            .transpose()?.unwrap_or_default();
        let mut scene = Self {
            name, root, camera, light, point_lights,
            ..Self::default()
        };
        scene.ambient = vec3_from(environment, "ambient")?;
        scene.background = vec3_from(environment, "background")?;
        scene.sky = vec3_from(environment, "sky")?;
        scene.fog_density = environment.get("fog_density").and_then(Value::as_f64).unwrap_or(0.012);
        scene.next_id = scene.nodes().iter().filter_map(|node| {
            node.id.strip_prefix("node-").and_then(|value| value.parse::<u64>().ok())
        }).max().unwrap_or(0) + 1;
        scene.root.validate_ids()?;
        Ok(scene)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_json_round_trip_preserves_structure_and_geometry() {
        let mut scene = Scene::new("roundtrip");
        let mut cube = Node::new("cube").with_id("cube-1").unwrap()
            .with_transform(Transform::with_position(Vec3::new(1.0, 2.0, 3.0)).unwrap());
        cube.mesh = Some(crate::primitives::cube_default());
        cube.material = Some(Material::new(
            Vec3::new(0.2, 0.4, 0.6), 0.5, 16.0, 0.0, 0.25, 0.4, Vec3::ZERO,
        ).unwrap());
        let mut child = Node::new("child").with_id("child-1").unwrap();
        child.sprite = Some(Sprite { size: 2.5, color: Vec3::new(1.0, 0.5, 0.25), alpha: 0.75 });
        cube.add_child(child).unwrap();
        scene.add(cube).unwrap();
        scene.camera.yaw = 0.4;
        scene.camera.fov_y = 75.0;
        scene.ambient = Vec3::new(0.3, 0.2, 0.1);
        scene.point_lights.push(PointLight::new(
            Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.9, 0.8, 0.7), 2.0, 15.0,
        ).unwrap());

        let encoded = scene.to_json();
        let decoded = Scene::from_json(&encoded).unwrap();
        assert_eq!(decoded.to_json(), encoded, "scene JSON must round-trip exactly");
        assert_eq!(decoded.find("cube-1").unwrap().mesh.as_ref().unwrap().triangle_count(), 12);
        assert_eq!(decoded.find("child-1").unwrap().sprite.unwrap().size, 2.5);
        assert_eq!(decoded.nodes().len(), scene.nodes().len());
        assert_eq!(decoded.point_lights.len(), 1);
        assert_eq!(decoded.camera.fov_y, 75.0);
    }

    #[test]
    fn malformed_scene_json_is_rejected() {
        assert!(Scene::from_json(&json!({"name": "x"})).is_err());
        let mut bad = Scene::new("bad").to_json();
        bad["root"]["transform"] = json!({"broken": true});
        assert!(Scene::from_json(&bad).is_err());
    }

    #[derive(Debug, PartialEq)]
    struct Health(i32);

    #[test]
    fn transform_composes_translation_rotation_scale() {
        let t = Transform::new(
            Vec3::new(1.0, 0.0, 0.0),
            Quat::from_axis_angle(Vec3::UP, std::f64::consts::FRAC_PI_2).unwrap(),
            Vec3::new(2.0, 2.0, 2.0),
        ).unwrap();
        let point = t.matrix().unwrap().transform_point(Vec3::RIGHT).unwrap();
        assert!((point.x - 1.0).abs() < 1e-9);
        assert!(point.z < -1.9);
    }

    #[test]
    fn scene_tree_lookup_tags_and_components() {
        let mut scene = Scene::new("demo");
        let mut cube = Node::new("cube").with_id("cube-1").unwrap();
        cube.add_tag("dynamic").unwrap();
        cube.add_component(Health(10));
        let mut child = Node::new("child").with_id("child-1").unwrap();
        child.transform = Transform::with_position(Vec3::new(1.0, 0.0, 0.0)).unwrap();
        cube.add_child(child).unwrap();
        scene.add(cube).unwrap();

        assert!(scene.root.validate_ids().is_ok());
        assert_eq!(scene.find("child-1").unwrap().name, "child");
        assert_eq!(scene.root.find_by_tag("dynamic").len(), 1);
        let node = scene.find_mut("cube-1").unwrap();
        assert_eq!(node.get_component::<Health>().unwrap(), &Health(10));
        *node.get_component_mut::<Health>().unwrap() = Health(5);
        assert_eq!(node.remove_component::<Health>().unwrap(), Health(5));
        assert!(!node.has_component::<Health>());
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let mut root = Node::new("root");
        root.add_child(Node::new("a").with_id("same").unwrap()).unwrap();
        assert!(root.add_child(Node::new("b").with_id("same").unwrap()).is_err());
    }

    #[test]
    fn camera_view_projection() {
        let cam = Camera::default();
        assert!(cam.view().is_ok());
        let p = cam.projection().unwrap();
        let ndc = p.project_point(Vec3::new(0.0, 0.0, -1.0)).unwrap();
        assert!(ndc.z.abs() <= 1.0);
    }
}
