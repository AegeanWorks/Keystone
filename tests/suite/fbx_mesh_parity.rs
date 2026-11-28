//! Binary FBX mesh geometry parity against OBJ and glTF imports.

use keystone as k;
use k::fbx_binary::{parse_binary_fbx, write_binary_fbx};
use k::production_assets::{
    BlendShape, ImportedMesh, ImportedScene, MeshValidation,
};

fn mesh() -> ImportedMesh {
    ImportedMesh::new(
        "cube",
        vec![
            k::math3d::Vec3::new(0.0, 0.0, 0.0), k::math3d::Vec3::new(1.0, 0.0, 0.0),
            k::math3d::Vec3::new(0.0, 1.0, 0.0),
        ],
        vec![k::math3d::Vec3::FORWARD; 3],
        vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        vec![0, 1, 2],
        vec!["skin".to_string()],
        vec![BlendShape::new("smile", vec![[0.1, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]).unwrap()],
    ).unwrap()
}

fn scene_with_mesh() -> ImportedScene {
    ImportedScene::finish_with_meshes(
        "mesh-scene".to_string(), Vec::new(), Vec::new(), Vec::new(), vec![mesh()],
    ).unwrap()
}

#[test]
fn binary_fbx_round_trips_mesh_geometry_and_blend_shapes() {
    let source = scene_with_mesh();
    let bytes = write_binary_fbx(&source).unwrap();
    let decoded = parse_binary_fbx(&bytes).unwrap();
    assert_eq!(decoded.report(), source.report());
    assert_eq!(decoded.meshes.len(), 1);
    let original = &source.meshes[0];
    let parsed = &decoded.meshes[0];
    assert_eq!(parsed.name, original.name);
    assert_eq!(parsed.positions, original.positions);
    assert_eq!(parsed.normals, original.normals);
    assert_eq!(parsed.uvs, original.uvs);
    assert_eq!(parsed.indices, original.indices);
    assert_eq!(parsed.material_slots, original.material_slots);
    assert_eq!(parsed.blend_shapes, original.blend_shapes);
    assert_eq!(write_binary_fbx(&source).unwrap(), bytes);
}

#[test]
fn obj_mesh_parity_through_binary_fbx() {
    let obj = "v 0 0 0\nv 1 0 0\nv 0 1 0\nvn 0 0 -1\nvn 0 0 -1\nvn 0 0 -1\nvt 0 0\nvt 1 0\nvt 0 1\nf 1/1/1 2/2/2 3/3/3\n";
    let from_obj = k::obj_loader::parse_obj(obj).unwrap();
    let imported = ImportedMesh::from_mesh_data("obj", &from_obj);
    let scene = ImportedScene::finish_with_meshes(
        "obj-scene".to_string(), Vec::new(), Vec::new(), Vec::new(), vec![imported.clone()],
    ).unwrap();
    let decoded = parse_binary_fbx(&write_binary_fbx(&scene).unwrap()).unwrap();
    let back = decoded.meshes[0].to_mesh_data();
    assert_eq!(back.positions.len(), from_obj.positions.len());
    assert_eq!(back.normals.len(), from_obj.normals.len());
    assert_eq!(back.uvs.len(), from_obj.uvs.len());
    assert_eq!(back.indices, from_obj.indices);
    assert_eq!(decoded.meshes[0].report(), imported.report());
}

#[test]
fn gltf_mesh_parity_through_binary_fbx() {
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.encode([0u8; 36]);
    let document = serde_json::json!({
        "asset": {"version": "2.0"},
        "buffers": [{"uri": format!("data:application/octet-stream;base64,{data}"), "byteLength": 36}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 36}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "nodes": [{"mesh": 0, "name": "tri"}],
    }).to_string().into_bytes();
    let source = k::gltf::read_source(&document, None).unwrap();
    let imported = k::gltf::load_gltf(&source).unwrap();
    let mesh = ImportedMesh::from_mesh_data("tri", &imported.meshes[0]);
    let scene = ImportedScene::finish_with_meshes(
        "gltf-scene".to_string(), Vec::new(), Vec::new(), Vec::new(), vec![mesh.clone()],
    ).unwrap();
    let decoded = parse_binary_fbx(&write_binary_fbx(&scene).unwrap()).unwrap();
    assert_eq!(decoded.meshes[0].positions, mesh.positions);
    assert_eq!(decoded.meshes[0].indices, mesh.indices);
    assert_eq!(decoded.meshes[0].report(), mesh.report());
}

#[test]
fn ascii_fbx_imports_mesh_sections() {
    let text = "Mesh: cube\n  vertex: 0 0 0\n  vertex: 1 0 0\n  vertex: 0 1 0\n  normal: 0 0 -1\n  normal: 0 0 -1\n  normal: 0 0 -1\n  uv: 0 0\n  uv: 1 0\n  uv: 0 1\n  face: 0 1 2\n  material: skin\n  blend_shape: smile\n  delta: 0.1 0 0\n  delta: 0 0 0\n  delta: 0 0 0\n";
    let scene = k::production_assets::import_fbx_ascii(text).unwrap();
    assert_eq!(scene.meshes.len(), 1);
    assert_eq!(scene.meshes[0].positions.len(), 3);
    assert_eq!(scene.meshes[0].material_slots, vec!["skin".to_string()]);
    assert_eq!(scene.meshes[0].blend_shapes[0].name, "smile");
    let bytes = write_binary_fbx(&scene).unwrap();
    assert_eq!(parse_binary_fbx(&bytes).unwrap().meshes[0].positions.len(), 3);
}

#[test]
fn mesh_validation_rejects_inconsistent_attributes() {
    assert!(ImportedMesh::new(
        "bad", vec![k::math3d::Vec3::ZERO], vec![k::math3d::Vec3::UP; 2],
        Vec::new(), vec![0], Vec::new(), Vec::new(),
    ).is_err());
    assert!(ImportedMesh::new(
        "bad", vec![k::math3d::Vec3::ZERO], vec![k::math3d::Vec3::UP], Vec::new(),
        vec![7], Vec::new(), Vec::new(),
    ).is_err());
    assert_eq!(MeshValidation::default().max_vertices, 1_000_000);
}
