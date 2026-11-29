//! Deterministic texture atlas packing contracts.

use keystone as k;
use k::texture_atlas::{AtlasLayout, AtlasPacker, AtlasRect};

fn packer() -> AtlasPacker { AtlasPacker::new(64, 64, 2).unwrap() }

#[test]
fn packing_is_deterministic_and_collision_free() {
    let mut a = packer();
    let rects = vec![
        a.insert("a", 16, 16).unwrap(),
        a.insert("b", 8, 24).unwrap(),
        a.insert("c", 32, 8).unwrap(),
    ];
    assert_eq!(rects, vec![
        AtlasRect { id: "a".to_string(), x: 0, y: 0, width: 16, height: 16 },
        AtlasRect { id: "b".to_string(), x: 18, y: 0, width: 8, height: 24 },
        AtlasRect { id: "c".to_string(), x: 28, y: 0, width: 32, height: 8 },
    ]);
    for (i, first) in rects.iter().enumerate() {
        for second in rects.iter().skip(i + 1) {
            let overlap = first.x < second.x + second.width && second.x < first.x + first.width
                && first.y < second.y + second.height && second.y < first.y + first.height;
            assert!(!overlap);
        }
    }
    let mut replay = packer();
    assert_eq!(replay.insert("a", 16, 16).unwrap(), rects[0]);
    assert_eq!(replay.insert("b", 8, 24).unwrap(), rects[1]);
    assert_eq!(replay.insert("c", 32, 8).unwrap(), rects[2]);
}

#[test]
fn layout_serializes_and_rejects_overflow() {
    let mut p = packer();
    p.insert("a", 16, 16).unwrap();
    let encoded = p.layout().to_json();
    assert_eq!(AtlasLayout::from_json(&encoded).unwrap(), *p.layout());
    assert_eq!(p.report()["entries"], 1);
    assert!(p.insert("a", 4, 4).is_err());
    assert!(p.insert("huge", 128, 128).is_err());
    assert!(AtlasPacker::new(0, 64, 2).is_err());
}

#[test]
fn engine_exposes_atlas_layout() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.atlas_report()["width"], 64);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "atlas-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("atlas-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "atlas-game".to_string() }
}
