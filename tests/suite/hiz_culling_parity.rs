//! GPU-driven hierarchical-Z occlusion culling contracts.

use keystone as k;
use k::hiz_culling::{CullResult, CullSettings, HiZBuffer, HiZObject, HizCuller};

fn settings() -> CullSettings { CullSettings::new(64, 48, 0.01).unwrap() }

fn depth_field(occluded: bool) -> Vec<f32> {
    let mut depths = vec![1.0f32; 64 * 48];
    for y in 16..32 {
        for x in 16..32 {
            depths[y * 64 + x] = if occluded { 0.1 } else { 0.9 };
        }
    }
    depths
}

fn objects() -> Vec<HiZObject> {
    vec![
        HiZObject::new(1, [20.0, 20.0, 8.0, 8.0], 0.8).unwrap(),
        HiZObject::new(2, [45.0, 20.0, 8.0, 8.0], 0.8).unwrap(),
    ]
}

#[test]
fn settings_and_results_serialize() {
    let s = settings();
    assert_eq!(CullSettings::from_json(&s.to_json()).unwrap(), s);
    assert!(CullSettings::new(0, 48, 0.01).is_err());
    let result = CullResult { visible: vec![2], hidden: vec![1] };
    assert_eq!(CullResult::from_json(&result.to_json()).unwrap(), result);
    assert_eq!(result.report()["visible"], 1);
}

#[test]
fn hierarchy_and_cull_replay_deterministically() {
    let hiz = HiZBuffer::new(64, 48, &depth_field(true)).unwrap();
    assert!(hiz.mip_count() > 1);
    assert_eq!(hiz, HiZBuffer::from_json(&hiz.to_json()).unwrap());
    let culler = HizCuller::new(settings());
    let first = culler.cull(&objects(), &hiz).unwrap();
    let second = culler.cull(&objects(), &hiz).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.hidden, vec![1]);
    assert_eq!(first.visible, vec![2]);
    let open = HiZBuffer::new(64, 48, &depth_field(false)).unwrap();
    assert!(culler.cull(&objects(), &open).unwrap().visible.contains(&1));
    assert!(HiZObject::new(9, [0.0, 0.0, -1.0, 4.0], 0.5).is_err());
}

#[test]
fn engine_exposes_hiz_culler() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.hiz_report()["width"], 1280);
    assert_eq!(engine.hiz_report()["height"], 720);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "hiz-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("hiz-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "hiz-game".to_string() }
}
#[cfg(feature = "gpu")]
#[test]
fn hardware_hiz_visibility_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let s = settings();
    let occluded = HiZBuffer::new(64, 48, &depth_field(true)).unwrap();
    let open = HiZBuffer::new(64, 48, &depth_field(false)).unwrap();
    let objects = objects();
    let (pixels, visibility) = device.render_hiz_culled(&s, &objects, &occluded, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(visibility.len(), 2);
    assert!(!visibility[0]);
    assert!(visibility[1]);
    assert_eq!((pixels.clone(), visibility.clone()),
        device.render_hiz_culled(&s, &objects, &occluded, 64, 48).unwrap());
    let (open_pixels, open_visibility) = device.render_hiz_culled(&s, &objects, &open, 64, 48).unwrap();
    assert!(open_visibility[0]);
    assert_ne!(pixels, open_pixels, "occlusion must change rendered pixels");
}

