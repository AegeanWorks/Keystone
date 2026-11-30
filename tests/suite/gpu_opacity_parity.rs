//! Hardware pixel contracts for authored opacity in wgpu scene paths.

#![cfg(feature = "gpu")]

use keystone::camera::PerspectiveCamera;
use keystone::geometry::{Material, MeshData};
use keystone::gpu_device::WgpuDevice;
use keystone::math3d::Vec3;
use keystone::scene::{DirectionalLight, Node, Transform}; // aikit:allow-secret -- Rust module path, not a credential

fn quad() -> MeshData {
    MeshData::simple(
        vec![
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(-1.0, 1.0, 0.0),
        ],
        vec![Vec3::new(0.0, 0.0, 1.0); 4],
        vec![[0.0, 0.0]; 4],
        vec![0, 1, 2, 0, 2, 3],
    ).unwrap()
}

fn colored_quad(id: &str, color: Vec3, opacity: f64, z: f64) -> Node {
    let mut node = Node::new(id).with_id(id).unwrap();
    node.mesh = Some(quad());
    node.material = Some(Material::default().with_opacity(opacity).unwrap());
    node.material.as_mut().unwrap().color = color;
    node.transform = Transform::with_position(Vec3::new(0.0, 0.0, z)).unwrap();
    node
}

fn camera() -> PerspectiveCamera {
    PerspectiveCamera::new(Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0)
}

fn center(pixels: &[u8], width: usize, height: usize) -> [u8; 3] {
    let offset = ((height / 2) * width + width / 2) * 3;
    [pixels[offset], pixels[offset + 1], pixels[offset + 2]]
}

#[test]
fn unlit_scene_blends_and_sorts_transparent_nodes() {
    let Some(device) = WgpuDevice::new() else { return; };
    let far = colored_quad("far", Vec3::new(1.0, 0.0, 0.0), 0.25, 0.0);
    let near = colored_quad("near", Vec3::new(0.0, 0.0, 1.0), 0.75, 1.0);
    let forward = device.render_scene(&[&far, &near], &camera(), 32, 32).unwrap();
    let reverse = device.render_scene(&[&near, &far], &camera(), 32, 32).unwrap();
    assert!(forward == reverse, "transparent order must not depend on hierarchy order");
    let pixel = center(&forward, 32, 32);
    assert!(pixel[0] > 0, "far red must contribute through alpha: {pixel:?}");
    assert!(pixel[2] > pixel[0], "near blue must dominate: {pixel:?}");
}

#[test]
fn lit_scene_forwards_opacity_without_losing_alpha() {
    let Some(device) = WgpuDevice::new() else { return; };
    let far = colored_quad("far", Vec3::new(1.0, 0.0, 0.0), 0.25, 0.0);
    let near = colored_quad("near", Vec3::new(0.0, 0.0, 1.0), 0.75, 1.0);
    let light = DirectionalLight::new(Vec3::new(0.0, 0.0, -1.0), Vec3::ONE, 1.0).unwrap();
    let forward = device.render_scene_lit(&[&far, &near], &camera(), light, Vec3::new(0.2, 0.2, 0.2), 32, 32).unwrap();
    let reverse = device.render_scene_lit(&[&near, &far], &camera(), light, Vec3::new(0.2, 0.2, 0.2), 32, 32).unwrap();
    assert!(forward == reverse, "lit transparent order must be stable");
    let pixel = center(&forward, 32, 32);
    assert!(pixel[0] > 0 && pixel[2] > pixel[0], "lit transparency must blend: {pixel:?}");
}

#[test]
fn pbr_scene_blends_and_sorts_transparent_nodes() {
    let Some(device) = WgpuDevice::new() else { return; };
    let far = colored_quad("far", Vec3::new(1.0, 0.0, 0.0), 0.25, 0.0);
    let near = colored_quad("near", Vec3::new(0.0, 0.0, 1.0), 0.75, 1.0);
    let light = DirectionalLight::new(Vec3::new(0.0, 0.0, -1.0), Vec3::ONE, 1.0).unwrap();
    let forward = device.render_scene_pbr(
        &[&far, &near], &camera(), light, Vec3::new(0.2, 0.2, 0.2),
        keystone::pbr::ToneMapping::None, 1.0, 32, 32,
    ).unwrap();
    let reverse = device.render_scene_pbr(
        &[&near, &far], &camera(), light, Vec3::new(0.2, 0.2, 0.2),
        keystone::pbr::ToneMapping::None, 1.0, 32, 32,
    ).unwrap();
    assert!(forward == reverse, "PBR transparent order must be stable");
    let near_only = device.render_scene_pbr(
        &[&near], &camera(), light, Vec3::new(0.2, 0.2, 0.2),
        keystone::pbr::ToneMapping::None, 1.0, 32, 32,
    ).unwrap();
    let pixel = center(&forward, 32, 32);
    assert!(pixel[0] > center(&near_only, 32, 32)[0], "far PBR red must contribute through alpha");
}

