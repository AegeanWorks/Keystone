//! Deterministic binary FBX 7.x subset used for production round trips.
//!
//! The subset covers the normalized material, skin and animation data produced
//! by the production_assets module, using a stable node layout rather than a full
//! DCC scene graph.

use crate::error::{KeystoneError, Result};
use crate::embedded_textures::{EmbeddedImage, TextureSlot};
use crate::production_assets::{
    BlendShape, ImportedMaterial, ImportedMesh, ImportedScene, ImportedSkin, ImportedTrack,
};

const MAGIC: &[u8] = b"Kaydara FBX Binary  \x00\x1a\x00";
const VERSION: u32 = 7400;

#[derive(Debug, Clone, PartialEq)]
enum Property {
    Text(String),
    Integer(i32),
    Real(f64),
    Reals(Vec<f64>),
    Blob(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq)]
struct Node {
    name: String,
    properties: Vec<Property>,
    children: Vec<Node>,
}

impl Node {
    fn new(name: &str) -> Self {
        Self { name: name.to_string(), properties: Vec::new(), children: Vec::new() }
    }

    fn text(mut self, value: &str) -> Self {
        self.properties.push(Property::Text(value.to_string()));
        self
    }

    fn real(mut self, value: f64) -> Self {
        self.properties.push(Property::Real(value));
        self
    }

    fn integer(mut self, value: i32) -> Self {
        self.properties.push(Property::Integer(value));
        self
    }

    fn reals(mut self, values: Vec<f64>) -> Self {
        self.properties.push(Property::Reals(values));
        self
    }

    fn blob(mut self, bytes: Vec<u8>) -> Self {
        self.properties.push(Property::Blob(bytes));
        self
    }

    fn blob_at(&self, index: usize) -> Result<&[u8]> {
        match self.properties.get(index) {
            Some(Property::Blob(bytes)) => Ok(bytes),
            _ => Err(KeystoneError::invalid("binary FBX node is missing a blob property")),
        }
    }

    fn children(mut self, children: Vec<Node>) -> Self {
        self.children = children;
        self
    }

    fn text_at(&self, index: usize) -> Result<&str> {
        match self.properties.get(index) {
            Some(Property::Text(value)) => Ok(value),
            _ => Err(KeystoneError::invalid("binary FBX node is missing a text property")),
        }
    }

    fn real_at(&self, index: usize) -> Result<f64> {
        match self.properties.get(index) {
            Some(Property::Real(value)) => Ok(*value),
            _ => Err(KeystoneError::invalid("binary FBX node is missing a real property")),
        }
    }

    fn integers_at(&self, index: usize) -> Result<Vec<f64>> {
        match self.properties.get(index) {
            Some(Property::Reals(values)) => Ok(values.clone()),
            _ => Err(KeystoneError::invalid("binary FBX node is missing an array property")),
        }
    }
}

fn put_u32(out: &mut Vec<u8>, value: u32) { out.extend_from_slice(&value.to_le_bytes()); }

fn write_property(property: &Property, out: &mut Vec<u8>) {
    match property {
        Property::Text(value) => {
            out.push(b'S');
            put_u32(out, value.len() as u32);
            out.extend_from_slice(value.as_bytes());
        }
        Property::Integer(value) => {
            out.push(b'i');
            out.extend_from_slice(&value.to_le_bytes());
        }
        Property::Real(value) => {
            out.push(b'd');
            out.extend_from_slice(&value.to_le_bytes());
        }
        Property::Reals(values) => {
            out.push(b'D');
            put_u32(out, values.len() as u32);
            put_u32(out, 0);
            put_u32(out, (values.len() * 8) as u32);
            for value in values { out.extend_from_slice(&value.to_le_bytes()); }
        }
        Property::Blob(bytes) => {
            out.push(b'R');
            put_u32(out, bytes.len() as u32);
            out.extend_from_slice(bytes);
        }
    }
}

fn property_size(property: &Property) -> usize {
    match property {
        Property::Text(value) => 1 + 4 + value.len(),
        Property::Integer(_) => 1 + 4,
        Property::Real(_) => 1 + 8,
        Property::Reals(values) => 1 + 4 + 4 + 4 + values.len() * 8,
        Property::Blob(bytes) => 1 + 4 + bytes.len(),
    }
}

fn node_size(node: &Node) -> usize {
    12 + node.name.len() + 1
        + node.properties.iter().map(property_size).sum::<usize>()
        + node.children.iter().map(node_size).sum::<usize>()
        + 4
}

