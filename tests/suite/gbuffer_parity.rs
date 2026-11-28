//! Deterministic G-buffer and deferred lighting contracts.

use keystone as k;
use k::camera::PerspectiveCamera;
use k::frame_graph::{FrameGraph, PassKind};
use k::gbuffer::{deferred_lighting, rasterize_mesh, GBuffer};
use k::geometry::MeshData;
use k::math3d::{Mat4, Vec3};
use k::render::Framebuffer;
use k::scene::{DirectionalLight, PostSettings};

fn light(direction: Vec3, intensity: f64) -> DirectionalLight {
    DirectionalLight::new(direction, Vec3::ONE, intensity).unwrap()
}

#[test]
fn gbuffer_writes_with_depth_test_and_reports_deterministically() {
    let mut buffer = GBuffer::new(4, 4);
    assert!(buffer.write(1, 1, [200, 100, 50], Vec3::UP, 5.0));
    assert!(!buffer.write(1, 1, [10, 10, 10], Vec3::RIGHT, 6.0));
    assert!(buffer.write(1, 1, [10, 10, 10], Vec3::RIGHT, 4.0));
    assert!(!buffer.write(9, 9, [0, 0, 0], Vec3::UP, 1.0));
    let sample = buffer.at(1, 1).unwrap();
    assert_eq!(sample.albedo, [10, 10, 10]);
    assert_eq!(sample.normal, Vec3::RIGHT);
    assert_eq!(sample.depth, 4.0);
    assert!(buffer.at(0, 0).unwrap().depth.is_infinite());
    assert_eq!(buffer.report(), buffer.report());
    assert!(buffer.report()["width"].is_number());
}

fn quad() -> MeshData {
    let mut mesh = MeshData::default();
    mesh.positions = vec![
        Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, -1.0, 0.0), Vec3::new(0.0, 1.0, 0.0),
    ];
    mesh.normals = vec![Vec3::FORWARD; 3];
    mesh.indices = vec![0, 1, 2];
    mesh
}

#[test]
fn rasterized_mesh_fills_albedo_normal_and_depth() {
    let camera = PerspectiveCamera::new(Vec3::new(0.0, 0.0, 4.0), 0.0, 0.0);
    let mvp = camera.view_projection(1.0).unwrap();
    let mut buffer = GBuffer::new(16, 16);
    let written = rasterize_mesh(&mut buffer, &quad(), Mat4::identity(), mvp, [180, 90, 45]).unwrap();
    assert!(written > 0);
    let centre = buffer.at(8, 8).unwrap();
    assert_eq!(centre.albedo, [180, 90, 45]);
    assert_eq!(centre.normal, Vec3::FORWARD);
    assert!(centre.depth.is_finite());
    let mut again = GBuffer::new(16, 16);
    rasterize_mesh(&mut again, &quad(), Mat4::identity(), mvp, [180, 90, 45]).unwrap();
    assert_eq!(buffer.report(), again.report());
}

#[test]
fn deferred_lighting_responds_to_lights_and_is_reproducible() {
    let camera = PerspectiveCamera::new(Vec3::new(0.0, 0.0, 4.0), 0.0, 0.0);
    let mvp = camera.view_projection(1.0).unwrap();
    let mut buffer = GBuffer::new(16, 16);
    rasterize_mesh(&mut buffer, &quad(), Mat4::identity(), mvp, [180, 90, 45]).unwrap();
    let ambient_only = deferred_lighting(&buffer, &[], Vec3::new(0.2, 0.2, 0.2)).unwrap();
    let lit = deferred_lighting(
        &buffer, &[light(Vec3::new(0.0, 0.0, 1.0), 2.0)], Vec3::new(0.2, 0.2, 0.2),
    ).unwrap();
    let pixel_ambient = ambient_only.pixel(8, 8);
    let pixel_lit = lit.pixel(8, 8);
    assert!(pixel_lit[0] > pixel_ambient[0], "a facing light must brighten the surface");
    assert_eq!(lit.as_rgb(), deferred_lighting(
        &buffer, &[light(Vec3::new(0.0, 0.0, 1.0), 2.0)], Vec3::new(0.2, 0.2, 0.2),
    ).unwrap().as_rgb());
    assert!(pixel_ambient[0] > 0);
}

#[test]
fn frame_graph_gbuffer_stages_are_opt_in() {
    let mut graph = FrameGraph::new();
    assert_eq!(graph.report()["passes"].as_array().unwrap().len(), 10);
    assert!(graph.passes().iter().any(|p| p.kind == PassKind::GBuffer));
    assert!(graph.passes().iter().any(|p| p.kind == PassKind::DeferredLighting));
    assert!(!graph.is_enabled("gbuffer"));
    assert!(!graph.is_enabled("deferred"));
    let post = PostSettings { enabled: false, ..PostSettings::default() };
    let mut frame = Framebuffer::new(16, 16);
    frame.clear([10, 10, 10]);
    let before = frame.pixel(8, 8);

    let camera = PerspectiveCamera::new(Vec3::new(0.0, 0.0, 4.0), 0.0, 0.0);
    let mvp = camera.view_projection(1.0).unwrap();
    let mut buffer = GBuffer::new(16, 16);
    rasterize_mesh(&mut buffer, &quad(), Mat4::identity(), mvp, [180, 90, 45]).unwrap();
    let lights = [light(Vec3::new(0.0, 0.0, 1.0), 2.0)];
    graph.execute_gbuffer(&mut frame, Some(&buffer), &lights, Vec3::new(0.2, 0.2, 0.2), &post);
    assert_eq!(frame.pixel(8, 8), before);
    assert!(graph.set_enabled("deferred", true));
    graph.execute_gbuffer(&mut frame, Some(&buffer), &lights, Vec3::new(0.2, 0.2, 0.2), &post);
    assert_ne!(frame.pixel(8, 8), before);
}

#[cfg(feature = "shader")]
#[test]
fn gbuffer_shaders_validate_with_naga() {
    for source in [
        include_str!("../../assets/shaders/gbuffer.wgsl"),
        include_str!("../../assets/shaders/gbuffer_lighting.wgsl"),
    ] {
        naga::front::wgsl::parse_str(source).unwrap_or_else(|error| panic!("invalid WGSL: {error}"));
    }
}

#[cfg(feature = "gpu")]
#[test]
fn wgpu_gbuffer_mrt_is_deterministic() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else {
        println!("no GPU adapter; skipping G-buffer integration check");
        return;
    };
    let camera = PerspectiveCamera::new(Vec3::new(0.0, 2.0, 6.0), 0.0, 0.0);
    let mut scene = k::scene::Scene::new("gbuffer");
    let mut node = k::scene::Node::new("cube");
    node.mesh = Some(k::primitives::cube_default());
    scene.add(node).unwrap();
    let nodes: Vec<&k::scene::Node> = scene.root.children.iter().collect();
    let lights = [light(Vec3::new(-0.4, -1.0, -0.6), 2.0)];
    let first = device.render_scene_gbuffer(&nodes, &camera, &lights, Vec3::new(0.2, 0.2, 0.2), 64, 48).unwrap();
    let second = device.render_scene_gbuffer(&nodes, &camera, &lights, Vec3::new(0.2, 0.2, 0.2), 64, 48).unwrap();
    assert_eq!(first.len(), 64 * 48 * 3);
    assert_eq!(first, second);
}
