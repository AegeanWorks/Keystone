//! Procedural primitives: cube, plane, cone, cylinder and UV sphere.
//! Port of `keystone.primitives`.

use crate::error::{KeystoneError, Result};
use crate::geometry::MeshData;
use crate::math3d::Vec3;
use std::f64::consts::{PI, TAU};

type Point = [f64; 3];

fn append_quad(
    positions: &mut Vec<Vec3>, normals: &mut Vec<Vec3>, uvs: &mut Vec<[f64; 2]>,
    indices: &mut Vec<usize>, corners: &[Point; 4], normal: Point,
) {
    let base = positions.len();
    for corner in corners {
        positions.push(Vec3::new(corner[0], corner[1], corner[2]));
    }
    for _ in 0..4 { normals.push(Vec3::new(normal[0], normal[1], normal[2])); }
    uvs.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

pub fn cube(size: f64) -> Result<MeshData> {
    if size <= 0.0 { return Err(KeystoneError::invalid("cube size must be positive")); }
    let h = size / 2.0;
    let faces: [([Point; 4], Point); 6] = [
        ([[h, -h, h], [h, -h, -h], [h, h, -h], [h, h, h]], [1.0, 0.0, 0.0]),
        ([[-h, -h, -h], [-h, -h, h], [-h, h, h], [-h, h, -h]], [-1.0, 0.0, 0.0]),
        ([[-h, h, h], [h, h, h], [h, h, -h], [-h, h, -h]], [0.0, 1.0, 0.0]),
        ([[-h, -h, -h], [h, -h, -h], [h, -h, h], [-h, -h, h]], [0.0, -1.0, 0.0]),
        ([[-h, -h, h], [h, -h, h], [h, h, h], [-h, h, h]], [0.0, 0.0, 1.0]),
        ([[h, -h, -h], [-h, -h, -h], [-h, h, -h], [h, h, -h]], [0.0, 0.0, -1.0]),
    ];
    let (mut positions, mut normals, mut uvs, mut indices) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (corners, normal) in &faces {
        append_quad(&mut positions, &mut normals, &mut uvs, &mut indices, corners, *normal);
    }
    MeshData::simple(positions, normals, uvs, indices)
}

pub fn cube_default() -> MeshData { cube(1.0).expect("default cube is valid") }

pub fn plane(size: f64) -> Result<MeshData> {
    if size <= 0.0 { return Err(KeystoneError::invalid("plane size must be positive")); }
    let h = size / 2.0;
    let positions = vec![
        Vec3::new(-h, 0.0, h), Vec3::new(h, 0.0, h),
        Vec3::new(h, 0.0, -h), Vec3::new(-h, 0.0, -h),
    ];
    let normals = vec![Vec3::UP; 4];
    let uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    MeshData::simple(positions, normals, uvs, vec![0, 1, 2, 0, 2, 3])
}

pub fn cone(radius: f64, height: f64, segments: usize) -> Result<MeshData> {
    if radius <= 0.0 || height <= 0.0 {
        return Err(KeystoneError::invalid("cone radius and height must be positive"));
    }
    if segments < 3 { return Err(KeystoneError::invalid("cone needs at least 3 segments")); }
    let (mut positions, mut normals, mut uvs, mut indices) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (base_y, apex_y) = (-height / 2.0, height / 2.0);
    let apex = Vec3::new(0.0, apex_y, 0.0);
    for index in 0..segments {
        let (a0, a1) = (TAU * index as f64 / segments as f64, TAU * (index + 1) as f64 / segments as f64);
        let p0 = Vec3::new(a0.cos() * radius, base_y, a0.sin() * radius);
        let p1 = Vec3::new(a1.cos() * radius, base_y, a1.sin() * radius);
        let normal = (apex - p0).cross(p1 - p0).normalized();
        let base = positions.len();
        positions.extend_from_slice(&[p0, p1, apex]);
        for _ in 0..3 { normals.push(normal); }
        uvs.extend_from_slice(&[
            [index as f64 / segments as f64, 0.0],
            [(index + 1) as f64 / segments as f64, 0.0],
            [0.5, 1.0],
        ]);
        indices.extend_from_slice(&[base, base + 2, base + 1]);
    }
    let center = Vec3::new(0.0, base_y, 0.0);
    for index in 0..segments {
        let (a0, a1) = (TAU * index as f64 / segments as f64, TAU * (index + 1) as f64 / segments as f64);
        let p0 = Vec3::new(a0.cos() * radius, base_y, a0.sin() * radius);
        let p1 = Vec3::new(a1.cos() * radius, base_y, a1.sin() * radius);
        let base = positions.len();
        positions.extend_from_slice(&[p0, center, p1]);
        for _ in 0..3 { normals.push(Vec3::new(0.0, -1.0, 0.0)); }
        uvs.extend_from_slice(&[[0.0, 0.0], [0.5, 0.5], [1.0, 0.0]]);
        indices.extend_from_slice(&[base, base + 2, base + 1]);
    }
    MeshData::simple(positions, normals, uvs, indices)
}

pub fn cylinder(radius: f64, height: f64, segments: usize) -> Result<MeshData> {
    if radius <= 0.0 || height <= 0.0 {
        return Err(KeystoneError::invalid("cylinder radius and height must be positive"));
    }
    if segments < 3 { return Err(KeystoneError::invalid("cylinder needs at least 3 segments")); }
    let (mut positions, mut normals, mut uvs, mut indices) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (bottom, top) = (-height / 2.0, height / 2.0);
    for index in 0..segments {
        let (a0, a1) = (TAU * index as f64 / segments as f64, TAU * (index + 1) as f64 / segments as f64);
        let (c0, s0, c1, s1) = (a0.cos(), a0.sin(), a1.cos(), a1.sin());
        let base = positions.len();
        positions.extend_from_slice(&[
            Vec3::new(c0 * radius, bottom, s0 * radius),
            Vec3::new(c0 * radius, top, s0 * radius),
            Vec3::new(c1 * radius, top, s1 * radius),
            Vec3::new(c1 * radius, bottom, s1 * radius),
        ]);
        normals.extend_from_slice(&[
            Vec3::new(c0, 0.0, s0), Vec3::new(c0, 0.0, s0),
            Vec3::new(c1, 0.0, s1), Vec3::new(c1, 0.0, s1),
        ]);
        uvs.extend_from_slice(&[[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    for (y, sign) in [(top, 1.0), (bottom, -1.0)] {
        let center_index = positions.len();
        positions.push(Vec3::new(0.0, y, 0.0));
        normals.push(Vec3::new(0.0, sign, 0.0));
        uvs.push([0.5, 0.5]);
        let mut ring = Vec::with_capacity(segments);
        for index in 0..segments {
            let angle = TAU * index as f64 / segments as f64;
            ring.push(positions.len());
            positions.push(Vec3::new(angle.cos() * radius, y, angle.sin() * radius));
            normals.push(Vec3::new(0.0, sign, 0.0));
            uvs.push([0.5 + 0.5 * angle.cos(), 0.5 + 0.5 * angle.sin()]);
        }
        for index in 0..segments {
            let a = ring[index];
            let b = ring[(index + 1) % segments];
            if sign > 0.0 { indices.extend_from_slice(&[center_index, b, a]); }
            else { indices.extend_from_slice(&[center_index, a, b]); }
        }
    }
    MeshData::simple(positions, normals, uvs, indices)
}

pub fn sphere(radius: f64, segments: usize, rings: usize) -> Result<MeshData> {
    if radius <= 0.0 { return Err(KeystoneError::invalid("sphere radius must be positive")); }
    if segments < 3 || rings < 2 {
        return Err(KeystoneError::invalid("sphere needs at least 3 segments and 2 rings"));
    }
    let (mut positions, mut normals, mut uvs) = (Vec::new(), Vec::new(), Vec::new());
    for ring in 0..=rings {
        let theta = PI * ring as f64 / rings as f64;
        let (sin_theta, cos_theta) = (theta.sin(), theta.cos());
        for segment in 0..=segments {
            let phi = TAU * segment as f64 / segments as f64;
            let normal = Vec3::new(sin_theta * phi.cos(), cos_theta, sin_theta * phi.sin());
            positions.push(normal * radius);
            normals.push(normal);
            uvs.push([segment as f64 / segments as f64, ring as f64 / rings as f64]);
        }
    }
    let mut indices = Vec::new();
    let stride = segments + 1;
    for ring in 0..rings {
        for segment in 0..segments {
            let a = ring * stride + segment;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    MeshData::simple(positions, normals, uvs, indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitive_counts_match_python() {
        let c = cube_default();
        assert_eq!((c.vertex_count(), c.triangle_count()), (24, 12));
        let p = plane(10.0).unwrap();
        assert_eq!((p.vertex_count(), p.triangle_count()), (4, 2));
        let cone = cone(0.5, 1.0, 8).unwrap();
        assert_eq!((cone.vertex_count(), cone.triangle_count()), (48, 16));
        let cyl = cylinder(0.5, 1.0, 8).unwrap();
        assert_eq!((cyl.vertex_count(), cyl.triangle_count()), (50, 32));
        let sph = sphere(1.0, 8, 4).unwrap();
        assert_eq!((sph.vertex_count(), sph.triangle_count()), (45, 64));
    }

    #[test]
    fn cube_bounds_and_validation() {
        let c = cube(2.0).unwrap();
        let (low, high) = c.bounds().unwrap();
        assert_eq!(low, Vec3::new(-1.0, -1.0, -1.0));
        assert_eq!(high, Vec3::ONE);
        assert!(cube(0.0).is_err());
        assert!(sphere(1.0, 2, 2).is_err());
    }
}