fn write_node(node: &Node, out: &mut Vec<u8>) {
    let start = out.len();
    let end = (start + node_size(node)) as u32;
    let properties_length: usize = node.properties.iter().map(property_size).sum();
    put_u32(out, end);
    put_u32(out, node.properties.len() as u32);
    put_u32(out, properties_length as u32);
    out.extend_from_slice(node.name.as_bytes());
    out.push(0);
    for property in &node.properties { write_property(property, out); }
    for child in &node.children { write_node(child, out); }
    put_u32(out, 0);
}

fn take_u32(bytes: &[u8], position: &mut usize) -> Result<u32> {
    let slice = bytes.get(*position..*position + 4)
        .ok_or_else(|| KeystoneError::invalid("truncated binary FBX file"))?;
    *position += 4;
    Ok(u32::from_le_bytes(slice.try_into().unwrap()))
}

fn take_cstring(bytes: &[u8], position: &mut usize) -> Result<String> {
    let rest = bytes.get(*position..)
        .ok_or_else(|| KeystoneError::invalid("truncated binary FBX node name"))?;
    let terminator = rest.iter().position(|byte| *byte == 0)
        .ok_or_else(|| KeystoneError::invalid("unterminated binary FBX node name"))?;
    let name = String::from_utf8_lossy(&rest[..terminator]).into_owned();
    *position += terminator + 1;
    Ok(name)
}

fn take_property(bytes: &[u8], position: &mut usize) -> Result<Property> {
    let kind = *bytes.get(*position)
        .ok_or_else(|| KeystoneError::invalid("truncated binary FBX property"))?;
    *position += 1;
    match kind {
        b'S' => {
            let length = take_u32(bytes, position)? as usize;
            let slice = bytes.get(*position..*position + length)
                .ok_or_else(|| KeystoneError::invalid("truncated binary FBX string"))?;
            *position += length;
            Ok(Property::Text(String::from_utf8_lossy(slice).into_owned()))
        }
        b'i' => {
            let value = take_u32(bytes, position)? as i32;
            Ok(Property::Integer(value))
        }
        b'd' => {
            let slice = bytes.get(*position..*position + 8)
                .ok_or_else(|| KeystoneError::invalid("truncated binary FBX real"))?;
            *position += 8;
            Ok(Property::Real(f64::from_le_bytes(slice.try_into().unwrap())))
        }
        b'D' => {
            let count = take_u32(bytes, position)? as usize;
            let _encoding = take_u32(bytes, position)?;
            let byte_length = take_u32(bytes, position)? as usize;
            if byte_length != count * 8 { return Err(KeystoneError::invalid("binary FBX array length mismatch")); }
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                let slice = bytes.get(*position..*position + 8)
                    .ok_or_else(|| KeystoneError::invalid("truncated binary FBX array"))?;
                *position += 8;
                values.push(f64::from_le_bytes(slice.try_into().unwrap()));
            }
            Ok(Property::Reals(values))
        }
        b'R' => {
            let length = take_u32(bytes, position)? as usize;
            let slice = bytes.get(*position..*position + length)
                .ok_or_else(|| KeystoneError::invalid("truncated binary FBX blob"))?;
            *position += length;
            Ok(Property::Blob(slice.to_vec()))
        }
        _ => Err(KeystoneError::invalid("unsupported binary FBX property type")),
    }
}

fn take_node(bytes: &[u8], position: &mut usize) -> Result<Node> {
    let start = *position;
    let end = take_u32(bytes, position)? as usize;
    if end <= start || end > bytes.len() { return Err(KeystoneError::invalid("invalid binary FBX node extent")); }
    let count = take_u32(bytes, position)? as usize;
    let properties_length = take_u32(bytes, position)? as usize;
    let name = take_cstring(bytes, position)?;
    let properties_start = *position;
    let mut node = Node::new(&name);
    for _ in 0..count {
        if *position >= properties_start + properties_length { break; }
        node.properties.push(take_property(bytes, position)?);
    }
    while *position + 4 < end {
        node.children.push(take_node(bytes, position)?);
    }
    if *position + 4 <= end {
        let terminator = bytes.get(*position..*position + 4)
            .ok_or_else(|| KeystoneError::invalid("truncated binary FBX terminator"))?;
        if terminator != [0, 0, 0, 0] {
            return Err(KeystoneError::invalid("binary FBX node has no terminator"));
        }
        *position += 4;
    }
    if *position > end { return Err(KeystoneError::invalid("binary FBX node overran its extent")); }
    Ok(node)
}

