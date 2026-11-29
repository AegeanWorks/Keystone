//! GPU compute clustered light culling contracts.

use keystone as k;
use k::clustered_lighting::{benchmark_clustered, CLUSTER_CULL_SHADER};
#[cfg(feature = "gpu")]
use k::clustered_lighting::{ClusterGrid, PointLight};
#[cfg(feature = "gpu")]
use k::math3d::Vec3;

#[cfg(feature = "gpu")]
fn grid() -> ClusterGrid {
    ClusterGrid::new(Vec3::new(-10.0, -10.0, -10.0), Vec3::new(10.0, 10.0, 10.0), [4, 4, 4]).unwrap()
}

#[cfg(feature = "gpu")]
fn lights() -> Vec<PointLight> {
    (0..8).map(|i| {
        PointLight::new(Vec3::new(i as f64 * 0.5 + 1.0, 1.0, 1.0), 12.0, Vec3::ONE, 0.2 + i as f64 * 0.05).unwrap()
    }).collect()
}

#[test]
fn compute_shader_declares_storage_buffers_and_atomic_culling() {
    assert!(CLUSTER_CULL_SHADER.contains("@compute"));
    assert!(CLUSTER_CULL_SHADER.contains("@workgroup_size"));
    assert!(CLUSTER_CULL_SHADER.contains("var<storage, read>"));
    assert!(CLUSTER_CULL_SHADER.contains("var<storage, read_write>"));
    assert!(CLUSTER_CULL_SHADER.contains("atomicAdd"));
    assert!(CLUSTER_CULL_SHADER.contains("fn cs_main"));
    assert_eq!(benchmark_clustered(4, 8, 2).clusters, 4);
}

#[cfg(feature = "gpu")]
#[test]
fn gpu_culling_matches_cpu_reference() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let g = grid();
    let sources = lights();
    let gpu = device.cull_clusters_gpu(&g, &sources).unwrap();
    let cpu = g.cull(&sources).unwrap();
    assert_eq!(gpu.workgroup_size, 64);
    assert_eq!(gpu.dispatch_groups, (cpu.len() as u32).div_ceil(64));
    assert_eq!(gpu.clusters, cpu.len());
    assert_eq!(gpu.max_per_cluster, 16);
    let converted: Vec<Vec<usize>> = gpu.lists.iter()
        .map(|list| list.iter().map(|index| *index as usize).collect()).collect();
    assert_eq!(converted, cpu);
    let report = device.clustered_gpu_report(&g, &sources).unwrap();
    assert_eq!(report["backend"], "wgpu-compute");
    assert_eq!(report["dispatch_groups"], (cpu.len() as u32).div_ceil(64));
}

#[cfg(feature = "gpu")]
#[test]
fn gpu_culling_is_deterministic() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let g = grid();
    let sources = lights();
    assert_eq!(device.cull_clusters_gpu(&g, &sources).unwrap(), device.cull_clusters_gpu(&g, &sources).unwrap());
}

#[cfg(feature = "gpu")]
#[test]
fn gpu_culling_empty_lights_gives_empty_assignments() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let g = grid();
    let gpu = device.cull_clusters_gpu(&g, &[]).unwrap();
    assert!(gpu.lists.iter().all(|list| list.is_empty()));
    assert!(device.cull_clusters_gpu(&g, &[]).unwrap().lists.iter().all(|list| list.is_empty()));
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_gpu_culled_screenshot_depends_on_light_count() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut scene = k::scene::Scene::new("gpu-cull");
    let mut node = k::scene::Node::new("cube");
    node.mesh = Some(k::primitives::cube_default());
    scene.add(node).unwrap();
    let nodes: Vec<&k::scene::Node> = scene.root.children.iter().collect();
    let camera = k::camera::PerspectiveCamera::new(Vec3::new(0.0, 2.0, 6.0), 0.0, 0.0);
    let probe_grid = k::lightmapping::ProbeGrid::new(Vec3::ZERO, Vec3::new(10.0, 10.0, 10.0), [2, 2, 2]).unwrap();
    let bake = k::lightmapping::bake_grid(&probe_grid, &[k::scene::DirectionalLight::default()], &[], 2).unwrap();
    let atlas = k::lightmapping::LightmapAtlas::from_bake(&probe_grid, &bake).unwrap();
    let many = device.render_clustered_scene(&nodes, &camera, &lights(), &probe_grid, &atlas, 64, 48).unwrap();
    let few = device.render_clustered_scene(&nodes, &camera, &lights()[..2], &probe_grid, &atlas, 64, 48).unwrap();
    assert_eq!(many.len(), 64 * 48 * 3);
    assert_eq!(many, device.render_clustered_scene(&nodes, &camera, &lights(), &probe_grid, &atlas, 64, 48).unwrap());
    assert_ne!(many, few, "GPU culling must change clustered pixels with light count");
}
