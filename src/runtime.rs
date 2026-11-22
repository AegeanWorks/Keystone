//! Application runtime: world, systems, plugins and a fixed-step loop.
//!
//! Games plug into this layer through `GameModule` and optional `Plugin`
//! implementations, the way an engine host composes subsystems.

use crate::clock::FixedStepClock;
use crate::ecs::{MovementSystem, Schedule, System, World};
use crate::error::Result;
use crate::input::ActionState;
use crate::plugin::GameModule;
use crate::replay::FIXED_STEP;
use crate::scene::Scene;
use serde_json::{json, Value};

/// A composable engine subsystem installed before the loop starts.
pub trait Plugin<G: GameModule>: Send {
    fn name(&self) -> &'static str;
    fn build(&self, app: &mut Application<G>) -> Result<()>;
}

/// Installs the built-in movement system and a global time-scale resource.
pub struct CorePlugin;

impl<G: GameModule> Plugin<G> for CorePlugin {
    fn name(&self) -> &'static str { "core" }

    fn build(&self, app: &mut Application<G>) -> Result<()> {
        app.add_system(crate::ecs::HierarchySystem);
        app.add_system(MovementSystem);
        app.add_system(crate::ecs::RenderSystem);
        app.world_mut().insert_resource(TimeScale(1.0));
        app.world_mut().insert_resource(crate::ecs::RenderQueue::default());
        Ok(())
    }
}

/// Global multiplier applied to simulation time by game code.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeScale(pub f64);

/// The running engine application around one game.
pub struct Application<G: GameModule> {
    game: G,
    world: World,
    schedule: Schedule,
    scene: Scene,
    clock: FixedStepClock,
    plugins: Vec<&'static str>,
    time: f64,
    frame: u64,
}

impl<G: GameModule> Application<G> {
    pub fn new(game: G, scene: Option<Scene>) -> Result<Self> {
        let scene = match scene { Some(scene) => scene, None => game.build_scene()? };
        Ok(Self {
            game, world: World::new(), schedule: Schedule::new(), scene,
            clock: FixedStepClock::with_defaults(), plugins: Vec::new(),
            time: 0.0, frame: 0,
        })
    }

    pub fn world(&self) -> &World { &self.world }
    pub fn world_mut(&mut self) -> &mut World { &mut self.world }
    pub fn schedule(&self) -> &Schedule { &self.schedule }
    pub fn schedule_mut(&mut self) -> &mut Schedule { &mut self.schedule }
    pub fn scene(&self) -> &Scene { &self.scene }
    pub fn game(&self) -> &G { &self.game }
    pub fn time(&self) -> f64 { self.time }
    pub fn frame(&self) -> u64 { self.frame }
    pub fn plugins(&self) -> &[&'static str] { &self.plugins }

    pub fn add_system<S: System + 'static>(&mut self, system: S) {
        self.schedule.add(system);
    }

    /// Install a plugin once, before the loop starts.
    pub fn add_plugin<P: Plugin<G>>(&mut self, plugin: P) -> Result<()> {
        let name = plugin.name();
        plugin.build(self)?;
        self.plugins.push(name);
        Ok(())
    }

    /// Advance exactly one fixed simulation step.
    pub fn step(&mut self, actions: &ActionState) -> Result<()> {
        let scale = self.world.resource::<TimeScale>().map(|value| value.0).unwrap_or(1.0);
        let dt = FIXED_STEP * scale;
        self.schedule.run(&mut self.world);
        self.game.update(dt, actions)?;
        self.time += dt;
        self.frame += 1;
        Ok(())
    }

    /// Run `frames` fixed steps with neutral input.
    pub fn run(&mut self, frames: usize) -> Result<usize> {
        for _ in 0..frames {
            self.step(&ActionState::default())?;
        }
        Ok(frames)
    }

    /// Advance from a wall-clock sample, running every released fixed step.
    pub fn advance_wall_time(&mut self, now: f64, actions: &ActionState) -> Result<usize> {
        let steps = self.clock.advance(now)?;
        for _ in &steps { self.step(actions)?; }
        Ok(steps.len())
    }

    pub fn snapshot(&self) -> Result<Value> {
        Ok(json!({
            "schema": 1,
            "game": self.game.name(),
            "frame": self.frame,
            "time": (self.time * 1e6).round() / 1e6,
            "entities": self.world.len(),
            "systems": self.schedule.names(),
            "plugins": self.plugins,
            "game_snapshot": self.game.snapshot(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::{Position, Velocity};
    use crate::math3d::Vec3;

    struct DemoGame { time: f64 }
    impl GameModule for DemoGame {
        fn name(&self) -> &str { "demo" }
        fn build_scene(&self) -> Result<Scene> { Ok(Scene::new("demo")) }
        fn update(&mut self, dt: f64, _actions: &ActionState) -> Result<()> { self.time += dt; Ok(()) }
        fn snapshot(&self) -> Value { json!({"time": (self.time * 1e6).round() / 1e6}) }
        fn actions(&self) -> Value { json!({"axes": []}) }
        fn status(&self) -> String { "demo".to_string() }
    }

    #[test]
    fn application_runs_systems_and_game() {
        let mut app = Application::new(DemoGame { time: 0.0 }, None).unwrap();
        app.add_plugin(CorePlugin).unwrap();
        let entity = app.world_mut().spawn_with(Position(Vec3::ZERO));
        app.world_mut().insert(entity, Velocity(Vec3::new(1.0, 0.0, 0.0)));

        assert_eq!(app.run(60).unwrap(), 60);
        assert_eq!(app.frame(), 60);
        assert!((app.time() - 1.0).abs() < 1e-9);
        let position = app.world().get::<Position>(entity).unwrap().0;
        assert!((position.x - 1.0).abs() < 1e-9);
        assert_eq!(app.plugins(), &["core"]);
        let snapshot = app.snapshot().unwrap();
        assert_eq!(snapshot["entities"], 1);
        assert_eq!(snapshot["systems"].as_array().unwrap(), &[
            json!("hierarchy"), json!("movement"), json!("render-queue"),
        ]);

        app.advance_wall_time(1.0, &ActionState::default()).unwrap(); // prime the clock baseline
        let before = app.frame();
        let steps = app.advance_wall_time(61.0 / 60.0, &ActionState::default()).unwrap();
        assert_eq!(steps, 1);
        assert_eq!(app.frame(), before + 1);
    }
}
