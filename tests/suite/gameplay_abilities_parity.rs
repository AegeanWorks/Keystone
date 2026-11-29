//! Gameplay ability and effect runtime contracts.

use keystone as k;
use k::gameplay_abilities::{AbilityDefinition, AbilityEditor, AbilityRuntime, EffectKind, EffectSpec};

fn fireball() -> AbilityDefinition {
    AbilityDefinition::new("fireball", "Fireball", 1.0, 20.0, vec![
        EffectSpec::new(EffectKind::Damage, 10.0, 0.0).unwrap(),
        EffectSpec::new(EffectKind::Buff, 5.0, 0.5).unwrap(),
    ]).unwrap()
}

fn runtime() -> AbilityRuntime { AbilityRuntime::new(vec![fireball()]).unwrap() }

#[test]
fn definitions_serialize_and_validate() {
    let ability = fireball();
    assert_eq!(AbilityDefinition::from_json(&ability.to_json()).unwrap(), ability);
    assert_eq!(ability.report()["effects"], 2);
    assert!(AbilityDefinition::new("bad", "Bad", -1.0, 1.0, vec![]).is_err());
    assert!(EffectSpec::new(EffectKind::Damage, 5.0, -1.0).is_err());
    assert!(AbilityRuntime::new(vec![]).is_err());
}

#[test]
fn cast_cooldown_and_effects_replay() {
    let mut first = runtime();
    let cast = first.cast("fireball").unwrap();
    assert_eq!(cast["attributes"]["mana"], 80.0);
    assert_eq!(cast["attributes"]["health"], 90.0);
    assert_eq!(cast["attributes"]["power"], 5.0);
    assert!(first.cast("fireball").is_err());
    assert!(first.cast("missing").is_err());
    let mut replay = AbilityRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(replay.report(), first.report());
    assert_eq!(first.step(0.5).unwrap(), replay.step(0.5).unwrap());
    assert_eq!(first.report()["tick"], 1);
    first.step(0.5).unwrap();
    assert_eq!(first.cast("fireball").unwrap()["attributes"]["mana"], 60.0);
}

#[test]
fn editor_edits_undo_and_draw_widgets() {
    let mut editor = AbilityEditor::new(vec![fireball()]).unwrap();
    let heal = AbilityDefinition::new("heal", "Heal", 2.0, 10.0, vec![
        EffectSpec::new(EffectKind::Heal, 8.0, 0.0).unwrap(),
    ]).unwrap();
    editor.add_definition(heal).unwrap();
    editor.add_effect("fireball", EffectSpec::new(EffectKind::Debuff, 2.0, 1.0).unwrap()).unwrap();
    assert_eq!(editor.report()["definitions"], 2);
    editor.undo().unwrap();
    editor.undo().unwrap();
    assert_eq!(editor.report()["definitions"], 1);
    editor.redo().unwrap();
    editor.redo().unwrap();
    assert_eq!(editor.report()["definitions"], 2);
    let frame = editor.to_gui_frame(800.0, 600.0).unwrap();
    assert!(frame.widgets.len() >= 2);
    assert!(frame.report()["kinds"].as_array().unwrap().contains(&serde_json::json!("script-node")));
    assert!(k::gui_widgets::pick_gui_widget(&frame, 20.0, 20.0).is_some());
    assert!(editor.to_gui_frame(0.0, 600.0).is_err());
}

#[test]
fn editor_surface_wires_ability_graph() {
    let mut surface = k::window_surface::EditorSurface::default();
    surface.ability_editor.add_definition(fireball()).unwrap();
    surface.rebuild_ability_gui(800, 600).unwrap();
    assert!(surface.report()["ability_gui"]["widgets"].as_u64().unwrap() > 0);
    assert!(surface.pick_ability_gui(20.0, 20.0).is_some());
}

#[test]
fn engine_exposes_ability_runtime() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.ability_report()["tick"], 0);
    engine.tick(None).unwrap();
    assert_eq!(engine.ability_report()["tick"], 1);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_ability_graph_renders_through_gui_overlay() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let editor = AbilityEditor::new(vec![fireball()]).unwrap();
    let frame = editor.to_gui_frame(64.0, 48.0).unwrap();
    let pixels = device.render_editor_gui(&frame, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_editor_gui(&frame, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
}
struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "ability-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("ability-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "ability-game".to_string() }
}

