//! Pixel-level contracts for deterministic transparent software rendering.

use keystone::engine::Engine;
use keystone::geometry::Material;
use keystone::gpu::Renderer;
use keystone::input::ActionState;
use keystone::math3d::Vec3;
use keystone::plugin::GameModule;
use keystone::render::Framebuffer;
use keystone::scene::{Camera, Node, Scene, Transform};
use serde_json::{json, Value};

fn quad() -> keystone::geometry::MeshData {
    keystone::geometry::MeshData::simple(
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

fn transparent_scene(reverse: bool) -> Scene {
    let mut scene = Scene::new("transparent-order");
    scene.camera.position = Vec3::new(0.0, 0.0, 5.0);
    let far = colored_quad("far", Vec3::new(1.0, 0.0, 0.0), 0.25, 0.0);
    let near = colored_quad("near", Vec3::new(0.0, 0.0, 1.0), 0.75, 1.0);
    if reverse {
        scene.add(near).unwrap();
        scene.add(far).unwrap();
    } else {
        scene.add(far).unwrap();
        scene.add(near).unwrap();
    }
    scene
}

struct CaptureGame;

impl GameModule for CaptureGame {
    fn name(&self) -> &str { "transparent-capture" }
    fn build_scene(&self) -> keystone::Result<Scene> { Ok(Scene::new("capture")) }
    fn update(&mut self, _dt: f64, _actions: &ActionState) -> keystone::Result<()> { Ok(()) }
    fn snapshot(&self) -> Value { json!({"time": 0.0}) }
    fn actions(&self) -> Value { json!({"axes": []}) }
    fn status(&self) -> String { "ready".to_string() }
}

#[test]
fn framebuffer_blends_integer_alpha_without_writing_transparent_depth() {
    let mut frame = Framebuffer::new(16, 16);
    frame.clear([100, 50, 25]);
    frame.rasterize_ndc_blended(
        Vec3::new(-1.0, -1.0, 0.2),
        Vec3::new(1.0, -1.0, 0.2),
        Vec3::new(0.0, 1.0, 0.2),
        [255, 0, 0],
        0.5,
    ).unwrap();
    assert_eq!(frame.pixel(8, 8), [178, 25, 12]);

    // A farther opaque triangle still wins because alpha did not write depth.
    frame.rasterize_ndc(
        Vec3::new(-1.0, -1.0, 0.3),
        Vec3::new(1.0, -1.0, 0.3),
        Vec3::new(0.0, 1.0, 0.3),
        [0, 0, 255],
    );
    assert_eq!(frame.pixel(8, 8), [0, 0, 255]);

    let before = frame.as_rgb().to_vec();
    assert!(frame.rasterize_ndc_blended(
        Vec3::new(-1.0, -1.0, 0.1),
        Vec3::new(1.0, -1.0, 0.1),
        Vec3::new(0.0, 1.0, 0.1),
        [255, 255, 255],
        1.5,
    ).is_err());
    assert_eq!(frame.as_rgb(), before);
}

#[test]
fn renderer_sorts_transparent_nodes_back_to_front_independent_of_hierarchy_order() {
    let mut renderer = Renderer::new(32, 32).unwrap();
    let camera = Camera::default();
    let forward = renderer.render(&transparent_scene(false), &camera).unwrap();
    let reverse = renderer.render(&transparent_scene(true), &camera).unwrap();
    assert_eq!(forward.as_rgb(), reverse.as_rgb());
    let center = forward.pixel(16, 16);
    assert!(center[0] > 0, "far red must contribute through alpha: {center:?}");
    assert!(center[2] > center[0], "near blue must dominate far red: {center:?}");
}

#[test]
fn opaque_depth_rejects_transparent_geometry_behind_it() {
    let mut renderer = Renderer::new(32, 32).unwrap();
    let camera = Camera::default();
    let mut scene = Scene::new("depth");
    let opaque = colored_quad("opaque", Vec3::new(0.0, 0.0, 1.0), 1.0, 0.0);
    let behind = colored_quad("behind", Vec3::new(1.0, 0.0, 0.0), 0.5, -1.0);
    scene.add(opaque).unwrap();
    scene.add(behind).unwrap();
    let blocked = renderer.render(&scene, &camera).unwrap();
    assert_eq!(blocked.pixel(16, 16)[0], 0);

    scene.root.children[1].transform.position.z = 1.0;
    let blended = renderer.render(&scene, &camera).unwrap();
    assert!(blended.pixel(16, 16)[0] > 0);
}

#[test]
fn engine_capture_is_order_independent_and_zero_opacity_is_invisible() {
    let directory = std::env::temp_dir().join(format!(
        "keystone_transparent_capture_{}_{}", std::process::id(), line!()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let mut first = Engine::new(CaptureGame, Some(transparent_scene(false))).unwrap();
    let mut second = Engine::new(CaptureGame, Some(transparent_scene(true))).unwrap();
    for engine in [&mut first, &mut second] {
        engine.scene.post.enabled = false;
        engine.frame_graph.set_enabled("shadow", false);
        engine.frame_graph.set_enabled("bloom", false);
        engine.frame_graph.set_enabled("overlay", false);
    }
    let a = first.capture_with_size(directory.join("a.png"), directory.join("a.json"), 32, 32).unwrap();
    let b = second.capture_with_size(directory.join("b.png"), directory.join("b.json"), 32, 32).unwrap();
    assert_eq!(a["image"]["png_sha256"], b["image"]["png_sha256"]);

    let mut invisible_scene = Scene::new("invisible");
    invisible_scene.camera.position = Vec3::new(0.0, 0.0, 5.0);
    invisible_scene.add(colored_quad("glass", Vec3::new(1.0, 0.0, 0.0), 0.0, 0.0)).unwrap();
    let mut invisible = Engine::new(CaptureGame, Some(invisible_scene)).unwrap();
    invisible.scene.post.enabled = false;
    invisible.frame_graph.set_enabled("shadow", false);
    invisible.frame_graph.set_enabled("bloom", false);
    invisible.frame_graph.set_enabled("overlay", false);
    let hidden = invisible.capture_with_size(directory.join("hidden.png"), directory.join("hidden.json"), 32, 32).unwrap();
    let mut empty_scene = Scene::new("empty");
    empty_scene.camera.position = Vec3::new(0.0, 0.0, 5.0);
    let mut empty = Engine::new(CaptureGame, Some(empty_scene)).unwrap();
    empty.scene.post.enabled = false;
    empty.frame_graph.set_enabled("shadow", false);
    empty.frame_graph.set_enabled("bloom", false);
    empty.frame_graph.set_enabled("overlay", false);
    let clear = empty.capture_with_size(directory.join("clear.png"), directory.join("clear.json"), 32, 32).unwrap();
    assert_eq!(hidden["image"]["png_sha256"], clear["image"]["png_sha256"]);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn invalid_authored_opacity_is_rejected_instead_of_silently_clamped() {
    let mut scene = Scene::new("invalid");
    let mut node = colored_quad("invalid", Vec3::ONE, 0.5, 0.0);
    node.material.as_mut().unwrap().opacity = f64::NAN;
    scene.add(node).unwrap();
    let mut renderer = Renderer::new(8, 8).unwrap();
    assert!(renderer.render(&scene, &Camera::default()).is_err());
}

#[test]
fn explicit_opaque_opacity_keeps_the_legacy_pixel_path() {
    let mut renderer = Renderer::new(32, 32).unwrap();
    let camera = Camera::default();
    let mut default_scene = Scene::new("default");
    let mut node = Node::new("cube").with_id("cube").unwrap();
    node.mesh = Some(quad());
    node.material = Some(Material::default());
    node.material.as_mut().unwrap().color = Vec3::new(0.2, 0.4, 0.6);
    default_scene.add(node).unwrap();
    let mut explicit_scene = Scene::new("explicit");
    explicit_scene.add(colored_quad("cube", Vec3::new(0.2, 0.4, 0.6), 1.0, 0.0)).unwrap();
    let default = renderer.render(&default_scene, &camera).unwrap();
    let explicit = renderer.render(&explicit_scene, &camera).unwrap();
    assert_eq!(default.as_rgb(), explicit.as_rgb());
}
