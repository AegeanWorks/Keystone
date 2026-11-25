//! Declarative material graphs that evaluate to a `Material`.
//! Port of `keystone.material_graph` (texture nodes evaluate but Rust `Material`
//! carries no texture field, so texture inputs are informational).

use crate::error::{KeystoneError, Result};
use crate::geometry::Material;
use crate::math3d::Vec3;
use crate::texture::TextureData;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const NODE_KINDS: &[&str] = &["color", "float", "checker", "texture", "mix", "material", "pbr"];

/// One node: a kind, sorted named parameters and input node ids.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialGraphNode {
    pub id: String,
    pub kind: String,
    pub params: BTreeMap<String, Value>,
    pub inputs: Vec<String>,
}

impl MaterialGraphNode {
    pub fn new(id: &str, kind: &str) -> Result<Self> {
        if id.trim().is_empty() { return Err(KeystoneError::invalid("material graph node id must be non-blank")); }
        if !NODE_KINDS.contains(&kind) { return Err(KeystoneError::invalid(format!("unknown node kind {kind:?}"))); }
        Ok(Self { id: id.to_string(), kind: kind.to_string(), params: BTreeMap::new(), inputs: Vec::new() })
    }

    pub fn param(&self, name: &str) -> Option<&Value> { self.params.get(name) }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "kind": self.kind, "params": self.params, "inputs": self.inputs})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("material graph node must be a mapping"))?;
        let id = obj.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("material graph node id must be a string"))?;
        let kind = obj.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("material graph node kind must be a string"))?;
        let mut node = Self::new(id, kind)?;
        if let Some(Value::Object(map)) = obj.get("params") {
            node.params = map.iter().map(|(key, value)| (key.clone(), value.clone())).collect();
        }
        if let Some(Value::Array(items)) = obj.get("inputs") {
            node.inputs = items.iter().map(|v| v.as_str().map(str::to_string)
                .ok_or_else(|| KeystoneError::invalid("material graph inputs must be strings")))
                .collect::<Result<Vec<_>>>()?;
        }
        Ok(node)
    }
}

fn vec3_from(value: Option<&Value>, fallback: Vec3) -> Result<Vec3> {
    match value {
        None => Ok(fallback),
        Some(Value::Array(items)) if items.len() == 3 => {
            let values: Result<Vec<f64>> = items.iter().map(|v| v.as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| KeystoneError::invalid("material graph color must be finite"))).collect();
            let values = values?;
            Ok(Vec3::new(values[0], values[1], values[2]))
        }
        _ => Err(KeystoneError::invalid("material graph color must have three finite values")),
    }
}

fn number(node: &MaterialGraphNode, name: &str, default: f64) -> Result<f64> {
    match node.param(name) {
        None => Ok(default),
        Some(Value::Number(n)) => n.as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| KeystoneError::invalid(format!("material graph {name} must be finite"))),
        _ => Err(KeystoneError::invalid(format!("material graph {name} must be a number"))),
    }
}

/// An immutable, serializable graph evaluating to a `Material`.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialGraph {
    pub nodes: Vec<MaterialGraphNode>,
    pub output: String,
}

