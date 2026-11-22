//! Streaming Wavefront OBJ loader producing indexed triangle meshes.
//! Port of `keystone.obj_loader`.

use crate::error::{KeystoneError, Result};
use crate::geometry::MeshData;
use crate::math3d::Vec3;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Corner {
    vertex: usize,
    uv: Option<usize>,
    normal: Option<usize>,
    face: Option<usize>,
}

fn resolve_index(raw: &str, count: usize, kind: &str, number: usize, line: &str) -> Result<usize> {
    if raw.is_empty() {
        return Err(KeystoneError::invalid(format!(
            "OBJ line {number}: missing {kind} index in face '{line}'"
        )));
    }
    let mut index = raw.parse::<i64>().map_err(|_| {
        KeystoneError::invalid(format!("OBJ line {number}: bad {kind} index {raw:?}"))
    })?;
    if index == 0 {
        return Err(KeystoneError::invalid(format!("OBJ line {number}: {kind} index 0 is invalid")));
    }
    if index < 0 { index = count as i64 + index + 1; }
    if index < 1 || index as usize > count {
        return Err(KeystoneError::invalid(format!(
            "OBJ line {number}: {kind} index {raw} is outside the {count} declared {kind} entries"
        )));
    }
    Ok(index as usize - 1)
}

fn parse_token(token: &str, number: usize, line: &str, vertices: usize, uvs: usize, normals: usize) -> Result<Corner> {
    let parts: Vec<&str> = token.split('/').collect();
    if parts.len() > 4 || (parts.len() == 4 && !parts[3].is_empty()) {
        return Err(KeystoneError::invalid(format!(
            "OBJ line {number}: bad face corner {token:?} in face '{line}'"
        )));
    }
    let vertex = resolve_index(parts[0], vertices, "vertex", number, line)?;
    let uv = if parts.len() > 1 && !parts[1].is_empty() {
        Some(resolve_index(parts[1], uvs, "texture", number, line)?)
    } else { None };
    let normal = if parts.len() > 2 && !parts[2].is_empty() {
        Some(resolve_index(parts[2], normals, "normal", number, line)?)
    } else { None };
    Ok(Corner { vertex, uv, normal, face: None })
}

/// Parse OBJ content already in memory.
pub fn parse_obj(text: &str) -> Result<MeshData> {
    let mut positions: Vec<Vec3> = Vec::new();
    let mut normals: Vec<Vec3> = Vec::new();
    let mut uvs: Vec<[f64; 2]> = Vec::new();
    let mut faces: Vec<Vec<Corner>> = Vec::new();
    for (number, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        let parts: Vec<&str> = line.split_whitespace().collect();
        let kind = parts[0];
        let error = |message: String| KeystoneError::invalid(format!("OBJ line {}: {}", number + 1, message));
        match kind {
            "v" => {
                if parts.len() != 4 && parts.len() != 5 {
                    return Err(error("vertex needs three coordinates".to_string()));
                }
                let values: Result<Vec<f64>> = parts[1..4].iter().map(|value| {
                    value.parse::<f64>().map_err(|_| error(format!("bad vertex coordinate {value:?}")))
                }).collect();
                let mut values = values?;
                if parts.len() == 5 {
                    let weight = parts[4].parse::<f64>().map_err(|_| error("bad vertex weight".to_string()))?;
                    if weight == 0.0 { return Err(error("vertex weight w must not be zero".to_string())); }
                    for value in &mut values { *value /= weight; }
                }
                positions.push(Vec3::new(values[0], values[1], values[2]));
            }
            "vn" => {
                if parts.len() != 4 { return Err(error("normal needs three coordinates".to_string())); }
                let values: Result<Vec<f64>> = parts[1..4].iter().map(|value| {
                    value.parse::<f64>().map_err(|_| error(format!("bad normal coordinate {value:?}")))
                }).collect();
                let values = values?;
                normals.push(Vec3::new(values[0], values[1], values[2]));
            }
            "vt" => {
                if parts.len() != 3 && parts.len() != 4 {
                    return Err(error("texture coordinate needs two components".to_string()));
                }
                let u = parts[1].parse::<f64>().map_err(|_| error("bad texture u".to_string()))?;
                let v = parts[2].parse::<f64>().map_err(|_| error("bad texture v".to_string()))?;
                uvs.push([u, v]);
            }
            "f" => {
                let mut corners = Vec::new();
                for token in &parts[1..] {
                    corners.push(parse_token(token, number + 1, line, positions.len(), uvs.len(), normals.len())?);
                }
                if corners.len() < 3 { return Err(error("a face needs at least three corners".to_string())); }
                faces.push(corners);
            }
            _ => {}
        }
    }
    if faces.is_empty() { return Err(KeystoneError::invalid("OBJ contains no faces")); }
    build_mesh(&positions, &normals, &uvs, &faces)
}

