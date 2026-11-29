//! Clustered many-light shading with GI probe sampling contracts.

use keystone as k;
use k::clustered_lighting::{
    benchmark_clustered, shade_point, ClusterGrid, ClusteredBenchmark, PointLight,
};
use k::lightmapping::{bake_grid, LightmapAtlas, ProbeGrid};
use k::math3d::Vec3;
use k::scene::DirectionalLight;

fn grid() -> ClusterGrid {
    ClusterGrid::new(Vec3::ZERO, Vec3::new(10.0, 10.0, 10.0), [2, 2, 2]).unwrap()
}

fn light(x: f64, radius: f64) -> PointLight {
    PointLight::new(Vec3::new(x, 1.0, 1.0), radius, Vec3::ONE, 1.0).unwrap()
}

fn probes() -> (ProbeGrid, LightmapAtlas) {
    let grid = ProbeGrid::new(Vec3::ZERO, Vec3::new(10.0, 10.0, 10.0), [2, 2, 2]).unwrap();
    let bake = bake_grid(&grid, &[DirectionalLight::default()], &[], 2).unwrap();
    let atlas = LightmapAtlas::from_bake(&grid, &bake).unwrap();
    (grid, atlas)
}

#[test]
fn cluster_grid_is_deterministic_and_bounded() {
    let g = grid();
    assert_eq!(g, grid());
    assert_eq!(g.report()["clusters"], 8);
    assert_eq!(g.cluster_index(Vec3::ZERO), Some(0));
    assert_eq!(g.cluster_index(Vec3::new(20.0, 0.0, 0.0)), None);
    let bounds = g.cluster_bounds(0).unwrap();
    assert!(bounds.0.x <= bounds.1.x);
    assert!(g.cluster_bounds(99).is_none());
    assert!(ClusterGrid::new(Vec3::ZERO, Vec3::ONE, [0, 1, 1]).is_err());
}

#[test]
fn lights_are_culled_into_clusters() {
    let g = grid();
    let assignment = g.cull(&[light(1.0, 2.0), light(9.0, 1.0)]).unwrap();
    assert_eq!(assignment.len(), 8);
    let first = assignment[g.cluster_index(Vec3::new(1.0, 1.0, 1.0)).unwrap()].clone();
    assert_eq!(first, vec![0]);
    let last = assignment[g.cluster_index(Vec3::new(9.0, 1.0, 1.0)).unwrap()].clone();
    assert_eq!(last, vec![1]);
    assert_eq!(assignment, g.cull(&[light(1.0, 2.0), light(9.0, 1.0)]).unwrap());
    assert!(PointLight::new(Vec3::ZERO, 0.0, Vec3::ONE, 1.0).is_err());
}

#[test]
fn many_lights_and_gi_change_shaded_pixels() {
    let g = grid();
    let (probe_grid, atlas) = probes();
    let point = Vec3::new(1.0, 1.0, 1.0);
    let normal = Vec3::UP;
    let albedo = [200, 180, 160];
    let none = shade_point(&g, &[], &probe_grid, &atlas, point, normal, albedo, [0.1, 0.1, 0.1]);
    let one = shade_point(&g, &[light(1.0, 2.0)], &probe_grid, &atlas, point, normal, albedo, [0.1, 0.1, 0.1]);
    let many = shade_point(&g, &[light(1.0, 2.0), light(1.5, 2.0)], &probe_grid, &atlas,
        point, normal, albedo, [0.1, 0.1, 0.1]);
    assert!(one[0] >= none[0]);
    assert!(many[0] >= one[0]);
    assert_eq!(one, shade_point(&g, &[light(1.0, 2.0)], &probe_grid, &atlas, point, normal, albedo, [0.1, 0.1, 0.1]));
}

#[test]
fn clustered_benchmark_reports_shape() {
    let benchmark = benchmark_clustered(8, 32, 3);
    assert_eq!(benchmark.clusters, 8);
    assert_eq!(benchmark.lights, 32);
    assert!(benchmark.median_ns > 0);
    assert_eq!(benchmark.report()["clusters"], 8);
    assert_eq!(ClusteredBenchmark::default().clusters, 0);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_clustered_screenshot_is_deterministic() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else {
        println!("no GPU adapter; skipping clustered screenshot check");
        return;
    };
    let mut scene = k::scene::Scene::new("clustered");
    let mut node = k::scene::Node::new("cube");
    node.mesh = Some(k::primitives::cube_default());
    scene.add(node).unwrap();
    let nodes: Vec<&k::scene::Node> = scene.root.children.iter().collect();
    let camera = k::camera::PerspectiveCamera::new(Vec3::new(0.0, 2.0, 6.0), 0.0, 0.0);
    let lights = (0..8).map(|i| {
        k::clustered_lighting::PointLight::new(
            Vec3::new(i as f64 * 0.5 + 1.0, 1.0, 1.0), 12.0, Vec3::ONE, 0.2 + i as f64 * 0.05,
        ).unwrap()
    }).collect::<Vec<_>>();
    let (probe_grid, atlas) = probes();
    let first = device.render_clustered_scene(&nodes, &camera, &lights, &probe_grid, &atlas, 64, 48).unwrap();
    let second = device.render_clustered_scene(&nodes, &camera, &lights, &probe_grid, &atlas, 64, 48).unwrap();
    assert_eq!(first.len(), 64 * 48 * 3);
    assert_eq!(first, second);
    assert!(first.chunks_exact(3).any(|p| p[0] > 0 || p[1] > 0 || p[2] > 0));
    let fewer = device.render_clustered_scene(&nodes, &camera, &lights[..2], &probe_grid, &atlas, 64, 48).unwrap();
    assert_ne!(first, fewer, "light count must change clustered pixels");
}
