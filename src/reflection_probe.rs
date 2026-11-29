//! Deterministic reflection-probe cubemaps and IBL convolution.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::physics::{Ray, AABB};
use serde_json::{json, Value};

const FACE_NORMALS: [Vec3; 6] = [
    Vec3::RIGHT, Vec3::new(-1.0, 0.0, 0.0), Vec3::UP,
    Vec3::new(0.0, -1.0, 0.0), Vec3::new(0.0, 0.0, 1.0), Vec3::FORWARD,
];

/// Analytic environment used to capture a reflection cubemap.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneEnvironment {
    pub sky: Vec3,
    pub ground: Vec3,
    pub sun_direction: Vec3,
    pub sun_color: Vec3,
}

impl SceneEnvironment {
    pub fn new(sky: Vec3, ground: Vec3, sun_direction: Vec3, sun_color: Vec3) -> Result<Self> {
        sky.require_finite("probe sky")?;
        ground.require_finite("probe ground")?;
        sun_color.require_finite("probe sun color")?;
        if sun_direction.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("probe sun direction must be non-zero"));
        }
        let sun_direction = sun_direction.normalized();
        Ok(Self { sky, ground, sun_direction, sun_color })
    }

    fn radiance(&self, direction: Vec3) -> Vec3 {
        let altitude = (direction.y * 0.5 + 0.5).clamp(0.0, 1.0);
        let base = self.ground + (self.sky - self.ground) * altitude;
        let sun_angle = direction.dot(self.sun_direction).max(0.0);
        base + self.sun_color * sun_angle.powi(48)
    }
}

impl Default for SceneEnvironment {
    fn default() -> Self {
        Self {
            sky: Vec3::new(0.30, 0.45, 0.70), ground: Vec3::new(0.10, 0.09, 0.08),
            sun_direction: Vec3::UP, sun_color: Vec3::new(2.0, 1.8, 1.5),
        }
    }
}

/// A captured reflection probe with a stable id and cubemap resolution.
#[derive(Debug, Clone, PartialEq)]
pub struct ReflectionProbe {
    pub id: String,
    pub position: Vec3,
    pub radius: f64,
    pub size: usize,
}

impl ReflectionProbe {
    pub fn new(id: &str, position: Vec3, radius: f64, size: usize) -> Result<Self> {
        if id.trim().is_empty() || size == 0 || size > 64 {
            return Err(KeystoneError::invalid("probe needs an id and size in 1..=64"));
        }
        position.require_finite("probe position")?;
        if !radius.is_finite() || radius <= 0.0 {
            return Err(KeystoneError::invalid("probe radius must be positive"));
        }
        Ok(Self { id: id.to_string(), position, radius, size })
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "position": self.position.as_array(),
            "radius": self.radius, "size": self.size})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("probe needs an id"))?;
        let position = value.get("position").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("probe needs a position"))?;
        if position.len() != 3 {
            return Err(KeystoneError::invalid("probe position needs three axes"));
        }
        let finite = |index: usize| position[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid("probe position must be numeric"));
        let radius = value.get("radius").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("probe needs a radius"))?;
        let size = value.get("size").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("probe needs a size"))? as usize;
        Self::new(id, Vec3::new(finite(0)?, finite(1)?, finite(2)?), radius, size)
    }

    pub fn report(&self) -> Value {
        json!({"id": self.id, "radius": self.radius, "size": self.size})
    }
}

/// Six-face RGBA cubemap stored as flat f32 texels in face/row/column order.
#[derive(Debug, Clone, PartialEq)]
pub struct CubeMap {
    pub size: usize,
    pub roughness: f64,
    pub faces: Vec<Vec<[f32; 4]>>,
}

impl CubeMap {
    pub fn new(size: usize) -> Result<Self> {
        if size == 0 || size > 128 {
            return Err(KeystoneError::invalid("cubemap face size must be in 1..=128"));
        }
        Ok(Self { size, roughness: 0.0, faces: vec![vec![[0.0; 4]; size * size]; 6] })
    }

    fn face_uv(direction: Vec3) -> (usize, f64, f64) {
        let x = direction.x.abs();
        let y = direction.y.abs();
        let z = direction.z.abs();
        if x >= y && x >= z {
            if direction.x >= 0.0 { (0, -direction.z / x, -direction.y / x) }
            else { (1, direction.z / x, -direction.y / x) }
        } else if y >= z {
            if direction.y >= 0.0 { (2, direction.x / y, direction.z / y) }
            else { (3, direction.x / y, -direction.z / y) }
        } else if direction.z >= 0.0 {
            (4, direction.x / z, -direction.y / z)
        } else {
            (5, -direction.x / z, -direction.y / z)
        }
    }

    fn face_direction(face: usize, u: f64, v: f64) -> Vec3 {
        match face {
            0 => Vec3::new(1.0, -v, -u),
            1 => Vec3::new(-1.0, -v, u),
            2 => Vec3::new(u, 1.0, v),
            3 => Vec3::new(u, -1.0, -v),
            4 => Vec3::new(u, -v, 1.0),
            _ => Vec3::new(-u, -v, -1.0),
        }.normalized()
    }

