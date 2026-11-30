//! GPU deferred lighting fragment-pass contracts.

use keystone::clustered_lighting::CLUSTERED_LIGHTING_SHADER; // aikit:allow-secret -- Rust module path, not a credential
#[cfg(feature = "gpu")]
use keystone::math3d::Vec3;

#[test]
fn deferred_shader_reads_gbuffer_and_cluster_storage() {
    assert!(CLUSTERED_LIGHTING_SHADER.contains("textureLoad(depth_tex"));
    assert!(CLUSTERED_LIGHTING_SHADER.contains("textureLoad(albedo_tex"));
    assert!(CLUSTERED_LIGHTING_SHADER.contains("textureLoad(normal_tex"));
    assert!(CLUSTERED_LIGHTING_SHADER.contains("var<storage, read> lights"));
    assert!(CLUSTERED_LIGHTING_SHADER.contains("var<storage, read> counts"));
    assert!(CLUSTERED_LIGHTING_SHADER.contains("var<storage, read> indices"));
    assert!(CLUSTERED_LIGHTING_SHADER.contains("var<storage, read> gi"));
    assert!(CLUSTERED_LIGHTING_SHADER.contains("@fragment"));
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_deferred_lighting_respects_depth_and_light_count() {
    let Some(device) = keystone::gpu_device::WgpuDevice::new() else { return; };
    let mut scene = keystone::scene::Scene::new("deferred");
    let mut node = keystone::scene::Node::new("cube");
    node.mesh = Some(keystone::primitives::cube_default());
    scene.add(node).unwrap();
    let nodes: Vec<&keystone::scene::Node> = scene.root.children.iter().collect();
    let camera = keystone::camera::PerspectiveCamera::new(Vec3::new(0.0, 2.0, 6.0), 0.0, 0.0);
    let probe_grid = keystone::lightmapping::ProbeGrid::new(Vec3::ZERO, Vec3::new(10.0, 10.0, 10.0), [2, 2, 2]).unwrap();
    let bake = keystone::lightmapping::bake_grid(&probe_grid, &[keystone::scene::DirectionalLight::default()], &[], 2).unwrap();
    let atlas = keystone::lightmapping::LightmapAtlas::from_bake(&probe_grid, &bake).unwrap();
    let sources = (0..8).map(|i| {
        keystone::clustered_lighting::PointLight::new(
            Vec3::new(i as f64 * 0.5 + 1.0, 1.0, 1.0), 12.0, Vec3::ONE, 0.2 + i as f64 * 0.05,
        ).unwrap()
    }).collect::<Vec<_>>();
    let dark = device.render_clustered_scene(&nodes, &camera, &[], &probe_grid, &atlas, 64, 48).unwrap();
    let lit = device.render_clustered_scene(&nodes, &camera, &sources, &probe_grid, &atlas, 64, 48).unwrap();
    assert_eq!(dark.len(), 64 * 48 * 3);
    assert_eq!(dark, device.render_clustered_scene(&nodes, &camera, &[], &probe_grid, &atlas, 64, 48).unwrap());
    // The empty background stays black through the G-buffer depth test.
    assert_eq!(&dark[0..3], &[0, 0, 0]);
    // Cluster lights change the lit pixels produced by the fragment pass.
    assert!(lit.iter().zip(dark.iter()).any(|(a, b)| a > b));
}