impl MaterialGraph {
    pub fn new(nodes: Vec<MaterialGraphNode>, output: &str) -> Result<Self> {
        let mut nodes = nodes;
        nodes.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Self { nodes, output: output.to_string() })
    }

    pub fn node(&self, id: &str) -> Result<&MaterialGraphNode> {
        self.nodes.iter().find(|node| node.id == id)
            .ok_or_else(|| KeystoneError::invalid(format!("material graph has no node {id:?}")))
    }

    pub fn validate(&self) -> Result<()> {
        if self.nodes.is_empty() { return Err(KeystoneError::invalid("material graph must contain at least one node")); }
        let mut ids = std::collections::BTreeSet::new();
        for node in &self.nodes {
            if !ids.insert(node.id.clone()) { return Err(KeystoneError::invalid("material graph node ids must be unique")); }
            if !NODE_KINDS.contains(&node.kind.as_str()) { return Err(KeystoneError::invalid(format!("unknown node kind {:?}", node.kind))); }
            for input in &node.inputs { self.node(input)?; }
            if node.kind == "mix" && node.inputs.len() < 2 { return Err(KeystoneError::invalid("mix node needs at least two inputs")); }
            if node.kind == "texture" && node.param("asset").is_none() && node.param("name").is_none() {
                return Err(KeystoneError::invalid("texture node needs an asset or name parameter"));
            }
        }
        let output = self.node(&self.output)?;
        if !matches!(output.kind.as_str(), "material" | "pbr") {
            return Err(KeystoneError::invalid("material graph output must be a material or pbr node"));
        }
        let mut state: BTreeMap<&str, u8> = BTreeMap::new();
        fn visit<'a>(id: &'a str, graph: &'a MaterialGraph, state: &mut BTreeMap<&'a str, u8>) -> Result<()> {
            match state.get(id) {
                Some(1) => return Err(KeystoneError::invalid("material graph contains a cycle")),
                Some(2) => return Ok(()),
                _ => {}
            }
            state.insert(id, 1);
            for input in &graph.node(id)?.inputs { visit(input, graph, state)?; }
            state.insert(id, 2);
            Ok(())
        }
        for node in &self.nodes { visit(&node.id, self, &mut state)?; }
        Ok(())
    }

    pub fn to_json(&self) -> Result<Value> {
        self.validate()?;
        Ok(json!({
            "schema": 1,
            "output": self.output,
            "nodes": self.nodes.iter().map(MaterialGraphNode::to_json).collect::<Vec<_>>(),
        }))
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("material graph document must be a mapping"))?;
        let schema = obj.get("schema").and_then(Value::as_i64).unwrap_or(1);
        if schema != 1 { return Err(KeystoneError::invalid(format!("unsupported material graph schema {schema}"))); }
        let raw_nodes = match obj.get("nodes") {
            Some(Value::Array(items)) => items,
            _ => return Err(KeystoneError::invalid("material graph nodes must be a list")),
        };
        let nodes = raw_nodes.iter().map(MaterialGraphNode::from_json).collect::<Result<Vec<_>>>()?;
        let output = obj.get("output").and_then(Value::as_str).unwrap_or("");
        Self::new(nodes, output)
    }

    /// Evaluate the graph and return its Material.
    pub fn evaluate(&self, textures: Option<&BTreeMap<String, TextureData>>) -> Result<Material> {
        self.validate()?;
        let mut state: BTreeMap<&str, u8> = BTreeMap::new();
        let mut order: Vec<String> = Vec::new();
        fn visit<'a>(id: &'a str, graph: &'a MaterialGraph, state: &mut BTreeMap<&'a str, u8>, order: &mut Vec<String>) -> Result<()> {
            if state.get(id) == Some(&2) { return Ok(()); }
            if state.get(id) == Some(&1) { return Err(KeystoneError::invalid("material graph contains a cycle")); }
            state.insert(id, 1);
            for input in &graph.node(id)?.inputs { visit(input, graph, state, order)?; }
            state.insert(id, 2);
            order.push(id.to_string());
            Ok(())
        }
        for node in &self.nodes { visit(&node.id, self, &mut state, &mut order)?; }
        let mut values: BTreeMap<String, EvalValue> = BTreeMap::new();
        for id in order {
            let value = evaluate_node(self.node(&id)?, &values, textures)?;
            values.insert(id, value);
        }
        match values.get(&self.output) {
            Some(EvalValue::Material(material)) => Ok(material.clone()),
            _ => Err(KeystoneError::invalid("material graph output must be a Material")),
        }
    }
}

#[derive(Debug, Clone)]
enum EvalValue {
    Vec(Vec3),
    Float(f64),
    #[allow(dead_code)]
    Texture(TextureData),
    Material(Material),
}

