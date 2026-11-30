//! Failing-first contract tests for the GPU skinning cycle.

use keystone::geometry::{MeshData, MAX_SKIN_BONES, MAX_SKIN_INFLUENCES};
use keystone::gpu_skinning::{bone_palette, skinned_vertex_layout, VertexAttribute}; // aikit:allow-secret -- Rust module path, not a credential
use keystone::math3d::{Mat4, Vec3};
use keystone::primitives;
use keystone::scene::{Node, Scene};
use keystone::skin::skin_point;

fn skinned_mesh() -> MeshData {
    let mut mesh = primitives::cube_default();
    mesh.joints = vec![vec![0]; mesh.vertex_count()];
    mesh.weights = vec![vec![1.0]; mesh.vertex_count()];
    mesh.skin_joints = vec!["joint".to_string()];
    mesh.skin_inverse_bind = vec![Mat4::identity().flat()];
    mesh
}

#[test]
fn bone_palette_packs_identity_and_translation() {
    let mut scene = Scene::new("skin");
    let mut joint = Node::new("joint").with_id("joint").unwrap();
    joint.transform = keystone::scene::Transform::with_position(Vec3::new(3.0, 4.0, 5.0)).unwrap();
    scene.add(joint).unwrap();

    let mesh = skinned_mesh();
    let palette = bone_palette(&scene, &mesh).unwrap();
    let packed = palette.pack();
    assert_eq!(packed.len(), MAX_SKIN_BONES * 16);
    assert!((packed[12] - 3.0).abs() < 1e-6);
    assert!((packed[13] - 4.0).abs() < 1e-6);
    assert!((packed[14] - 5.0).abs() < 1e-6);
    assert_eq!(palette.len(), 1);
}

#[test]
fn bone_palette_rejects_oversized_and_unbound() {
    let mesh = skinned_mesh();
    assert!(bone_palette(&Scene::new("empty"), &mesh).is_err());

    let mut oversized = mesh.clone();
    oversized.skin_joints = (0..MAX_SKIN_BONES + 1).map(|index| format!("joint-{index}")).collect();
    oversized.skin_inverse_bind = vec![Mat4::identity().flat(); MAX_SKIN_BONES + 1];
    let mut scene = Scene::new("many");
    for index in 0..=MAX_SKIN_BONES {
        scene.add(Node::new(&format!("joint-{index}")).with_id(&format!("joint-{index}")).unwrap()).unwrap();
    }
    assert!(bone_palette(&scene, &oversized).is_err());
}

#[test]
fn skinned_vertex_layout_matches_wgsl_stride() {
    let layout = skinned_vertex_layout();
    assert_eq!(layout.stride_floats, 11 + MAX_SKIN_INFLUENCES * 2);
    assert_eq!(layout.stride_floats * 4, 76);
    let joints: VertexAttribute = layout.joints;
    let weights: VertexAttribute = layout.weights;
    assert_eq!(joints.offset_floats, 11);
    assert_eq!(weights.offset_floats, 11 + MAX_SKIN_INFLUENCES);
    assert_eq!(joints.shader_location, 2);
    assert_eq!(weights.shader_location, 3);
}

#[test]
fn cpu_skinning_matches_packed_palette() {
    let mut scene = Scene::new("skin");
    let mut joint = Node::new("joint").with_id("joint").unwrap();
    joint.transform = keystone::scene::Transform::with_position(Vec3::new(2.0, 0.0, 0.0)).unwrap();
    scene.add(joint).unwrap();
    let mesh = skinned_mesh();
    let palette = bone_palette(&scene, &mesh).unwrap();
    let bones = palette.bones();

    let position = Vec3::new(0.5, 0.25, 0.0);
    let normal = Vec3::UP;
    let expected = skin_point(position, normal, &[0], &[1.0], bones).unwrap();
    let actual = palette.deform(position, normal, &[0], &[1.0]).unwrap();
    assert!((actual.0.x - expected.0.x).abs() < 1e-6);
    assert!((actual.1.x - expected.1.x).abs() < 1e-6);
    assert!(actual.0.x > position.x);
}

#[cfg(feature = "shader")]
#[test]
fn skinned_wgsl_validates() {
    let library = keystone::shader_asset::builtin_library();
    let shader = library.get("skinned").expect("skinned shader must be built in");
    let report = shader.validate().unwrap();
    assert_eq!(report.entry_points, 2);
    assert!(report.bindings >= 1);
}
