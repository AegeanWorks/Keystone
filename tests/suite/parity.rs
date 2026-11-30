//! Cross-language parity checks: vectors below were produced by the original
//! Python engine (`python -c ...`) and must be reproduced by the Rust port.

use keystone::input::InputMap;
use keystone::pathfinding::{find_path, NavGrid};
use keystone::replay::stable_hash;
use keystone::rng::RandomStream;
use serde_json::{json, Value};
use std::collections::HashSet;

mod crate_test_helpers {
    use keystone::error::Result;
    use keystone::input::ActionState;
    use keystone::plugin::GameModule;
    use keystone::scene::Scene;
    use serde_json::{json, Value};

    pub struct DemoGame {
        pub time: f64,
    }

    impl Default for DemoGame {
        fn default() -> Self { Self { time: 0.0 } }
    }

    impl GameModule for DemoGame {
        fn name(&self) -> &str { "demo" }
        fn build_scene(&self) -> Result<Scene> { Ok(Scene::new("demo")) }
        fn update(&mut self, dt: f64, _actions: &ActionState) -> Result<()> {
            self.time += dt;
            Ok(())
        }
        fn snapshot(&self) -> Value { json!({"time": (self.time * 1e6).round() / 1e6}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "demo".to_string() }
    }
}

#[test]
fn splitmix64_matches_python_seed_42() {
    let mut stream = RandomStream::new(42);
    let expected = [
        13_679_457_532_755_275_413u64,
        2_949_826_092_126_892_291,
        5_139_283_748_462_763_858,
        6_349_198_060_258_255_764,
        701_532_786_141_963_250,
    ];
    for value in expected {
        assert_eq!(stream.next_u64(), value);
    }
}

#[test]
fn stable_hash_matches_python_blake2b_128() {
    let payload = json!({"a": 1.0, "b": 2.0});
    assert_eq!(
        stable_hash(&payload).unwrap(),
        "65928b04a97402af4b871a380954d42f"
    );
}

#[test]
fn astar_matches_python_route_expansion_and_cost() {
    let blocked: HashSet<(i64, i64)> = [(1, 0), (1, 1), (1, 2), (1, 3)].into_iter().collect();
    let grid = NavGrid::new(6, 6, blocked).unwrap();
    let result = find_path(&grid, (0, 0), (3, 0), false).unwrap();
    let expected = [
        (0, 0), (0, 1), (0, 2), (0, 3), (0, 4), (1, 4),
        (2, 4), (2, 3), (2, 2), (2, 1), (2, 0), (3, 0),
    ];
    assert_eq!(result.path, expected);
    assert_eq!(result.expanded, 12);
    assert!((result.cost - 11.0).abs() < 1e-12);
    assert!(result.found());
}

#[test]
fn renderer_path_culling_and_batch_match_python() {
    use keystone::batch::plan_batches;
    use keystone::camera::PerspectiveCamera;
    use keystone::culling::cull_scene;
    use keystone::geometry::Material;
    use keystone::math3d::Vec3;
    use keystone::scene::{Node, Scene};

    let mut scene = Scene::new("demo");
    scene.camera.position = Vec3::new(0.0, 0.0, 5.0);
    let mut node = Node::new("cube").with_id("cube").unwrap();
    node.mesh = Some(keystone::primitives::cube(1.0).unwrap());
    node.material = Some(Material::default());
    scene.add(node).unwrap();

    let camera = PerspectiveCamera::new(Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0);
    let kept = cull_scene(&scene, camera.view_projection(640.0 / 480.0).unwrap()).unwrap();
    assert_eq!(kept.len(), 2); // root + cube, matching Python id() set size
    assert!(kept.contains("cube"));

    let plan = plan_batches(&scene).unwrap();
    assert_eq!(plan["draw_calls"], 1);
    assert_eq!(plan["groups"], 1);
    assert_eq!(plan["triangles"], 12);
    assert_eq!(plan["saved_calls"], 0);
}

#[test]
fn one_to_one_wrapper_behaviour_matches_python() {
    use keystone::canvas::{Canvas as CanvasAlias, TextElement as TextAlias};
    use keystone::context::key_names;
    use keystone::font::{line_height, text_width};
    use keystone::io::read_source;
    use keystone::math3d::Vec3;
    use keystone::menu::{Menu as MenuAlias, DEFAULT_ITEMS as DEFAULT_MENU};
    use keystone::node_authoring_routes::{handle, ENDPOINT}; // aikit:allow-secret -- Rust module path, not a credential
    use keystone::overlay::HumanOverlay as OverlayAlias;
    use keystone::renderer::Renderer as RendererAlias;
    use keystone::server::ENDPOINTS;
    use keystone::widgets::ButtonElement as ButtonAlias;

    // font metrics from Python keystone/ui/font.py
    assert_eq!(text_width("hi", 2).unwrap(), 22);
    assert_eq!(line_height(2).unwrap(), 14);

    // context key names from Python keystone/gpu/context.py
    assert_eq!(key_names().len(), 30);

    // route wrapper delegates to its documented endpoint
    assert_eq!(ENDPOINT, "/api/node");
    let response = handle(Some(&json!({"id": "cube"}))).unwrap();
    assert_eq!(response["route"], "node");

    // gltf io wrapper accepts UTF-8 JSON bytes
    let source = read_source(br#"{"asset":{"version":"2.0"}}"#, None).unwrap();
    assert_eq!(source.document["asset"]["version"], "2.0");

    // ui aliases are the same types
    let mut canvas = CanvasAlias::new();
    canvas.add_text("hi", 1.0, 2.0, 1.0, Vec3::ONE).unwrap();
    let element: TextAlias = canvas.text_elements[0].clone();
    assert_eq!(element.text, "HI");
    let button = ButtonAlias { label: "A".into(), action: "a".into(), x: 0.0, y: 0.0, width: 1.0, height: 1.0, selected: false, hovered: false };
    assert_eq!(button.action, "a");
    let menu = MenuAlias::with_defaults();
    assert_eq!(menu.items.len(), DEFAULT_MENU.len());
    let overlay = OverlayAlias::with_defaults();
    assert!(overlay.visible);
    assert!(RendererAlias::new(8, 8).is_ok());
    assert_eq!(ENDPOINTS.len(), 7);
}

#[test]
fn thin_wrapper_modules_match_python() {
    use keystone::serialization::write_json_atomic; // aikit:allow-secret -- Rust module path, not a credential
    use keystone::shader::ShaderProgram;
    use keystone::state_machine_library::STATE_MACHINE_SUFFIX; // aikit:allow-secret -- Rust module path, not a credential
    use keystone::ui_renderer::{COLOR_OFFSET, IMAGE_STRIDE, STRIDE, VERTEX_SHADER}; // aikit:allow-secret -- Rust module path, not a credential
    use keystone::web_routes::editor_examples;
    use std::fs;

    // serialization: exact Python json.dumps(indent=2, sort_keys=True) + newline
    let dir = std::env::temp_dir().join(format!("keystone_wrap_parity_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("doc.json");
    write_json_atomic(&path, &json!({"b": 2, "a": 1}), false).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "{\n  \"a\": 1,\n  \"b\": 2\n}\n");
    fs::remove_dir_all(&dir).unwrap();

    // shader: source declaration and mat4 flattening parity
    let mut shader = ShaderProgram::new("pbr", "#version 330\nvoid main(){}", "#version 330\nvoid main(){}").unwrap();
    shader.declare("uModel", "mat4").unwrap();
    shader.set_mat4("uModel", keystone::math3d::Mat4::translation(1.0, 2.0, 3.0));
    assert_eq!(shader.to_json()["uniforms"]["uModel"], "mat4");
    assert_eq!(&shader.uniform_floats("uModel").unwrap()[12..15], &[1.0, 2.0, 3.0]);

    // ui_renderer layout constants and shader source prefix
    assert_eq!((STRIDE, COLOR_OFFSET, IMAGE_STRIDE), (24, 8, 32));
    assert!(VERTEX_SHADER.starts_with("#version 330 core\n"));

    // state machine library suffix
    assert_eq!(STATE_MACHINE_SUFFIX, ".kstate");

    // web_routes editor examples
    let examples = editor_examples();
    assert_eq!(examples.as_object().unwrap().len(), 97);
    assert_eq!(examples["select"], json!({"action": "select", "id": "cube-0"}));
    assert_eq!(examples["transform"], json!({
        "action": "transform", "id": "cube-0",
        "position": [1.0, 2.0, 3.0], "rotation": [0.0, 0.0, 0.0, 1.0],
        "scale": [1.0, 1.0, 1.0],
    }));
}

#[test]
fn schema_versions_and_web_routes_match_python() {
    use keystone::errors::ActionableError;
    use keystone::schema_diff::current_versions; // aikit:allow-secret -- Rust module path, not a credential
    use keystone::web_routes::{dispatch, editor_schema, ROUTES}; // aikit:allow-secret -- Rust module path, not a credential

    assert_eq!(current_versions(), json!({
        "editor": 66, "prefab": 2, "scene": 5, "web_api": 1,
    }));
    assert_eq!(editor_schema()["editor_schema"], 66);
    // 28 historical Python-compatible routes plus two Rust-only visual-authoring
    // extensions: /api/viewport and /api/gizmo (ADR-368).
    assert_eq!(ROUTES.len(), 35);
    assert_eq!(dispatch("/api/editor", "GET", None).unwrap()["schema"], 66);
    assert_eq!(dispatch("/api/scene", "GET", None).unwrap()["schema"], 5);

    let error = ActionableError::new("bad", "fix it").unwrap();
    assert_eq!(error.why, "bad");
    assert_eq!(error.fix, "fix it");
    assert_eq!(error.to_string(), "bad");
}

#[test]
fn tilemap_playtest_and_spatial_audio_match_python() {
    use keystone::audio::{sine, SAMPLE_RATE};
    use keystone::audio_spatial::{distance_gain, SoundSource};
    use keystone::math3d::Vec3;
    use keystone::playtest::{canon_hash, read_outcome, read_score};
    use keystone::tilemap::{tilemap_report, TileMap};
    use std::collections::BTreeSet;

    let map = TileMap::new(3, 2, [(1, 0)].into_iter().collect::<BTreeSet<_>>()).unwrap();
    let mesh = map.mesh().unwrap();
    assert_eq!((mesh.vertex_count(), mesh.triangle_count()), (44, 22));
    let report = tilemap_report(&map);
    assert_eq!(report["schema"], 1);
    assert_eq!(report["solid"], 1);
    assert_eq!(report["free"], 5);
    assert_eq!(report["bounds"]["max"], json!([3.0, 1.0, 2.0]));

    let snapshot = json!({"time": 1.234567, "score": 1.23456, "nested": {"b": 0.0004, "a": 2}});
    assert_eq!(canon_hash(&snapshot).unwrap(), "8f95ad8c632015753f4098343e251092");
    assert_eq!(read_outcome(&json!({"outcome": "win"})), "win");
    assert_eq!(read_score(&json!({"score": 3.5})), Some(3.5));

    let source = SoundSource::new(
        Vec3::ZERO, sine(220.0, 0.01, SAMPLE_RATE).unwrap(),
        1.0, 1.0, 1.0, 10.0, "sfx",
    ).unwrap();
    assert_eq!(distance_gain(Vec3::ZERO, &source).unwrap(), 1.0);
    assert_eq!(distance_gain(Vec3::new(5.5, 0.0, 0.0), &source).unwrap(), 0.5);
}

#[test]
fn audio_synthesis_matches_python() {
    use keystone::audio::{audio_report, sine, square};
    use std::collections::BTreeMap;

    let clip = sine(440.0, 0.01, 22050).unwrap();
    assert_eq!(clip.samples.len(), 220);
    let first: Vec<f64> = clip.samples[..3].iter().map(|v| (v * 1e6).round() / 1e6).collect();
    assert_eq!(first, vec![0.0, 0.125051, 0.248138]);
    assert_eq!(square(440.0, 0.01, 22050).unwrap().samples[..3], [1.0, 1.0, 1.0]);
    let mut buses = BTreeMap::new();
    buses.insert("master".to_string(), 1.0);
    let report = audio_report(&clip, 1, &buses);
    assert_eq!(report["frames"], 220);
    assert_eq!(report["duration"], 0.01);
    assert_eq!(report["peak"], 1.0);
    assert_eq!(report["rms"], 0.7127);
}

#[test]
fn gpu_keys_and_canvas_report_match_python() {
    use keystone::gpu::KEY_NAMES;
    use keystone::math3d::Vec3;
    use keystone::ui::{describe_canvas, Canvas};

    assert_eq!(KEY_NAMES.len(), 30);
    assert_eq!(&KEY_NAMES[..5], &["0", "1", "2", "3", "4"]);

    let mut canvas = Canvas::new();
    canvas.add_text("hi", 10.0, 20.0, 2.0, Vec3::ONE).unwrap();
    canvas.add_button("Resume", "resume", 0.0, 0.0).unwrap();
    let report = describe_canvas(&canvas, true, false);
    assert_eq!(report["visible"], false);
    assert_eq!(report["paused"], true);
    assert_eq!(report["labels"][0]["text"], "HI");
    assert_eq!(report["labels"][0]["color"], json!([1.0, 1.0, 1.0]));
    assert_eq!(report["buttons"][0]["label"], "RESUME");
    assert_eq!(report["buttons"][0]["rect"], json!([0.0, 0.0, 160.0, 32.0]));
}

#[test]
fn hidden_state_hash_matches_python() {
    use keystone::testing::state_hash;

    let state = json!({
        "rng": 0,
        "spawn_queue": [],
        "velocity": [0.0, 0.0, 0.0],
        "cooldowns": {},
    });
    assert_eq!(
        state_hash(&state).unwrap(),
        "1112832c0989bd648382fd5cfab369aa151964f443e46c4b6ec0588579defc3d"
    );
    assert!(state_hash(&json!({"rng": 0})).is_err());
}

#[test]
fn headless_simulation_matches_python() {
    use crate_test_helpers::DemoGame;
    use keystone::agents::parse_actions;
    use keystone::headless::run_simulation;

    let mut game = DemoGame::default();
    let report = run_simulation(&mut game, 3, &[], 0.5, false).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["game"], "demo");
    assert_eq!(report["final"], json!({"time": 1.5}));
    assert_eq!(report["hash"], "b3760fcb9d24f985e844ad6cf141b3d6");

    let actions = parse_actions(&json!({"actions": [{"forward": 5.0, "right": -5.0}]})).unwrap();
    assert_eq!(actions[0].forward, 1.0);
    assert_eq!(actions[0].right, -1.0);
}

#[test]
fn analysis_frame_stats_match_python() {
    use keystone::analysis::{frame_stats, report_schema};
    use keystone::math3d::Vec3;

    let mut pixels = vec![200u8; 4 * 4 * 4];
    for pixel in pixels.chunks_exact_mut(4) { pixel[3] = 255; }
    pixels[0..4].copy_from_slice(&[255, 0, 0, 255]);
    let background = Vec3::new(200.0 / 255.0, 200.0 / 255.0, 200.0 / 255.0);
    let stats = frame_stats(&pixels, 4, 4, background, true).unwrap();
    assert_eq!(stats["mean_rgb"], json!([203.44, 187.5, 187.5]));
    assert_eq!(stats["mean_luma"], 190.89);
    assert_eq!(stats["content_pixels"], 1);
    assert_eq!(stats["content_ratio"], 0.0625);
    assert_eq!(stats["content_bbox"], json!([0, 3, 0, 3]));
    assert_eq!(report_schema()["version"], 11);
}

#[test]
fn game_spec_and_capabilities_match_python() {
    use keystone::plugin::{validate_game_spec, MAX_POINT_LIGHTS}; // aikit:allow-secret -- Rust module path, not a credential

    assert_eq!(validate_game_spec("game:Game").unwrap(), ("game".to_string(), "Game".to_string()));
    assert_eq!(MAX_POINT_LIGHTS, 8);
}

#[test]
fn root_motion_matches_python_deltas() {
    use keystone::animation::{AnimationClip, Track};
    use keystone::math3d::Vec3;
    use keystone::root_motion::{extract_root_motion, root_motion_report, RootMotionPlayer};

    let clip = AnimationClip::new(
        "walk",
        vec![("root".to_string(), Track::vec(
            vec![0.0, 1.0], vec![Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)],
        ).unwrap())],
        vec![], vec![], vec![],
    ).unwrap();
    let full = extract_root_motion(&clip, "root", 0.0, None, false).unwrap();
    assert_eq!(full.position, Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(root_motion_report(&full)["schema"], 1);

    let mut player = RootMotionPlayer::new(clip, "root", 1.0, true, true).unwrap();
    assert_eq!(player.advance(0.5).unwrap().1.position, Vec3::new(1.0, 0.0, 0.0));
    let (_, looped) = player.advance(0.75).unwrap();
    assert_eq!(looped.position, Vec3::new(1.5, 0.0, 0.0));
    assert!(player.looped);
}

#[test]
fn camera_path_and_material_documents_match_python() {
    use keystone::camera_path::{CameraKey, CameraPath, CameraPathPlayer};
    use keystone::geometry::Material;
    use keystone::material_library::{material_from_document, material_to_document}; // aikit:allow-secret -- Rust module path, not a credential
    use keystone::math3d::{Quat, Vec3};

    let path = CameraPath::new(
        vec![
            CameraKey::new(0.0, Vec3::ZERO, Quat::IDENTITY, 60.0).unwrap(),
            CameraKey::new(2.0, Vec3::new(2.0, 0.0, 0.0), Quat::IDENTITY, 90.0).unwrap(),
        ],
        false, None,
    ).unwrap();
    assert_eq!(path.sample(1.0).unwrap().position, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(path.sample(1.0).unwrap().fov_y, 75.0);
    let mut player = CameraPathPlayer::new(path.clone(), None, 2.0).unwrap();
    assert_eq!(player.advance(0.25).unwrap().position, Vec3::new(0.5, 0.0, 0.0));
    assert_eq!(player.time, 0.5);
    assert_eq!(path.to_json(), json!({
        "schema": 1, "loop": false,
        "keys": [
            {"fov_y": 60.0, "position": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0], "time": 0.0},
            {"fov_y": 90.0, "position": [2.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0], "time": 2.0},
        ],
    }));

    let material = Material::new(
        Vec3::new(0.8, 0.4, 0.2), 0.5, 64.0, 0.0, 0.1, 0.6, Vec3::ZERO,
    ).unwrap();
    let document = material_to_document("brick", &material);
    assert_eq!(document, json!({
        "checker_scale": 0.0, "color": [0.8, 0.4, 0.2],
        "emissive": [0.0, 0.0, 0.0], "metallic": 0.1, "name": "brick",
        "roughness": 0.6, "schema": 1, "shininess": 64.0,
        "specular": 0.5, "texture": Value::Null,
    }));
    assert_eq!(material_from_document(&document).unwrap(), material);
}

#[test]
fn project_manifest_and_asset_ids_match_python() {
    use keystone::project::{project_asset_id, ProjectManifest};

    let manifest = ProjectManifest::new("My Game", "game:Game", "", vec![], None).unwrap();
    assert_eq!(manifest.to_json(), json!({
        "assets": [], "description": "", "game": "game:Game",
        "name": "My Game", "schema": 2, "startup_scene": Value::Null,
    }));
    assert_eq!(project_asset_id("meshes/a.obj").unwrap(), "project:meshes/a.obj");
    assert_eq!(project_asset_id("a/b/c.png").unwrap(), "project:a/b/c.png");
}

#[test]
fn asset_registry_matches_python_digests_and_stats() {
    use keystone::asset_io::AssetPayload;
    use keystone::assets::AssetRegistry;
    use keystone::primitives;
    use keystone::texture::TextureData;

    let mut registry = AssetRegistry::new();
    registry.register("a", AssetPayload::Mesh(primitives::cube(1.0).unwrap()), None, None, &[], false).unwrap();
    registry.register("b", AssetPayload::Mesh(primitives::cube(1.0).unwrap()), None, None, &[], false).unwrap();
    registry.register(
        "t",
        AssetPayload::Texture(TextureData::checker(4, [0.1, 0.1, 0.1], [0.2, 0.2, 0.2], 1, "t").unwrap()),
        None, None, &[], false,
    ).unwrap();
    assert_eq!(registry.stats(), json!({
        "total": 3,
        "kinds": {"material": 0, "mesh": 2, "prefab": 0, "texture": 1},
    }));
    assert_eq!(registry.duplicates(), vec![vec!["a".to_string(), "b".to_string()]]);
    assert_eq!(registry.ids(None).unwrap(), vec!["a", "b", "t"]);
    assert_eq!(
        registry.require("t").unwrap().describe()["sha256"],
        "745653c116f276f1052b0a2db7ff8354aa5c9cdc14e374adb668a77a7cd32d94"
    );
}

#[test]
fn library_names_match_python_validation() {
    use keystone::prefab_library::validate_library_name;

    for name in ["crate-01.v2", "a_b", "x"] {
        assert_eq!(validate_library_name(name).unwrap(), name);
    }
    for name in ["../escape", "a b", "", " spaced"] {
        assert!(validate_library_name(name).is_err());
    }
}

#[test]
fn scene_snapshot_matches_python_document() {
    use keystone::math3d::Vec3;
    use keystone::scene::{Node, Scene, Transform};
    use keystone::scene_snapshot::{scene_from_dict, scene_to_dict}; // aikit:allow-secret -- Rust module path, not a credential

    let mut scene = Scene::new("demo");
    let mut parent = Node::new("parent").with_id("a").unwrap();
    parent.transform = Transform::with_position(Vec3::new(1.0, 2.0, 3.0)).unwrap();
    parent.add_tag("dynamic").unwrap();
    parent.add_child(Node::new("child").with_id("b").unwrap()).unwrap();
    scene.add(parent).unwrap();

    let document = scene_to_dict(&scene).unwrap();
    assert_eq!(document["schema"], 6);
    assert_eq!(document["next_id"], 1);
    assert_eq!(document["camera"], json!({
        "far": 1000.0, "fov_y": 60.0, "near": 0.1,
        "pitch": 0.0, "position": [0.0, 0.0, 0.0], "yaw": 0.0,
    }));
    assert_eq!(document["environment"]["ambient"], json!([0.16, 0.17, 0.2]));

    let nodes = document["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0]["id"], "a");
    assert_eq!(nodes[0]["parent_id"], Value::Null);
    assert_eq!(nodes[0]["tags"], json!(["dynamic"]));
    assert_eq!(nodes[0]["transform"]["position"], json!([1.0, 2.0, 3.0]));
    assert_eq!(nodes[1]["id"], "b");
    assert_eq!(nodes[1]["parent_id"], "a");

    let rebuilt = scene_from_dict(&document, None).unwrap();
    assert_eq!(rebuilt.find("b").unwrap().name, "child");
    assert_eq!(scene_to_dict(&rebuilt).unwrap(), document);
}

#[test]
fn prefab_capture_and_describe_match_python() {
    use keystone::prefab::Prefab;
    use keystone::scene::Node;

    let mut node = Node::new("root-node").with_id("root-id").unwrap();
    node.add_child(Node::new("child").with_id("child-id").unwrap()).unwrap();
    let prefab = Prefab::from_node(&node, Some("crate")).unwrap();
    assert_eq!(prefab.describe(), json!({
        "schema": 2,
        "name": "crate",
        "node_count": 2,
        "nodes": [{
            "children": [{
                "children": [], "components": [], "id": "child-id",
                "layer": "default", "name": "child",
                "prefab_link": Value::Null, "tags": [],
            }],
            "components": [], "id": "root-id", "layer": "default",
            "name": "root-node", "prefab_link": Value::Null, "tags": [],
        }],
    }));
    let doc = prefab.to_json();
    assert_eq!(doc["roots"][0]["transform"], json!({
        "position": [0.0, 0.0, 0.0],
        "rotation": [0.0, 0.0, 0.0, 1.0],
        "scale": [1.0, 1.0, 1.0],
    }));
    assert_eq!(Prefab::from_json(&doc).unwrap(), prefab);
}

#[test]
fn content_digests_match_python() {
    use keystone::content::{material_digest, mesh_digest};
    use keystone::geometry::Material;
    use keystone::primitives;

    assert_eq!(
        mesh_digest(&primitives::cube(1.0).unwrap()).unwrap(),
        "9cf2f3792db2c817f1a96d4dbc63ba26f5b93de7aec2a05d8e7332fe3894b1bb"
    );
    assert_eq!(
        material_digest(&Material::default()).unwrap(),
        "911f926b01c44f90775dca0a434c44be2e5212af7a01fc51ba22df17070b0fad"
    );
}

#[test]
fn batch_plan_matches_python() {
    use keystone::batch::plan_batches;
    use keystone::geometry::Material;
    use keystone::math3d::Vec3;
    use keystone::primitives;
    use keystone::scene::{Node, Scene, Transform};

    let mut scene = Scene::new("demo");
    for (name, x) in [("a", 0.0), ("b", 2.0)] {
        let mut node = Node::new(name).with_id(name).unwrap();
        node.transform = Transform::with_position(Vec3::new(x, 0.0, 0.0)).unwrap();
        node.mesh = Some(primitives::cube(1.0).unwrap());
        node.material = Some(Material::default());
        scene.add(node).unwrap();
    }
    let plan = plan_batches(&scene).unwrap();
    assert_eq!(plan["draw_calls"], 2);
    assert_eq!(plan["groups"], 1);
    assert_eq!(plan["saved_calls"], 1);
    assert_eq!(plan["triangles"], 24);
}

#[test]
fn culling_and_picking_match_python() {
    use keystone::camera::PerspectiveCamera;
    use keystone::culling::{aabb_visible, extract_planes};
    use keystone::math3d::Vec3;
    use keystone::physics::Ray;
    use keystone::picking::{hit_report, raycast_scene};
    use keystone::primitives;
    use keystone::scene::{Node, Scene, Transform};

    let camera = PerspectiveCamera::new(Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0);
    let planes = extract_planes(camera.view_projection(1.0).unwrap()).unwrap();
    assert_eq!(planes.len(), 6);
    assert!((planes[0][0] - 0.866025).abs() < 1e-6);
    assert!((planes[0][3] - 2.5).abs() < 1e-6);
    assert!(aabb_visible(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 1.0, 1.0), &planes));

    let mut scene = Scene::new("demo");
    let mut near = Node::new("a").with_id("a").unwrap();
    near.mesh = Some(primitives::cube(1.0).unwrap());
    near.transform = Transform::default();
    let mut far = Node::new("b").with_id("b").unwrap();
    far.mesh = Some(primitives::cube(1.0).unwrap());
    far.transform = Transform::with_position(Vec3::new(5.0, 0.0, 0.0)).unwrap();
    scene.add(near).unwrap();
    scene.add(far).unwrap();
    let ray = Ray::new(Vec3::new(-5.0, 0.0, 0.0), Vec3::RIGHT, 20.0).unwrap();
    let hit = raycast_scene(&scene, ray, None, &[], None).unwrap().unwrap();
    let report = hit_report(Some(&hit));
    assert_eq!(report["node_id"], "a");
    assert_eq!(report["distance"], 4.5);
    assert_eq!(report["point"], json!([-0.5, 0.0, 0.0]));
}

#[test]
fn particle_spawn_matches_python_stream() {
    use keystone::particles::Emitter;

    let spawned = Emitter::default().spawn(0, None).unwrap();
    let expected = [-0.08642711809026181, 1.8607083356706944, -0.7282134596560313];
    let actual = spawned.velocity.as_array();
    for index in 0..3 {
        assert!((actual[index] - expected[index]).abs() < 1e-12);
    }
    assert!((spawned.lifetime - 0.866523614396038).abs() < 1e-12);
}

#[test]
fn blend_space_and_state_machine_match_python() {
    use keystone::animation::{AnimationClip, Track};
    use keystone::animation_blend::{BlendSample, BlendSpace1D};
    use keystone::animation_state::{AnimationState, AnimationStateMachine, AnimationTransition};
    use keystone::math3d::Vec3;
    use std::collections::BTreeMap;

    let clip = |name: &str, x: f64| AnimationClip::new(
        name,
        vec![("n".to_string(), Track::vec(vec![0.0], vec![Vec3::new(x, 0.0, 0.0)]).unwrap())],
        vec![], vec![], vec![],
    ).unwrap();
    let space = BlendSpace1D::new(vec![
        BlendSample::new(clip("slow", 0.0), 0.0).unwrap(),
        BlendSample::new(clip("fast", 10.0), 10.0).unwrap(),
    ]).unwrap();
    assert_eq!(space.sample(5.0, 0.0).unwrap()["n"].position, Vec3::new(5.0, 0.0, 0.0));

    let mut machine = AnimationStateMachine::new(
        vec![
            AnimationState::new("idle", clip("idle", 0.0)).unwrap(),
            AnimationState::new("run", clip("run", 1.0)).unwrap(),
        ],
        vec![AnimationTransition::new("idle", "run", "attack", "trigger", 0.0, 0.2).unwrap()],
        BTreeMap::new(), None,
    ).unwrap();
    machine.set_trigger("attack").unwrap();
    let pose = machine.advance(0.1).unwrap();
    assert_eq!(pose["n"].position, Vec3::new(0.5, 0.0, 0.0));
    assert_eq!(machine.current, "run");
}

#[test]
fn texture_noise_uses_cpython_random_stream() {
    use keystone::texture::TextureData;
    let texture = TextureData::pattern(
        "noise", 16, [0.1, 0.12, 0.16], [0.18, 0.2, 0.25], 7, None,
    ).unwrap();
    assert_eq!(
        texture.sha256(),
        "b7c61905aba0306d5c1778258e64b1c6756c85de648d28abef6fd332e5891614"
    );
}

#[test]
fn nav_agent_plan_and_first_step_match_python() {
    use keystone::character::{CharacterBody, CharacterController};
    use keystone::math3d::Vec3;
    use keystone::nav_agent::NavAgent;
    use keystone::pathfinding::NavGrid;

    let grid = NavGrid::empty(10, 10).unwrap();
    let body = CharacterBody::new(
        Vec3::new(0.5, 0.0, 0.5), Vec3::new(0.35, 0.9, 0.35), Vec3::ZERO, false,
    ).unwrap();
    let mut agent = NavAgent::new(
        grid, CharacterController::default(), body, 1.0, None, None,
        3.0, 0.12, true, true, 1.5,
    ).unwrap();
    assert!(agent.set_goal((5, 0)).unwrap());
    let report = agent.step(0.1, &[], &[]).unwrap();
    assert_eq!(report["goal"], json!([5, 0]));
    assert_eq!(report["plan_found"], true);
    assert_eq!(report["position"], json!([0.8, -0.24, 0.5]));
    assert_eq!(report["remaining_distance"], 4.706124);
    assert_eq!(report["waypoint"], 1);
    assert_eq!(report["waypoints"], 2);
}

#[test]
fn texture_and_obj_match_python() {
    use keystone::obj_loader::parse_obj;
    use keystone::texture::TextureData;

    let checker = TextureData::checker(
        8, [0.1, 0.12, 0.16], [0.18, 0.2, 0.25], 2, "checker",
    ).unwrap();
    assert_eq!(
        checker.sha256(),
        "ba901420b872a4f38b5ae7aaef7132466ebb2f2d3788d553e4bbf6c683556cf3"
    );

    let obj = [
        "v 0 0 0", "v 1 0 0", "v 1 1 0", "v 0 1 0",
        "vt 0 0", "vt 1 0", "vt 1 1", "vt 0 1", "vn 0 0 1",
        "f 1/1/1 2/2/1 3/3/1 4/4/1",
    ].join("\n");
    let mesh = parse_obj(&obj).unwrap();
    assert_eq!((mesh.vertex_count(), mesh.triangle_count()), (4, 2));
    assert_eq!(mesh.normals[0], keystone::math3d::Vec3::new(0.0, 0.0, 1.0));
    assert_eq!(mesh.uvs[3], [0.0, 1.0]);
}

#[test]
fn animation_sampling_matches_python() {
    use keystone::animation::{AnimationClip, Track, TrackValue};
    use keystone::math3d::Vec3;

    let track = Track::vec(vec![0.0, 1.0], vec![Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)]).unwrap();
    assert_eq!(track.sample(0.5).unwrap(), TrackValue::Vec(Vec3::new(1.0, 0.0, 0.0)));
    let clip = AnimationClip::new(
        "move",
        vec![("cube".to_string(), track)],
        vec![],
        vec![],
        vec![(0.5, "half".to_string())],
    ).unwrap();
    assert_eq!(clip.duration(), 1.0);
    assert_eq!(clip.sample(0.5).unwrap()["cube"].position, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(clip.events_in_range(0.0, 1.0), vec!["half"]);
}

#[test]
fn camera_shake_matches_python_sequence() {
    use keystone::camera_shake::{shake_report, CameraShake};

    let mut shake = CameraShake::with_defaults(9);
    shake.add(0.5).unwrap();
    shake.update(0.1).unwrap();
    let report = shake_report(&shake);
    assert_eq!(report["trauma"], 0.32);
    assert_eq!(report["position"][0], 0.009967);
    assert_eq!(report["position"][1], -0.010683);
    assert_eq!(report["yaw"], 0.000512);
    assert_eq!(report["pitch"], -0.001754);
}

#[test]
fn steering_matches_python_velocities() {
    use keystone::math3d::Vec3;
    use keystone::steering::{arrive, seek};

    assert_eq!(seek(Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0), 10.0).unwrap(),
               Vec3::new(6.0, 8.0, 0.0));
    assert_eq!(arrive(Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0), 10.0, 10.0).unwrap(),
               Vec3::new(3.0, 4.0, 0.0));
}

