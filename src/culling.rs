//! Deterministic CPU view-frustum culling (port of `keystone.culling`).

use crate::error::{KeystoneError, Result};
use crate::geometry::MeshData;
use crate::math3d::{Mat4, Vec3};
use crate::scene::{Node, Scene};
use std::collections::BTreeSet;

pub type Plane = [f64; 4]; // a, b, c, d; inside when a*x + b*y + c*z + d >= 0

/// Extract six normalized inward planes in left/right/bottom/top/near/far order.
pub fn extract_planes(view_projection: Mat4) -> Result<[Plane; 6]> {
    let m = view_projection.m;
    let rows = [
        [m[0], m[4], m[8], m[12]],
        [m[1], m[5], m[9], m[13]],
        [m[2], m[6], m[10], m[14]],
        [m[3], m[7], m[11], m[15]],
    ];
    let (row0, row1, row2, row3) = (rows[0], rows[1], rows[2], rows[3]);
    // Build explicitly to keep the plane order deterministic.
    let combine = |sign: f64, row: [f64; 4]| -> Plane {
        [row3[0] + sign * row[0], row3[1] + sign * row[1],
         row3[2] + sign * row[2], row3[3] + sign * row[3]]
    };
    let raw = [
        combine(1.0, row0), combine(-1.0, row0),
        combine(1.0, row1), combine(-1.0, row1),
        combine(1.0, row2), combine(-1.0, row2),
    ];
    let mut planes = [[0.0f64; 4]; 6];
    for (index, plane) in raw.iter().enumerate() {
        let length = (plane[0] * plane[0] + plane[1] * plane[1] + plane[2] * plane[2]).sqrt();
        if length < 1e-12 { return Err(KeystoneError::invalid("degenerate frustum plane")); }
        for component in 0..4 { planes[index][component] = plane[component] / length; }
    }
    Ok(planes)
}

/// World-space AABB of a mesh under an affine model matrix.
pub fn world_bounds(mesh: &MeshData, model: Mat4) -> Result<(Vec3, Vec3)> {
    let (low, high) = mesh.bounds()?;
    let mut min = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for x in [low.x, high.x] {
        for y in [low.y, high.y] {
            for z in [low.z, high.z] {
                let corner = model.transform_point(Vec3::new(x, y, z))?;
                min = Vec3::new(min.x.min(corner.x), min.y.min(corner.y), min.z.min(corner.z));
                max = Vec3::new(max.x.max(corner.x), max.y.max(corner.y), max.z.max(corner.z));
            }
        }
    }
    Ok((min, max))
}

/// True when an AABB touches or intersects every frustum plane.
pub fn aabb_visible(low: Vec3, high: Vec3, planes: &[Plane]) -> bool {
    for plane in planes {
        let px = if plane[0] >= 0.0 { high.x } else { low.x };
        let py = if plane[1] >= 0.0 { high.y } else { low.y };
        let pz = if plane[2] >= 0.0 { high.z } else { low.z };
        if plane[0] * px + plane[1] * py + plane[2] * pz + plane[3] < 0.0 { return false; }
    }
    true
}

/// True when a mesh under an affine model matrix survives culling.
/// Skinned meshes are always visible; degenerate models fall back to visible.
pub fn model_visible(mesh: &MeshData, model: Mat4, planes: &[Plane]) -> bool {
    if mesh.skinned() { return true; }
    match world_bounds(mesh, model) {
        Ok((low, high)) => aabb_visible(low, high, planes),
        Err(_) => true,
    }
}

/// True when a scene node survives frustum culling.
pub fn node_visible(node: &Node, planes: &[Plane]) -> bool {
    if !node.visible { return false; }
    let Some(mesh) = &node.mesh else { return true; };
    model_visible(mesh, node.transform.matrix().unwrap_or(Mat4::identity()), planes)
}

/// Return the ids/names of frustum-visible nodes.
pub fn cull_scene(scene: &Scene, view_projection: Mat4) -> Result<BTreeSet<String>> {
    let planes = extract_planes(view_projection)?;
    let mut nodes = Vec::new();
    scene.root.traverse(&mut nodes);
    Ok(nodes.iter()
        .filter(|node| node_visible(node, &planes))
        .map(|node| if node.id.is_empty() { node.name.clone() } else { node.id.clone() })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::PerspectiveCamera;
    use crate::primitives;

    #[test]
    fn planes_are_normalized_and_ordered() {
        let camera = PerspectiveCamera::new(Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0);
        let vp = camera.view_projection(1.0).unwrap();
        let planes = extract_planes(vp).unwrap();
        assert_eq!(planes.len(), 6);
        for plane in planes {
            let length = (plane[0] * plane[0] + plane[1] * plane[1] + plane[2] * plane[2]).sqrt();
            assert!((length - 1.0).abs() < 1e-9);
        }
        assert!(aabb_visible(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 1.0, 1.0), &planes));
        assert!(!aabb_visible(Vec3::new(-100.0, -100.0, -100.0), Vec3::new(-99.0, -99.0, -99.0), &planes));
        assert!(extract_planes(Mat4::identity()).is_ok());
    }

    #[test]
    fn culls_a_scene_with_camera_and_hidden_nodes() {
        let mut scene = Scene::new("demo");
        let mut visible = Node::new("visible").with_id("v").unwrap();
        visible.transform = crate::scene::Transform::with_position(Vec3::ZERO).unwrap();
        visible.mesh = Some(primitives::cube_default());
        let mut hidden = Node::new("hidden").with_id("h").unwrap();
        hidden.visible = false;
        hidden.mesh = Some(primitives::cube_default());
        scene.add(visible).unwrap();
        scene.add(hidden).unwrap();
        let camera = PerspectiveCamera::new(Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0);
        let kept = cull_scene(&scene, camera.view_projection(1.0).unwrap()).unwrap();
        assert!(kept.contains("v"));
        assert!(!kept.contains("h"));
        assert!(cull_scene(&scene, Mat4::identity()).is_ok());
    }
}