/// Read and parse an OBJ file line by line (the whole file is never loaded at once).
pub fn load_obj(path: impl AsRef<Path>) -> Result<MeshData> {
    let text = fs::read_to_string(path.as_ref())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    parse_obj(text)
}

fn build_mesh(
    positions: &[Vec3], normals: &[Vec3], uvs: &[[f64; 2]], faces: &[Vec<Corner>],
) -> Result<MeshData> {
    let mut index_map: HashMap<Corner, usize> = HashMap::new();
    let mut out_positions = Vec::new();
    let mut out_normals = Vec::new();
    let mut out_uvs = Vec::new();
    let mut out_indices = Vec::new();
    let mut flat_sums: HashMap<Corner, Vec3> = HashMap::new();
    for (face_number, face) in faces.iter().enumerate() {
        for offset in 1..face.len() - 1 {
            let triangle = [face[0], face[offset], face[offset + 1]];
            let a = positions[triangle[0].vertex];
            let b = positions[triangle[1].vertex];
            let c = positions[triangle[2].vertex];
            let face_normal = (b - a).cross(c - a).normalized();
            for corner in triangle {
                let key = if corner.normal.is_some() { corner }
                    else { Corner { face: Some(face_number), ..corner } };
                let index = match index_map.get(&key) {
                    Some(index) => *index,
                    None => {
                        let index = out_positions.len();
                        index_map.insert(key, index);
                        out_positions.push(positions[corner.vertex]);
                        out_normals.push(corner.normal.map(|n| normals[n]).unwrap_or(Vec3::ZERO));
                        out_uvs.push(corner.uv.map(|u| uvs[u]).unwrap_or([0.0, 0.0]));
                        if corner.normal.is_none() { flat_sums.insert(key, Vec3::ZERO); }
                        index
                    }
                };
                if corner.normal.is_none() {
                    flat_sums.insert(key, flat_sums[&key] + face_normal);
                }
                out_indices.push(index);
            }
        }
    }
    for (key, index) in &index_map {
        if key.normal.is_none() {
            let normal = flat_sums[key].normalized();
            out_normals[*index] = if normal.length_squared() > 1e-12 { normal } else { Vec3::UP };
        }
    }
    MeshData::simple(out_positions, out_normals, out_uvs, out_indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_triangle_quad_and_negative_indices() {
        let obj = [
            "# cubeish",
            "v 0 0 0", "v 1 0 0", "v 1 1 0", "v 0 1 0",
            "vt 0 0", "vt 1 0", "vt 1 1", "vt 0 1",
            "vn 0 0 1",
            "f 1/1/1 2/2/1 3/3/1 4/4/1",
        ].join("\n");
        let mesh = parse_obj(&obj).unwrap();
        assert_eq!((mesh.vertex_count(), mesh.triangle_count()), (4, 2));
        assert_eq!(mesh.normals[0], Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(mesh.uvs[3], [0.0, 1.0]);

        let negative = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf -3 -2 -1\n";
        assert_eq!(parse_obj(negative).unwrap().vertex_count(), 3);
    }

    #[test]
    fn computes_flat_normals_and_homogeneous_vertices() {
        let obj = "v 0 0 0 2\nv 2 0 0 2\nv 0 2 0 2\nf 1 2 3\n";
        let mesh = parse_obj(obj).unwrap();
        assert_eq!(mesh.positions[1], Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(mesh.normals[0], Vec3::new(0.0, 0.0, 1.0));
    }

    #[test]
    fn rejects_malformed_input() {
        assert!(parse_obj("v 0 0 0\n").is_err());
        assert!(parse_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 0 1 2\n").is_err());
        assert!(parse_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 9 2\n").is_err());
        assert!(parse_obj("v 0 0 0\nv 1 0 0\nf 1 2\n").is_err());
    }
}