#[test]
fn scene_diff_matches_python_report() {
    use keystone::scene_diff::diff_scene_documents;

    let before = json!({"nodes": [{"id": "a", "name": "cube", "visible": true}]});
    let after = json!({"nodes": [
        {"id": "a", "name": "cube", "visible": false},
        {"id": "c", "name": "cam"},
    ]});
    let diff = diff_scene_documents(&before, &after).unwrap();
    assert_eq!(diff["schema"], 4);
    assert_eq!(diff["added"], json!(["c"]));
    assert_eq!(diff["changed"][0]["fields"]["visible"]["after"], false);
    assert_eq!(diff["has_changes"], true);
}

#[test]
fn primitive_mesh_counts_match_python() {
    use keystone::mesh_builder::MeshBuilder;
    use keystone::primitives;

    let cases = [
        (primitives::cube_default(), 24, 12),
        (primitives::plane(10.0).unwrap(), 4, 2),
        (primitives::cone(0.5, 1.0, 8).unwrap(), 48, 16),
        (primitives::cylinder(0.5, 1.0, 8).unwrap(), 50, 32),
        (primitives::sphere(1.0, 8, 4).unwrap(), 45, 64),
    ];
    for (mesh, vertices, triangles) in cases {
        assert_eq!((mesh.vertex_count(), mesh.triangle_count()), (vertices, triangles));
    }
    let mut builder = MeshBuilder::new();
    builder.add_box([0.0; 3], [1.0; 3], [1.0; 3]).unwrap();
    builder.add_mesh(&primitives::plane(2.0).unwrap(), [0.0; 3], 1.0, [0.5, 1.0, 0.5]).unwrap();
    let merged = builder.build().unwrap();
    assert_eq!((merged.vertex_count(), merged.triangle_count()), (28, 14));
}

#[test]
fn default_input_bindings_match_python() {
    let map = InputMap::default();
    let bindings = map.list_actions();
    assert_eq!(bindings["forward"], "w");
    assert_eq!(bindings["quit"], "escape");
    assert_eq!(bindings["toggle_ui"], "h");
    assert_eq!(bindings["sprint"], "left_shift");
    assert_eq!(bindings.len(), 16);
    let doc = map.to_json();
    assert_eq!(doc["schema"], 2);
    assert_eq!(doc["context"], "gameplay");
    assert_eq!(doc["look_speed"], 1.6);
}
