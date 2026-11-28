//! Embedded FBX texture and material-slot import contracts.

use keystone as k;
use k::content_pipeline::{decode_embedded_textures, import_production_asset};
use k::embedded_textures::{data_uri, decode_data_uri, decode_embedded, EmbeddedImage, TextureSlot};
use k::fbx_binary::{parse_binary_fbx, write_binary_fbx};
use k::production_assets::ImportedScene;

fn png() -> Vec<u8> {
    let mut rgba = Vec::new();
    for y in 0..2 { for x in 0..2 {
        rgba.extend_from_slice(&[(x * 120) as u8, (y * 120) as u8, 200, 255]);
    }}
    let texture = k::texture::TextureData::new(2, 2, rgba, "embedded").unwrap();
    k::texture_authoring::encode_rgba_png(&texture).unwrap()
}

fn image() -> EmbeddedImage {
    EmbeddedImage::new("swatch", "image/png", png()).unwrap()
}

fn slot() -> TextureSlot {
    TextureSlot::new("skin", "swatch", 0, "repeat").unwrap()
}

fn scene_with_textures() -> ImportedScene {
    ImportedScene::finish_with_textures(
        "textured".to_string(), Vec::new(), Vec::new(), Vec::new(), Vec::new(),
        vec![image()], vec![slot()],
    ).unwrap()
}

#[test]
fn embedded_images_and_slots_are_validated() {
    assert!(EmbeddedImage::new("", "image/png", png()).is_err());
    assert!(EmbeddedImage::new("a", "image/gif", png()).is_err());
    assert!(EmbeddedImage::new("a", "image/png", Vec::new()).is_err());
    assert!(TextureSlot::new("", "swatch", 0, "repeat").is_err());
    assert!(TextureSlot::new("skin", "swatch", 0, "mirror").is_err());
    let decoded = decode_embedded(&image()).unwrap();
    assert_eq!((decoded.width, decoded.height), (2, 2));
    assert_eq!(decoded.rgba.len(), 16);
    assert!(ImportedScene::finish_with_textures(
        "bad".to_string(), Vec::new(), Vec::new(), Vec::new(), Vec::new(),
        vec![image()], vec![TextureSlot::new("skin", "missing", 0, "repeat").unwrap()],
    ).is_err());
}

#[test]
fn data_uris_round_trip_bytes() {
    let uri = data_uri("image/png", &png());
    assert!(uri.starts_with("data:image/png;base64,"));
    assert_eq!(decode_data_uri(&uri).unwrap(), png());
    assert!(decode_data_uri("not a uri").is_err());
}

#[test]
fn binary_fbx_embeds_images_and_texture_slots() {
    let source = scene_with_textures();
    let bytes = write_binary_fbx(&source).unwrap();
    let decoded = parse_binary_fbx(&bytes).unwrap();
    assert_eq!(decoded.report(), source.report());
    assert_eq!(decoded.textures.len(), 1);
    assert_eq!(decoded.textures[0].bytes, source.textures[0].bytes);
    assert_eq!(decoded.texture_slots, source.texture_slots);
    assert_eq!(decode_embedded(&decoded.textures[0]).unwrap().rgba,
        decode_embedded(&source.textures[0]).unwrap().rgba);
    assert_eq!(write_binary_fbx(&source).unwrap(), bytes);
}

#[test]
fn gltf_embedded_texture_parity() {
    let uri = data_uri("image/png", &png());
    let document = serde_json::json!({
        "asset": {"version": "2.0"},
        "images": [{"uri": uri}],
        "buffers": [], "meshes": [], "nodes": [],
    }).to_string().into_bytes();
    let source = k::gltf::read_source(&document, None).unwrap();
    let imported = k::gltf::load_gltf(&source).unwrap();
    assert_eq!(imported.textures.len(), 1);
    let from_fbx = decode_embedded(&image()).unwrap();
    assert_eq!(imported.textures[0].rgba, from_fbx.rgba);
}

#[test]
fn pipeline_decodes_embedded_textures() {
    let path = std::env::temp_dir().join(format!("keystone_embedded_{}.fbx", std::process::id()));
    std::fs::write(&path, write_binary_fbx(&scene_with_textures()).unwrap()).unwrap();
    let scene = import_production_asset(&path).unwrap();
    let textures = decode_embedded_textures(&scene).unwrap();
    assert_eq!(textures.len(), 1);
    assert_eq!(textures[0].rgba, decode_embedded(&image()).unwrap().rgba);
    let _ = std::fs::remove_file(path);
}