fn evaluate_node(
    node: &MaterialGraphNode, values: &BTreeMap<String, EvalValue>,
    textures: Option<&BTreeMap<String, TextureData>>,
) -> Result<EvalValue> {
    match node.kind.as_str() {
        "color" => {
            let color = vec3_from(node.param("color"), Vec3::ZERO).unwrap_or_else(|_| Vec3::new(
                node.param("r").and_then(Value::as_f64).unwrap_or(0.78),
                node.param("g").and_then(Value::as_f64).unwrap_or(0.78),
                node.param("b").and_then(Value::as_f64).unwrap_or(0.78),
            ));
            Ok(EvalValue::Vec(color))
        }
        "float" => Ok(EvalValue::Float(number(node, "value", 0.0)?)),
        "checker" => {
            let size = number(node, "size", 64.0)? as usize;
            let cell = number(node, "cell", 8.0)? as usize;
            let dark = vec3_from(node.param("dark"), Vec3::new(0.10, 0.12, 0.16))?;
            let light = vec3_from(node.param("light"), Vec3::new(0.18, 0.20, 0.25))?;
            let name = node.param("name").and_then(Value::as_str).unwrap_or("checker");
            Ok(EvalValue::Texture(TextureData::checker(
                size, dark.as_array(), light.as_array(), cell, name,
            )?))
        }
        "texture" => {
            let name = node.param("name").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("texture node needs a name"))?;
            let textures = textures.ok_or_else(|| KeystoneError::invalid("texture node needs a texture map"))?;
            let texture = textures.get(name)
                .ok_or_else(|| KeystoneError::invalid(format!("unknown texture {name:?}")))?;
            Ok(EvalValue::Texture(texture.clone()))
        }
        "mix" => {
            let a = match values.get(&node.inputs[0]) { Some(EvalValue::Vec(v)) => *v, _ => return Err(KeystoneError::invalid("mix inputs must be colors")) };
            let b = match values.get(&node.inputs[1]) { Some(EvalValue::Vec(v)) => *v, _ => return Err(KeystoneError::invalid("mix inputs must be colors")) };
            let mut factor = number(node, "factor", 0.5)?;
            if let Some(id) = node.inputs.get(2) {
                if let Some(EvalValue::Float(value)) = values.get(id) { factor = *value; }
            }
            factor = factor.clamp(0.0, 1.0);
            Ok(EvalValue::Vec(a * (1.0 - factor) + b * factor))
        }
        "material" | "pbr" => {
            let mut color: Option<Vec3> = None;
            let mut emissive: Option<Vec3> = None;
            let mut floats = Vec::new();
            for input in &node.inputs {
                match values.get(input) {
                    Some(EvalValue::Vec(value)) if color.is_none() => color = Some(*value),
                    Some(EvalValue::Vec(value)) if node.kind == "pbr" && emissive.is_none() => emissive = Some(*value),
                    Some(EvalValue::Float(value)) => floats.push(*value),
                    _ => {}
                }
            }
            let color = match color {
                Some(value) => value,
                None => vec3_from(node.param("color"), Vec3::new(0.78, 0.78, 0.82))?,
            };
            let emissive = match emissive {
                Some(value) => value,
                None => vec3_from(node.param("emissive"), Vec3::ZERO)?,
            };
            let specular = floats.first().copied().unwrap_or_else(|| number(node, "specular", 0.35).unwrap_or(0.35));
            let metallic = floats.get(1).copied().unwrap_or_else(|| number(node, "metallic", 0.0).unwrap_or(0.0));
            let roughness = floats.get(2).copied().unwrap_or_else(|| number(node, "roughness", 0.7).unwrap_or(0.7));
            Ok(EvalValue::Material(Material::new(
                color, specular, 64.0, 0.0,
                metallic.clamp(0.0, 1.0), roughness.clamp(0.0, 1.0), emissive,
            )?.with_opacity(number(node, "opacity", 1.0)?)?))
        }
        _ => Err(KeystoneError::invalid("unknown material graph node kind")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_evaluates_graph() {
        let mut red = MaterialGraphNode::new("red", "color").unwrap();
        red.params.insert("color".to_string(), json!([0.9, 0.2, 0.2]));
        let mut blue = MaterialGraphNode::new("blue", "color").unwrap();
        blue.params.insert("color".to_string(), json!([0.2, 0.2, 0.9]));
        let mut mixed = MaterialGraphNode::new("mixed", "mix").unwrap();
        mixed.inputs = vec!["red".to_string(), "blue".to_string()];
        mixed.params.insert("factor".to_string(), json!(0.5));
        let mut output = MaterialGraphNode::new("out", "pbr").unwrap();
        output.inputs = vec!["mixed".to_string()];
        let graph = MaterialGraph::new(vec![output, mixed, blue, red], "out").unwrap();
        let material = graph.evaluate(None).unwrap();
        assert!((material.color.x - 0.55).abs() < 1e-9);
        let doc = graph.to_json().unwrap();
        assert_eq!(MaterialGraph::from_json(&doc).unwrap(), graph);

        let mut bad = MaterialGraphNode::new("bad", "mix").unwrap();
        bad.inputs = vec!["missing".to_string()];
        assert!(MaterialGraph::new(vec![bad], "bad").unwrap().validate().is_err());
    }
}
