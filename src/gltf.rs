//! Minimal glTF 2.0 import: JSON/GLB sources, buffers, accessors and meshes.
//! Port of the core of `keystone/gltf/*`.

use crate::error::{KeystoneError, Result};
use crate::geometry::{Material, MeshData};
use crate::math3d::{Quat, Vec3};
use crate::scene::{Node, Scene, Transform};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const GLB_MAGIC: &[u8; 4] = b"glTF";
const GLB_JSON_CHUNK: u32 = 0x4E4F_534A;
const GLB_BIN_CHUNK: u32 = 0x004E_4942;

/// A glTF source: document plus optional binary buffer.
pub struct GltfSource {
    pub document: Value,
    pub base_dir: PathBuf,
    pub binary: Option<Vec<u8>>,
}

fn decode_glb(data: &[u8]) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    if data.len() < 12 { return Err(KeystoneError::invalid("glTF GLB header is truncated")); }
    if &data[0..4] != GLB_MAGIC { return Err(KeystoneError::invalid("glTF GLB magic is invalid")); }
    let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
    let length = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
    if version != 2 { return Err(KeystoneError::invalid(format!("glTF GLB version must be 2, got {version}"))); }
    if length < 12 || length > data.len() { return Err(KeystoneError::invalid("glTF GLB declared length is invalid")); }
    let (mut json_chunk, mut binary_chunk) = (None, None);
    let mut offset = 12usize;
    while offset < length {
        if offset + 8 > length { return Err(KeystoneError::invalid("glTF GLB chunk header is truncated")); }
        let chunk_length = u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let chunk_type = u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap());
        offset += 8;
        let end = offset + chunk_length;
        if end > length { return Err(KeystoneError::invalid("glTF GLB chunk reads past the container length")); }
        if chunk_type == GLB_JSON_CHUNK {
            if json_chunk.is_some() { return Err(KeystoneError::invalid("glTF GLB contains more than one JSON chunk")); }
            json_chunk = Some(data[offset..end].to_vec());
        } else if chunk_type == GLB_BIN_CHUNK && binary_chunk.is_none() {
            binary_chunk = Some(data[offset..end].to_vec());
        }
        offset = end;
    }
    let json_chunk = json_chunk.ok_or_else(|| KeystoneError::invalid("glTF GLB is missing its JSON chunk"))?;
    Ok((json_chunk, binary_chunk))
}

/// Read a `.gltf`, `.glb`, JSON text or raw bytes source.
pub fn read_source(source: &[u8], path: Option<&Path>) -> Result<GltfSource> {
    if source.starts_with(GLB_MAGIC) {
        let (json_chunk, binary) = decode_glb(source)?;
        let text = std::str::from_utf8(&json_chunk)
            .map_err(|error| KeystoneError::invalid(format!("glTF JSON is not UTF-8: {error}")))?;
        return Ok(GltfSource {
            document: serde_json::from_str(text)?,
            base_dir: path.and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default(),
            binary,
        });
    }
    let text = std::str::from_utf8(source)
        .map_err(|error| KeystoneError::invalid(format!("glTF source must be UTF-8 JSON: {error}")))?;
    Ok(GltfSource {
        document: serde_json::from_str(text)?,
        base_dir: path.and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default(),
        binary: None,
    })
}

/// Read a glTF file from disk.
pub fn read_file(path: impl AsRef<Path>) -> Result<GltfSource> {
    let path = path.as_ref();
    read_source(&fs::read(path)?, Some(path))
}

fn decode_data_uri(uri: &str) -> Result<Vec<u8>> {
    let encoded = uri.split_once(";base64,")
        .ok_or_else(|| KeystoneError::invalid("glTF data URI must be base64 encoded"))?.1;
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(encoded)
        .map_err(|error| KeystoneError::invalid(format!("glTF data URI is invalid: {error}")))
}

/// Resolve all buffers in a glTF document.
pub fn load_buffers(source: &GltfSource) -> Result<Vec<Vec<u8>>> {
    let buffers: &[Value] = source.document.get("buffers").and_then(Value::as_array)
        .map(|values| values.as_slice()).unwrap_or(&[]);
    let mut out = Vec::new();
    let mut binary_used = false;
    for (index, raw) in buffers.iter().enumerate() {
        let obj = raw.as_object().ok_or_else(|| KeystoneError::invalid(format!("glTF buffer {index} must be an object")))?;
        if let Some(uri) = obj.get("uri").and_then(Value::as_str) {
            if uri.starts_with("data:") { out.push(decode_data_uri(uri)?); }
            else {
                let path = source.base_dir.join(uri);
                out.push(fs::read(&path)?);
            }
        } else if let Some(binary) = &source.binary {
            if binary_used { return Err(KeystoneError::invalid("glTF document has more than one binary buffer")); }
            binary_used = true;
            out.push(binary.clone());
        } else {
            return Err(KeystoneError::invalid(format!("glTF buffer {index} has no URI and no GLB binary chunk")));
        }
    }
    Ok(out)
}