    pub fn sample(&self, direction: Vec3) -> Vec3 {
        let (face, u, v) = Self::face_uv(direction);
        let x = (((u + 1.0) * 0.5 * self.size as f64).floor() as usize)
            .clamp(0, self.size - 1);
        let y = (((v + 1.0) * 0.5 * self.size as f64).floor() as usize)
            .clamp(0, self.size - 1);
        let texel = self.faces[face][y * self.size + x];
        Vec3::new(texel[0] as f64, texel[1] as f64, texel[2] as f64)
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "size": self.size, "roughness": self.roughness, "faces": self.faces})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let size = value.get("size").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("cubemap needs a size"))? as usize;
        let mut cubemap = Self::new(size)?;
        let faces = value.get("faces").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("cubemap needs faces"))?;
        if faces.len() != 6 {
            return Err(KeystoneError::invalid("cubemap needs six faces"));
        }
        for (face, entries) in faces.iter().enumerate() {
            let entries = entries.as_array()
                .ok_or_else(|| KeystoneError::invalid("cubemap face must be an array"))?;
            if entries.len() != size * size {
                return Err(KeystoneError::invalid("cubemap face has the wrong texel count"));
            }
            for (index, entry) in entries.iter().enumerate() {
                let texel = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("cubemap texel must be an array"))?;
                if texel.len() != 4 {
                    return Err(KeystoneError::invalid("cubemap texel needs four channels"));
                }
                let channel = |slot: usize| texel[slot].as_f64()
                    .ok_or_else(|| KeystoneError::invalid("cubemap channel must be numeric"));
                cubemap.faces[face][index] = [
                    channel(0)? as f32, channel(1)? as f32,
                    channel(2)? as f32, channel(3)? as f32,
                ];
            }
        }
        cubemap.roughness = value.get("roughness").and_then(Value::as_f64).unwrap_or(0.0);
        Ok(cubemap)
    }

    pub fn report(&self) -> Value {
        json!({"size": self.size, "roughness": self.roughness, "faces": self.faces.len(),
            "texels": self.size * self.size * 6})
    }
}

/// Capture one cubemap from an analytic environment and scene occluders.
pub fn capture_probe(
    probe: &ReflectionProbe, environment: &SceneEnvironment, occluders: &[AABB],
) -> Result<CubeMap> {
    let mut cubemap = CubeMap::new(probe.size)?;
    for face in 0..6 {
        for row in 0..probe.size {
            for column in 0..probe.size {
                let u = 2.0 * (column as f64 + 0.5) / probe.size as f64 - 1.0;
                let v = 2.0 * (row as f64 + 0.5) / probe.size as f64 - 1.0;
                let direction = CubeMap::face_direction(face, u, v);
                let mut radiance = environment.radiance(direction);
                let ray = Ray::new(probe.position, direction, probe.radius)?;
                if occluders.iter().any(|box_| box_.ray_hit(ray).is_some()) {
                    radiance = radiance * 0.15;
                }
                let index = row * probe.size + column;
                cubemap.faces[face][index] = [radiance.x as f32, radiance.y as f32,
                    radiance.z as f32, 1.0];
            }
        }
    }
    Ok(cubemap)
}

fn tangent_basis(normal: Vec3) -> (Vec3, Vec3) {
    let reference = if normal.y.abs() < 0.9 { Vec3::UP } else { Vec3::RIGHT };
    let tangent = reference.cross(normal).normalized();
    let bitangent = normal.cross(tangent).normalized();
    (tangent, bitangent)
}

/// Convolve a cubemap into a roughness-filtered IBL cubemap.
pub fn convolve_probe(capture: &CubeMap, roughness: f64) -> Result<CubeMap> {
    if !roughness.is_finite() || !(0.0..=1.0).contains(&roughness) {
        return Err(KeystoneError::invalid("IBL roughness must be in [0, 1]"));
    }
    let mut filtered = CubeMap::new(capture.size)?;
    filtered.roughness = roughness;
    let spread = (roughness * 1.4).max(0.0);
    for face in 0..6 {
        let normal = FACE_NORMALS[face];
        let (tangent, bitangent) = tangent_basis(normal);
        for row in 0..capture.size {
            for column in 0..capture.size {
                let index = row * capture.size + column;
                if roughness == 0.0 {
                    filtered.faces[face][index] = capture.faces[face][index];
                    continue;
                }
                let mut sum = Vec3::ZERO;
                let mut weight_sum = 0.0;
                for sample in 0..16 {
                    let phi = sample as f64 * 2.399963229728653;
                    let radius = ((sample as f64 + 0.5) / 16.0).sqrt() * spread;
                    let offset = tangent * (phi.cos() * radius)
                        + bitangent * (phi.sin() * radius);
                    let direction = (normal + offset).normalized();
                    let weight = direction.dot(normal).max(0.0);
                    sum = sum + capture.sample(direction) * weight;
                    weight_sum += weight;
                }
                let radiance = if weight_sum > 0.0 { sum / weight_sum } else { sum };
                filtered.faces[face][index] = [radiance.x as f32, radiance.y as f32,
                    radiance.z as f32, 1.0];
            }
        }
    }
    Ok(filtered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_environment_is_finite() {
        let env = SceneEnvironment::default();
        assert!(env.radiance(Vec3::UP).length().is_finite());
    }

    #[test]
    fn cubemap_rejects_bad_size() {
        assert!(CubeMap::new(0).is_err());
    }
}
