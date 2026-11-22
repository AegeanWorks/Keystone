//! Game-agnostic module contract and host-side validation.
//! Port of `keystone.plugin` (Rust games implement the trait; no dynamic import).

use crate::error::{KeystoneError, Result};
use crate::input::{ActionState, InputMap};
use crate::schema::{
    EDITOR_ACTIONS, EDITOR_SCHEMA_VERSION, SCENE_SCHEMA_VERSION, WEB_API_VERSION,
};
use crate::scene::{Scene, OVERLAY_LAYER};
use crate::analysis::report_schema;
use serde_json::{json, Value};

pub const MAX_POINT_LIGHTS: usize = 8;
pub const INPUT_KEYS: &[&str] = &[
    "w", "s", "a", "d", "e", "q", "left", "right", "up", "down",
    "left_shift", "f1", "h", "p", "enter", "escape",
];

/// One optional menu entry contributed by a game.
#[derive(Debug, Clone, PartialEq)]
pub struct UiAction {
    pub label: String,
    pub action: String,
}

impl UiAction {
    pub fn new(label: &str, action: &str) -> Result<Self> {
        if label.trim().is_empty() || action.trim().is_empty() {
            return Err(KeystoneError::invalid("UI menu label and action must be non-blank"));
        }
        Ok(Self { label: label.to_string(), action: action.to_string() })
    }
}

/// The five operations an external game exposes to the engine.
pub trait GameModule {
    fn name(&self) -> &str;
    fn build_scene(&self) -> Result<Scene>;
    fn update(&mut self, dt: f64, actions: &ActionState) -> Result<()>;
    fn snapshot(&self) -> Value;
    fn actions(&self) -> Value;
    fn status(&self) -> String;

    /// Optional: extend the engine's default bindings with game actions.
    fn bind_input(&self, _mapping: &mut InputMap) -> Result<()> { Ok(()) }

    /// Optional: expose hidden replay state (defaults to the public snapshot).
    fn full_state(&self) -> Value { self.snapshot() }

    /// Optional: contribute entries to the pause menu.
    fn ui_actions(&self) -> Vec<UiAction> { Vec::new() }
}

/// Validate a `module:Factory` game specification string.
pub fn validate_game_spec(spec: &str) -> Result<(String, String)> {
    let mut parts = spec.split(':');
    let module = parts.next().unwrap_or("");
    let factory = parts.next().unwrap_or("");
    if parts.next().is_some() || module.is_empty() || factory.is_empty() {
        return Err(KeystoneError::invalid("game spec must look like 'module:Factory'"));
    }
    Ok((module.to_string(), factory.to_string()))
}

/// A machine-readable capability/action/snapshot description.
pub fn describe_game<G: GameModule>(game: &G, binds_input: bool) -> Result<Value> {
    let name = game.name();
    if name.trim().is_empty() { return Err(KeystoneError::invalid("GameModule.name must be non-blank")); }
    let capabilities = json!({
        "simulate": true, "render": true, "shadows": true, "srgb": true,
        "post": true, "post_tonemap": true, "post_fxaa": true, "bloom": true,
        "sprites": true, "sprite_nodes": true, "point_lights": MAX_POINT_LIGHTS,
        "camera_rig": true, "overlay_layer": OVERLAY_LAYER, "culling": true,
        "skin": true, "pbr": true, "pathfinding": true, "path_smoothing": true,
        "nav_authoring": true, "scene_raycast": true, "deterministic_random": true,
        "scene_overlap": true, "navigation": true, "nav_agent": true,
        "steering": true, "tilemap": true, "persistence": true, "agents": true,
        "profiler": true, "input_bindings": true, "input_contexts": true,
        "input_bind_hook": binds_input, "input_keys": INPUT_KEYS,
        "audio": true, "spatial_audio": true, "batching": true, "prefabs": true,
        "static_merge": true, "instancing": true, "animation": true,
        "animation_events": true, "animation_blend": true, "animation_blend_2d": true,
        "animation_state_blend_2d": true, "root_motion": true,
        "root_motion_player": true, "root_motion_body": true,
        "root_motion_presenter": true, "camera_shake": true, "camera_shaker": true,
        "camera_path": true, "camera_path_player": true, "camera_path_library": true,
        "camera_path_route": true, "camera_pose_blend": true,
        "animation_preview_blend_2d": true, "animation_binding": true,
        "replay": true, "asset_inventory": true, "particles": true,
        "inspector": true,
        "editor": {"schema": EDITOR_SCHEMA_VERSION, "actions": EDITOR_ACTIONS},
        "playtest": true, "evidence": true,
        "human_ui": {"overlay": "on", "toggle": "h", "pause": "p", "menu": ["resume", "toggle_ui", "quit"]},
        "game_ui": !game.ui_actions().is_empty(), "ui_text_wrap": true, "ui_images": true, "ui_shapes": true,
        "report_schema": report_schema(),
        "web": {
            "api_version": WEB_API_VERSION,
            "scene_schema": SCENE_SCHEMA_VERSION,
            "endpoints": ["/api", "/api/health", "/api/describe", "/api/scene", "/api/inspector", "/api/editor", "/api/simulate"],
            "notes": ["replay a CommandLog with --replay <log.json>, or translate log.frames into the actions array of POST /api/simulate"],
        },
    });
    Ok(json!({
        "schema": 1,
        "game": name,
        "actions": game.actions(),
        "snapshot": game.snapshot(),
        "capabilities": capabilities,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct DemoGame;
    impl GameModule for DemoGame {
        fn name(&self) -> &str { "demo" }
        fn build_scene(&self) -> Result<Scene> { Ok(Scene::new("demo")) }
        fn update(&mut self, _dt: f64, _actions: &ActionState) -> Result<()> { Ok(()) }
        fn snapshot(&self) -> Value { json!({"time": 0.0}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "demo".to_string() }
    }

    #[test]
    fn validates_game_specs() {
        assert_eq!(validate_game_spec("game:Game").unwrap(), ("game".to_string(), "Game".to_string()));
        assert!(validate_game_spec("bad").is_err());
        assert!(validate_game_spec("a:b:c").is_err());
    }

    struct MenuGame;
    impl GameModule for MenuGame {
        fn name(&self) -> &str { "menu-game" }
        fn build_scene(&self) -> Result<Scene> { Ok(Scene::new("menu-game")) }
        fn update(&mut self, _dt: f64, _actions: &ActionState) -> Result<()> { Ok(()) }
        fn snapshot(&self) -> Value { json!({"time": 0.0}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "menu-game".to_string() }
        fn ui_actions(&self) -> Vec<UiAction> {
            vec![UiAction::new("Restart", "restart").unwrap()]
        }
    }

    #[test]
    fn reports_game_menu_capability() {
        assert_eq!(describe_game(&DemoGame, false).unwrap()["capabilities"]["game_ui"], false);
        let description = describe_game(&MenuGame, false).unwrap();
        assert_eq!(description["capabilities"]["game_ui"], true);
        assert_eq!(MenuGame.ui_actions()[0].action, "restart");
        assert!(UiAction::new("", "x").is_err());
    }

    #[test]
    fn describes_a_game() {
        let description = describe_game(&DemoGame, false).unwrap();
        assert_eq!(description["game"], "demo");
        assert_eq!(description["capabilities"]["point_lights"], MAX_POINT_LIGHTS);
        assert_eq!(description["capabilities"]["input_bind_hook"], false);
        assert_eq!(description["capabilities"]["editor"]["schema"], EDITOR_SCHEMA_VERSION);
        assert_eq!(description["capabilities"]["overlay_layer"], OVERLAY_LAYER);
    }
}
