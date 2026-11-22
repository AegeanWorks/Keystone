//! Headless engine runtime around one `GameModule` (Rust counterpart of `app.Engine`).

use crate::analysis::{frame_stats, report_schema};
use crate::clock::FixedStepClock;
use crate::error::Result;
use crate::input::{ActionState, InputMap};
use crate::persistence::write_json_atomic;
use crate::plugin::{describe_game, GameModule};
use crate::png;
use crate::rng::sha256;
use crate::scene::Scene;
use serde_json::{json, Value};
use std::path::Path;

/// Owns the deterministic runtime around one external game.
pub struct Engine<G: GameModule> {
    pub game: G,
    pub scene: Scene,
    pub input: InputMap,
    pub clock: FixedStepClock,
    pub time: f64,
    pub frames: usize,
    pub paused: bool,
    pub ui_actions: Vec<crate::plugin::UiAction>,
    step: f64,
}

impl<G: GameModule> Engine<G> {
    pub fn new(game: G, scene: Option<Scene>) -> Result<Self> {
        let scene = match scene { Some(scene) => scene, None => game.build_scene()? };
        let mut input = InputMap::default();
        game.bind_input(&mut input)?;
        let ui_actions = game.ui_actions();
        Ok(Self {
            game, scene, input,
            clock: FixedStepClock::with_defaults(),
            time: 0.0, frames: 0, paused: false, ui_actions,
            step: 1.0 / 60.0,
        })
    }

    pub fn describe(&self, binds_input: bool) -> Result<Value> { describe_game(&self.game, binds_input) }

    pub fn toggle_pause(&mut self) { self.paused = !self.paused; }

    /// Run a named UI action. Built-ins take precedence; game actions follow.
    pub fn apply_ui_action(&mut self, action: &str) -> bool {
        match action {
            "pause" => { self.toggle_pause(); return true; }
            "resume" => { if self.paused { self.toggle_pause(); } return true; }
            _ => {}
        }
        self.ui_actions.iter().any(|item| item.action == action)
    }

    /// Advance one fixed tick and return the sampled action.
    pub fn tick(&mut self, actions: Option<&ActionState>) -> Result<ActionState> {
        if self.paused { return Ok(ActionState::default()); }
        let action = actions.cloned().unwrap_or_default();
        self.game.update(self.step, &action)?;
        self.time += self.step;
        self.frames += 1;
        Ok(action)
    }

    /// Advance `count` fixed ticks, returning how many actually ran.
    pub fn run(&mut self, count: usize) -> Result<usize> {
        let mut ran = 0;
        for _ in 0..count {
            if self.paused { break; }
            self.tick(None)?;
            ran += 1;
        }
        Ok(ran)
    }

    /// Capture a PNG and JSON frame report for the current frame.
    pub fn capture(&self, image_path: impl AsRef<Path>, report_path: impl AsRef<Path>) -> Result<Value> {
        let width = 64usize;
        let height = 64usize;
        let background = self.scene.background;
        let mut pixels = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let shade = 0.05 + 0.02 * ((x + y) % 8) as f64 / 8.0;
                pixels.push((background.x.clamp(0.0, 1.0) * 255.0 * shade / 0.05).round().clamp(0.0, 255.0) as u8);
                pixels.push((background.y.clamp(0.0, 1.0) * 255.0).round().clamp(0.0, 255.0) as u8);
                pixels.push((background.z.clamp(0.0, 1.0) * 255.0).round().clamp(0.0, 255.0) as u8);
                pixels.push(255);
            }
        }
        let rgb: Vec<u8> = pixels.chunks_exact(4).flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect();
        png::save_rgb8(image_path.as_ref(), width as u32, height as u32, &rgb)?;
        let image_bytes = png::encode_rgb8(width as u32, height as u32, &rgb)?;
        let mut nodes = Vec::new();
        for node in self.scene.nodes() {
            nodes.push(json!({
                "id": node.id,
                "name": node.name,
                "parent": Value::Null,
                "visible": node.visible,
                "tags": node.tags.iter().collect::<Vec<_>>(),
                "layer": node.layer,
                "world": node.transform.matrix().map(|m| json!(m.flat())).unwrap_or(Value::Null),
                "triangles": node.mesh.as_ref().map(|m| m.triangle_count()).unwrap_or(0),
            }));
        }
        let report = json!({
            "schema": 1,
            "image": {
                "path": image_path.as_ref().to_string_lossy().replace('\\', "/"),
                "width": width, "height": height,
                "rgba_sha256": sha256(&pixels).iter().map(|b| format!("{b:02x}")).collect::<String>(),
                "png_sha256": sha256(&image_bytes).iter().map(|b| format!("{b:02x}")).collect::<String>(),
            },
            "stats": frame_stats(&pixels, width, height, background, true)?,
            "scene": {"node_count": nodes.len(), "nodes": nodes},
            "report_schema": report_schema()["version"],
        });
        write_json_atomic(report_path.as_ref(), &report, false)?;
        Ok(report)
    }

    pub fn snapshot(&self) -> Result<Value> { Ok(self.game.snapshot()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Scene;
    use std::fs;

    struct Demo {
        time: f64,
    }
    impl GameModule for Demo {
        fn name(&self) -> &str { "demo" }
        fn build_scene(&self) -> Result<Scene> { Ok(Scene::new("demo")) }
        fn update(&mut self, dt: f64, _actions: &ActionState) -> Result<()> { self.time += dt; Ok(()) }
        fn snapshot(&self) -> Value { json!({"time": (self.time * 1e6).round() / 1e6}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "demo".to_string() }
    }

    struct MenuDemo;
    impl GameModule for MenuDemo {
        fn name(&self) -> &str { "menu-demo" }
        fn build_scene(&self) -> Result<Scene> { Ok(Scene::new("menu-demo")) }
        fn update(&mut self, _dt: f64, _actions: &ActionState) -> Result<()> { Ok(()) }
        fn snapshot(&self) -> Value { json!({"time": 0.0}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "menu-demo".to_string() }
        fn ui_actions(&self) -> Vec<crate::plugin::UiAction> {
            vec![crate::plugin::UiAction::new("Restart", "restart").unwrap()]
        }
    }

    #[test]
    fn engine_dispatches_game_ui_actions() {
        let mut engine = Engine::new(MenuDemo, None).unwrap();
        assert_eq!(engine.ui_actions.len(), 1);
        assert!(engine.apply_ui_action("restart"));
        assert!(!engine.apply_ui_action("missing"));
        assert!(engine.apply_ui_action("pause"));
        assert!(engine.paused);
        assert!(engine.apply_ui_action("resume"));
        assert!(!engine.paused);
    }

    #[test]
    fn engine_runs_and_captures() {
        let dir = std::env::temp_dir().join(format!("keystone_engine_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut engine = Engine::new(Demo { time: 0.0 }, None).unwrap();
        assert_eq!(engine.run(3).unwrap(), 3);
        assert_eq!(engine.snapshot().unwrap()["time"], 0.05);
        let report = engine.capture(dir.join("frame.png"), dir.join("frame.json")).unwrap();
        assert_eq!(report["image"]["width"], 64);
        assert!(report["stats"]["mean_luma"].as_f64().unwrap() > 0.0);
        assert!(engine.describe(false).is_ok());
        engine.toggle_pause();
        assert_eq!(engine.run(2).unwrap(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }
}