fn component_size(component_type: i64) -> Result<usize> {
    match component_type {
        5120 | 5121 => Ok(1),
        5122 | 5123 => Ok(2),
        5125 | 5126 => Ok(4),
        _ => Err(KeystoneError::invalid(format!("unsupported glTF component type {component_type}"))),
    }
}

fn type_count(kind: &str) -> Result<usize> {
    match kind {
        "SCALAR" => Ok(1), "VEC2" => Ok(2), "VEC3" => Ok(3),
        "VEC4" => Ok(4), "MAT4" => Ok(16),
        _ => Err(KeystoneError::invalid(format!("unsupported glTF accessor type {kind}"))),
    }
}

fn read_component(buffer: &[u8], offset: usize, component_type: i64) -> Result<f64> {
    let size = component_size(component_type)?;
    if offset + size > buffer.len() { return Err(KeystoneError::invalid("glTF accessor reads past the buffer")); }
    let slice = &buffer[offset..offset + size];
    Ok(match component_type {
        5120 => i8::from_le_bytes([slice[0]]) as f64,
        5121 => u8::from_le_bytes([slice[0]]) as f64,
        5122 => i16::from_le_bytes(slice.try_into().unwrap()) as f64,
        5123 => u16::from_le_bytes(slice.try_into().unwrap()) as f64,
        5125 => u32::from_le_bytes(slice.try_into().unwrap()) as f64,
        5126 => f32::from_le_bytes(slice.try_into().unwrap()) as f64,
        _ => unreachable!(),
    })
}

/// Decode one accessor into flattened scalar values.
pub fn read_accessor(
    source: &GltfSource, buffers: &[Vec<u8>], index: usize,
) -> Result<(Vec<f64>, usize)> {
    let accessors = source.document.get("accessors").and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid("glTF document has no accessors"))?;
    let accessor = accessors.get(index).and_then(Value::as_object)
        .ok_or_else(|| KeystoneError::invalid(format!("glTF accessor {index} is missing")))?;
    let count = accessor.get("count").and_then(Value::as_u64).unwrap_or(0) as usize;
    let component_type = accessor.get("componentType").and_then(Value::as_i64)
        .ok_or_else(|| KeystoneError::invalid("glTF accessor has no componentType"))?;
    let kind = accessor.get("type").and_then(Value::as_str)
        .ok_or_else(|| KeystoneError::invalid("glTF accessor has no type"))?;
    let n = type_count(kind)?;
    let byte_stride = n * component_size(component_type)?;

    let (buffer, base_offset) = if let Some(view_index) = accessor.get("bufferView").and_then(Value::as_u64) {
        let views = source.document.get("bufferViews").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("glTF document has no bufferViews"))?;
        let view = views.get(view_index as usize).and_then(Value::as_object)
            .ok_or_else(|| KeystoneError::invalid("glTF bufferView is missing"))?;
        let buffer_index = view.get("buffer").and_then(Value::as_u64).unwrap_or(0) as usize;
        let buffer = buffers.get(buffer_index)
            .ok_or_else(|| KeystoneError::invalid("glTF buffer index is out of range"))?;
        let mut offset = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
        offset += accessor.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
        if let Some(stride) = view.get("byteStride").and_then(Value::as_u64) {
            let mut values = Vec::with_capacity(count * n);
            for item in 0..count {
                for component in 0..n {
                    values.push(read_component(buffer, offset + item * stride as usize + component * component_size(component_type)?, component_type)?);
                }
            }
            return Ok((values, n));
        }
        (buffer, offset)
    } else {
        return Err(KeystoneError::invalid("glTF accessors without buffer views are not supported"));
    };

    let mut values = Vec::with_capacity(count * n);
    for item in 0..count {
        for component in 0..n {
            values.push(read_component(buffer, base_offset + item * byte_stride + component * component_size(component_type)?, component_type)?);
        }
    }
    Ok((values, n))
}

fn vec3_from(values: &[f64], index: usize) -> Result<Vec3> {
    if values.len() < (index + 1) * 3 { return Err(KeystoneError::invalid("glTF attribute is shorter than the vertex count")); }
    Ok(Vec3::new(values[index * 3], values[index * 3 + 1], values[index * 3 + 2]))
}