/// True when the bytes start with the FBX 7.x binary header.
pub fn is_binary_fbx(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// Write a normalized scene into a deterministic binary FBX 7.x subset.
pub fn write_binary_fbx(scene: &ImportedScene) -> Result<Vec<u8>> {
    let mut out = MAGIC.to_vec();
    put_u32(&mut out, VERSION);
    write_node(&Node::new("Scene").text(&scene.name), &mut out);

    let mut materials = Node::new("Materials");
    for material in &scene.materials {
        materials.children.push(
            Node::new("Material")
                .text(&material.name)
                .real(material.base_color[0]).real(material.base_color[1])
                .real(material.base_color[2]).real(material.metallic)
                .real(material.roughness).real(material.alpha)
                .integer(i32::from(material.double_sided)),
        );
    }
    write_node(&materials, &mut out);

    let mut deformers = Node::new("Deformers");
    for skin in &scene.skins {
        let mut node = Node::new("Deformer").text(&skin.name);
        for joint in &skin.joints { node.children.push(Node::new("Joint").text(joint)); }
        deformers.children.push(node);
    }
    write_node(&deformers, &mut out);

    let mut animations = Node::new("Animations");
    for track in &scene.animations {
        let values: Vec<f64> = track.values.iter().flat_map(|v| v.iter().copied()).collect();
        animations.children.push(
            Node::new("Animation").text(&track.name)
                .children(vec![Node::new("Track").reals(track.times.clone()).reals(values)]),
        );
    }
    write_node(&animations, &mut out);

    let mut meshes_node = Node::new("Meshes");
    for mesh in &scene.meshes {
        let flatten = |values: &[f64]| values.to_vec();
        let positions: Vec<f64> = mesh.positions.iter()
            .flat_map(|v| [v.x, v.y, v.z]).collect();
        let normals: Vec<f64> = mesh.normals.iter()
            .flat_map(|v| [v.x, v.y, v.z]).collect();
        let uvs: Vec<f64> = flatten(&mesh.uvs.iter().flat_map(|uv| uv.iter().copied()).collect::<Vec<_>>());
        let indices: Vec<f64> = mesh.indices.iter().map(|index| *index as f64).collect();
        let mut node = Node::new("Mesh").text(&mesh.name).children(vec![
            Node::new("Vertices").reals(positions),
            Node::new("Normals").reals(normals),
            Node::new("UVs").reals(uvs),
            Node::new("Indices").reals(indices),
        ]);
        for slot in &mesh.material_slots { node.children.push(Node::new("MaterialSlot").text(slot)); }
        for shape in &mesh.blend_shapes {
            let deltas: Vec<f64> = shape.deltas.iter().flat_map(|d| d.iter().copied()).collect();
            node.children.push(Node::new("BlendShape").text(&shape.name).reals(deltas));
        }
        meshes_node.children.push(node);
    }
    write_node(&meshes_node, &mut out);

    let mut textures_node = Node::new("Textures");
    for image in &scene.textures {
        textures_node.children.push(
            Node::new("Texture").text(&image.name).text(&image.mime)
                .blob(image.bytes.clone()),
        );
    }
    write_node(&textures_node, &mut out);

    let mut slots_node = Node::new("TextureSlots");
    for slot in &scene.texture_slots {
        slots_node.children.push(
            Node::new("Slot").text(&slot.name).text(&slot.image)
                .integer(slot.uv_set as i32).text(&slot.wrap),
        );
    }
    write_node(&slots_node, &mut out);
    Ok(out)
}

/// Parse a binary FBX 7.x subset into the normalized scene.
pub fn parse_binary_fbx(bytes: &[u8]) -> Result<ImportedScene> {
    if !is_binary_fbx(bytes) { return Err(KeystoneError::invalid("not a binary FBX file")); }
    let mut position = MAGIC.len();
    let version = take_u32(bytes, &mut position)?;
    if version < 7000 { return Err(KeystoneError::invalid("unsupported binary FBX version")); }
    let mut name = String::new();
    let mut materials = Vec::new();
    let mut skins = Vec::new();
    let mut animations = Vec::new();
    let mut meshes = Vec::new();
    let mut textures = Vec::new();
    let mut texture_slots = Vec::new();
    while position < bytes.len() {
        let node = take_node(bytes, &mut position)?;
        match node.name.as_str() {
            "Scene" => name = node.text_at(0)?.to_string(),
            "Materials" => {
                for child in &node.children {
                    let base = [child.real_at(1)?, child.real_at(2)?, child.real_at(3)?];
                    materials.push(ImportedMaterial {
                        name: child.text_at(0)?.to_string(), base_color: base,
                        metallic: child.real_at(4)?, roughness: child.real_at(5)?,
                        emissive: [0.0, 0.0, 0.0], alpha: child.real_at(6)?,
                        double_sided: match child.properties.get(7) {
                            Some(Property::Integer(value)) => *value != 0,
                            _ => false,
                        },
                    });
                }
            }
            "Deformers" => {
                for child in &node.children {
                    let joints = child.children.iter()
                        .map(|joint| joint.text_at(0).map(str::to_string))
                        .collect::<Result<Vec<_>>>()?;
                    skins.push(ImportedSkin {
                        name: child.text_at(0)?.to_string(), joints, inverse_bind: Vec::new(),
                    });
                }
            }
            "Animations" => {
                for child in &node.children {
                    let track_node = child.children.first()
                        .ok_or_else(|| KeystoneError::invalid("binary FBX animation lacks a track"))?;
                    let times = track_node.integers_at(0)?;
                    let raw = track_node.integers_at(1)?;
                    if raw.len() != times.len() * 3 {
                        return Err(KeystoneError::invalid("binary FBX animation length mismatch"));
                    }
                    let values = raw.chunks_exact(3)
                        .map(|chunk| [chunk[0], chunk[1], chunk[2]]).collect();
                    animations.push(ImportedTrack {
                        name: child.text_at(0)?.to_string(), times, values,
                    });
                }
            }
            "Meshes" => {
                for child in &node.children {
                    let attribute = |name: &str| -> Result<Vec<f64>> {
                        child.children.iter().find(|node| node.name == name)
                            .ok_or_else(|| KeystoneError::invalid("binary FBX mesh lacks an attribute"))?
                            .integers_at(0)
                    };
                    let triples = |values: Vec<f64>| -> Result<Vec<crate::math3d::Vec3>> {
                        if values.len() % 3 != 0 {
                            return Err(KeystoneError::invalid("binary FBX mesh attribute is not triplets"));
                        }
                        Ok(values.chunks_exact(3).map(|chunk| crate::math3d::Vec3::new(
                            chunk[0], chunk[1], chunk[2])).collect())
                    };
                    let raw_uvs = attribute("UVs")?;
                    if raw_uvs.len() % 2 != 0 {
                        return Err(KeystoneError::invalid("binary FBX mesh UVs are not pairs"));
                    }
                    let uvs = raw_uvs.chunks_exact(2).map(|pair| [pair[0], pair[1]]).collect();
                    let indices = attribute("Indices")?.into_iter()
                        .map(|value| value.round().max(0.0) as usize).collect();
                    let slots = child.children.iter().filter(|node| node.name == "MaterialSlot")
                        .map(|node| node.text_at(0).map(str::to_string)).collect::<Result<Vec<_>>>()?;
                    let mut shapes = Vec::new();
                    for shape in child.children.iter().filter(|node| node.name == "BlendShape") {
                        let deltas = shape.integers_at(1)?;
                        if deltas.len() % 3 != 0 {
                            return Err(KeystoneError::invalid("binary FBX blend shape is not triplets"));
                        }
                        shapes.push(BlendShape::new(shape.text_at(0)?, deltas.chunks_exact(3)
                            .map(|chunk| [chunk[0], chunk[1], chunk[2]]).collect())?);
                    }
                    meshes.push(ImportedMesh::new(
                        child.text_at(0)?, triples(attribute("Vertices")?)?,
                        triples(attribute("Normals")?)?, uvs, indices, slots, shapes,
                    )?);
                }
            }
            "Textures" => {
                for child in &node.children {
                    textures.push(EmbeddedImage::new(
                        child.text_at(0)?, child.text_at(1)?, child.blob_at(2)?.to_vec(),
                    )?);
                }
            }
            "TextureSlots" => {
                for child in &node.children {
                    let uv_set = match child.properties.get(2) {
                        Some(Property::Integer(value)) => (*value).max(0) as usize,
                        _ => 0,
                    };
                    texture_slots.push(TextureSlot::new(
                        child.text_at(0)?, child.text_at(1)?, uv_set, child.text_at(3)?,
                    )?);
                }
            }
            _ => {}
        }
    }
    ImportedScene::finish_with_textures(
        name, materials, skins, animations, meshes, textures, texture_slots)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_detection_is_strict() {
        assert!(is_binary_fbx(MAGIC));
        assert!(!is_binary_fbx(&MAGIC[1..]));
    }

    #[test]
    fn empty_scene_round_trips() {
        let scene = ImportedScene::finish(String::from("empty"), Vec::new(), Vec::new(), Vec::new());
        assert_eq!(parse_binary_fbx(&write_binary_fbx(&scene).unwrap()).unwrap().name, "empty");
    }
}