#[test]
fn shadowed_scene_blends_and_sorts_transparent_nodes() {
    let Some(device) = WgpuDevice::new() else { return; };
    let far = colored_quad("far", Vec3::new(1.0, 0.0, 0.0), 0.25, 0.0);
    let near = colored_quad("near", Vec3::new(0.0, 0.0, 1.0), 0.75, 1.0);
    let light = DirectionalLight::new(Vec3::new(0.0, 0.0, -1.0), Vec3::ONE, 1.0).unwrap();
    let forward = device.render_scene_shadowed(
        &[&far, &near], &camera(), light, Vec3::new(0.2, 0.2, 0.2), true, false, 32, 32,
    ).unwrap();
    let reverse = device.render_scene_shadowed(
        &[&near, &far], &camera(), light, Vec3::new(0.2, 0.2, 0.2), true, false, 32, 32,
    ).unwrap();
    assert!(forward == reverse, "shadowed transparent order must be stable");
    let near_only = device.render_scene_shadowed(
        &[&near], &camera(), light, Vec3::new(0.2, 0.2, 0.2), true, false, 32, 32,
    ).unwrap();
    assert!(center(&forward, 32, 32)[0] > center(&near_only, 32, 32)[0],
            "far shadowed red must contribute through alpha");
}

#[test]
fn textured_content_blends_and_sorts_transparent_nodes() {
    let Some(device) = WgpuDevice::new() else { return; };
    let far = colored_quad("far", Vec3::new(1.0, 0.0, 0.0), 0.25, 0.0);
    let near = colored_quad("near", Vec3::new(0.0, 0.0, 1.0), 0.75, 1.0);
    let light = DirectionalLight::new(Vec3::new(0.0, 0.0, -1.0), Vec3::ONE, 1.0).unwrap();
    let texture = keystone::texture::TextureData::new(
        2, 2, vec![255; 16], "white",
    ).unwrap();
    let forward = device.render_content_scene(&[&far, &near], &camera(), light, &texture, 0, 32, 32).unwrap();
    let reverse = device.render_content_scene(&[&near, &far], &camera(), light, &texture, 0, 32, 32).unwrap();
    assert!(forward == reverse, "content transparent order must be stable");
    let near_only = device.render_content_scene(&[&near], &camera(), light, &texture, 0, 32, 32).unwrap();
    assert!(center(&forward, 32, 32)[0] > center(&near_only, 32, 32)[0],
            "far textured red must contribute through alpha");
}

#[test]
fn content_and_shadowed_paths_skip_zero_and_reject_invalid_opacity() {
    let Some(device) = WgpuDevice::new() else { return; };
    let hidden = colored_quad("hidden", Vec3::new(1.0, 0.0, 0.0), 0.0, 0.0);
    let texture = keystone::texture::TextureData::new(
        2, 2, vec![255; 16], "white",
    ).unwrap();
    let light = DirectionalLight::default();
    let clear_content = device.render_content_scene(&[], &camera(), light, &texture, 0, 32, 32).unwrap();
    let hidden_content = device.render_content_scene(&[&hidden], &camera(), light, &texture, 0, 32, 32).unwrap();
    assert!(clear_content == hidden_content, "zero-opacity content must be invisible");
    let clear_shadow = device.render_scene_shadowed(
        &[], &camera(), light, Vec3::ZERO, true, false, 32, 32,
    ).unwrap();
    let hidden_shadow = device.render_scene_shadowed(
        &[&hidden], &camera(), light, Vec3::ZERO, true, false, 32, 32,
    ).unwrap();
    assert!(clear_shadow == hidden_shadow, "zero-opacity shadowed content must be invisible");

    let mut invalid = colored_quad("invalid", Vec3::ONE, 0.5, 0.0);
    invalid.material.as_mut().unwrap().opacity = f64::NAN;
    assert!(device.render_content_scene(&[&invalid], &camera(), light, &texture, 0, 32, 32).is_err());
    assert!(device.render_scene_shadowed(
        &[&invalid], &camera(), light, Vec3::ZERO, true, false, 32, 32,
    ).is_err());
}

#[test]
fn opaque_nodes_keep_distinct_dynamic_uniforms() {
    let Some(device) = WgpuDevice::new() else { return; };
    let mut left = colored_quad("left", Vec3::new(1.0, 0.0, 0.0), 1.0, 0.0);
    let mut right = colored_quad("right", Vec3::new(0.0, 0.0, 1.0), 1.0, 0.0);
    left.transform.position.x = -1.2;
    right.transform.position.x = 1.2;
    let pixels = device.render_scene(&[&left, &right], &camera(), 32, 32).unwrap();
    let left_offset = (16 * 32 + 8) * 3;
    let right_offset = (16 * 32 + 24) * 3;
    assert!(pixels[left_offset] > pixels[left_offset + 2]);
    assert!(pixels[right_offset + 2] > pixels[right_offset]);
}

#[test]
fn zero_opacity_is_invisible_and_invalid_opacity_is_rejected() {
    let Some(device) = WgpuDevice::new() else { return; };
    let hidden = colored_quad("hidden", Vec3::new(1.0, 0.0, 0.0), 0.0, 0.0);
    let clear = device.render_scene(&[], &camera(), 32, 32).unwrap();
    let invisible = device.render_scene(&[&hidden], &camera(), 32, 32).unwrap();
    assert!(clear == invisible, "zero opacity must not change pixels");

    let mut invalid = colored_quad("invalid", Vec3::ONE, 0.5, 0.0);
    invalid.material.as_mut().unwrap().opacity = f64::NAN;
    assert!(device.render_scene(&[&invalid], &camera(), 32, 32).is_err());
    assert!(device.render_scene_lit(
        &[&invalid], &camera(),
        DirectionalLight::default(), Vec3::ZERO, 32, 32,
    ).is_err());
}