/// Result of loading a glTF document.
pub struct GltfImport {
    pub meshes: Vec<MeshData>,
    pub materials: Vec<Material>,
    pub textures: Vec<crate::texture::TextureData>,
    pub scene: Scene,
}

/// Load meshes, materials and a scene from a glTF source.
pub fn load_gltf(source: &GltfSource) -> Result<GltfImport> {
    let buffers = load_buffers(source)?;
    let mut materials = Vec::new();
    if let Some(raw_materials) = source.document.get("materials").and_then(Value::as_array) {
        for raw in raw_materials {
            let name = raw.get("name").and_then(Value::as_str).unwrap_or("material");
            let mut material = Material::default();
            let mut base_alpha = 1.0;
            if let Some(pbr) = raw.get("pbrMetallicRoughness") {
                if let Some(color) = pbr.get("baseColorFactor").and_then(Value::as_array) {
                    if color.len() >= 3 {
                        material.color = Vec3::new(
                            color[0].as_f64().unwrap_or(1.0),
                            color[1].as_f64().unwrap_or(1.0),
                            color[2].as_f64().unwrap_or(1.0),
                        );
                    }
                    if color.len() >= 4 {
                        base_alpha = color[3].as_f64().filter(|value| value.is_finite())
                            .ok_or_else(|| KeystoneError::invalid("glTF baseColorFactor alpha must be finite"))?;
                        if !(0.0..=1.0).contains(&base_alpha) {
                            return Err(KeystoneError::invalid("glTF baseColorFactor alpha must be within [0, 1]"));
                        }
                    }
                }
                if let Some(metallic) = pbr.get("metallicFactor").and_then(Value::as_f64) { material.metallic = metallic; }
                if let Some(roughness) = pbr.get("roughnessFactor").and_then(Value::as_f64) { material.roughness = roughness; }
            }
            let alpha_mode = raw.get("alphaMode").and_then(Value::as_str).unwrap_or("OPAQUE");
            let opacity = match alpha_mode {
                "OPAQUE" => 1.0,
                "BLEND" => base_alpha,
                "MASK" => {
                    let cutoff = raw.get("alphaCutoff").and_then(Value::as_f64).unwrap_or(0.5);
                    if !cutoff.is_finite() || !(0.0..=1.0).contains(&cutoff) {
                        return Err(KeystoneError::invalid("glTF alphaCutoff must be finite and within [0, 1]"));
                    }
                    if base_alpha < cutoff { 0.0 } else { 1.0 }
                }
                _ => return Err(KeystoneError::invalid(format!("unsupported glTF alphaMode: {alpha_mode}"))),
            };
            let _ = name;
            materials.push(material.with_opacity(opacity)?);
        }
    }
    let mut meshes = Vec::new();
    let raw_meshes: &[Value] = source.document.get("meshes").and_then(Value::as_array)
        .map(|values| values.as_slice()).unwrap_or(&[]);
    for raw in raw_meshes {
        let primitives = raw.get("primitives").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("glTF mesh has no primitives"))?;
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        let mut uvs = Vec::new();
        let mut indices = Vec::new();
        for primitive in primitives {
            let attrs = primitive.get("attributes").and_then(Value::as_object)
                .ok_or_else(|| KeystoneError::invalid("glTF primitive has no attributes"))?;
            let position_index = attrs.get("POSITION").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("glTF primitive has no POSITION"))? as usize;
            let (position_values, _) = read_accessor(source, &buffers, position_index)?;
            let vertex_count = position_values.len() / 3;
            let base = positions.len();
            for i in 0..vertex_count { positions.push(vec3_from(&position_values, i)?); }
            if let Some(normal_index) = attrs.get("NORMAL").and_then(Value::as_u64) {
                let (values, _) = read_accessor(source, &buffers, normal_index as usize)?;
                for i in 0..vertex_count { normals.push(vec3_from(&values, i)?); }
            } else {
                normals.extend(vec![Vec3::UP; vertex_count]);
            }
            if let Some(uv_index) = attrs.get("TEXCOORD_0").and_then(Value::as_u64) {
                let (values, _) = read_accessor(source, &buffers, uv_index as usize)?;
                for i in 0..vertex_count { uvs.push([values[i * 2], values[i * 2 + 1]]); }
            } else {
                uvs.extend(vec![[0.0, 0.0]; vertex_count]);
            }
            if let Some(index_accessor) = primitive.get("indices").and_then(Value::as_u64) {
                let (values, _) = read_accessor(source, &buffers, index_accessor as usize)?;
                indices.extend(values.iter().map(|value| base + *value as usize));
            } else {
                indices.extend((base..base + vertex_count).step_by(3).flat_map(|i| [i, i + 1, i + 2]));
            }
        }
        if !positions.is_empty() && indices.len() % 3 == 0 {
            meshes.push(MeshData::simple(positions, normals, uvs, indices)?);
        }
    }

    let mut textures = Vec::new();
    if let Some(images) = source.document.get("images").and_then(Value::as_array) {
        for image in images {
            let Some(uri) = image.get("uri").and_then(Value::as_str) else { continue; };
            let bytes = if uri.starts_with("data:") {
                decode_data_uri(uri)
            } else {
                fs::read(source.base_dir.join(uri)).map_err(KeystoneError::from)
            };
            if let Ok(bytes) = bytes {
                if let Ok(texture) = crate::texture::TextureData::from_png_bytes(&bytes, "gltf-texture") {
                    textures.push(texture);
                }
            }
        }
    }

    let mut scene = Scene::default();
    let nodes: &[Value] = source.document.get("nodes").and_then(Value::as_array)
        .map(|values| values.as_slice()).unwrap_or(&[]);
    let material_indices: Vec<Option<usize>> = raw_meshes.iter().map(|mesh| {
        mesh.get("primitives").and_then(Value::as_array).and_then(|p| p.first())
            .and_then(|prim| prim.get("material")).and_then(Value::as_u64).map(|n| n as usize)
    }).collect();
    for (index, raw) in nodes.iter().enumerate() {
        let obj = match raw.as_object() { Some(obj) => obj, None => continue };
        let name = obj.get("name").and_then(Value::as_str).unwrap_or("");
        let mut node = Node::new(if name.is_empty() { "node" } else { name })
            .with_id(format!("gltf-node-{index}"))?;
        let translation = obj.get("translation").and_then(Value::as_array);
        let rotation = obj.get("rotation").and_then(Value::as_array);
        let scale = obj.get("scale").and_then(Value::as_array);
        let position = match translation {
            Some(t) if t.len() >= 3 => Vec3::new(t[0].as_f64().unwrap_or(0.0), t[1].as_f64().unwrap_or(0.0), t[2].as_f64().unwrap_or(0.0)),
            _ => Vec3::ZERO,
        };
        let quat = match rotation {
            Some(r) if r.len() >= 4 => Quat::new(r[3].as_f64().unwrap_or(1.0), r[0].as_f64().unwrap_or(0.0), r[1].as_f64().unwrap_or(0.0), r[2].as_f64().unwrap_or(0.0)),
            _ => Quat::IDENTITY,
        };
        let scale_vec = match scale {
            Some(s) if s.len() >= 3 => Vec3::new(s[0].as_f64().unwrap_or(1.0), s[1].as_f64().unwrap_or(1.0), s[2].as_f64().unwrap_or(1.0)),
            _ => Vec3::ONE,
        };
        node.transform = Transform::new(position, quat, scale_vec)?;
        if let Some(mesh_index) = obj.get("mesh").and_then(Value::as_u64) {
            if let Some(mesh) = meshes.get(mesh_index as usize) { node.mesh = Some(mesh.clone()); }
            if let Some(Some(material_index)) = material_indices.get(mesh_index as usize) {
                if let Some(material) = materials.get(*material_index) { node.material = Some(*material); }
            }
        }
        scene.add(node)?;
    }
    Ok(GltfImport { meshes, materials, textures, scene })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn loads_embedded_gltf_with_triangle() {
        use base64::Engine;
        let data = base64::engine::general_purpose::STANDARD.encode([0u8; 36]);
        let document = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"uri": format!("data:application/octet-stream;base64,{data}"), "byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 36}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "nodes": [{"mesh": 0, "name": "tri"}],
        }).to_string().into_bytes();
        let source = read_source(&document, None).unwrap();
        let imported = load_gltf(&source).unwrap();
        assert_eq!(imported.meshes.len(), 1);
        assert_eq!(imported.meshes[0].vertex_count(), 3);
        assert_eq!(imported.scene.root.children.len(), 1);
        assert!(imported.scene.root.children[0].mesh.is_some());
    }

    #[test]
    fn rejects_bad_glb_and_missing_buffers() {
        assert!(read_source(b"glTF0000", None).is_err());
        let doc = json!({"buffers": [{"byteLength": 4}]}).to_string().into_bytes();
        let source = read_source(&doc, None).unwrap();
        assert!(load_buffers(&source).is_err());
    }
}
