//! Application runtime: world, systems, plugins and a fixed-step loop.
//!
//! Games plug into this layer through `GameModule` and optional `Plugin`
//! implementations, the way an engine host composes subsystems.

use crate::clock::FixedStepClock;
use crate::ecs::{MovementSystem, Schedule, System, World};
use crate::error::Result;
use crate::input::ActionState;
use crate::plugin::GameModule;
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
        app.add_system(crate::behavior_tree::BehaviorSystem);
        app.add_system(MovementSystem);
        app.add_system(crate::physics_world::PhysicsSystem);
        app.add_system(crate::ecs::RenderSystem);
        app.world_mut().insert_resource(TimeScale(1.0));
        app.world_mut().insert_resource(crate::ecs::RenderQueue::default());
        app.world_mut().insert_resource(crate::physics_world::Gravity::default());
        app.world_mut().insert_resource(crate::physics_world::PhysicsReport::default());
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
    paused: bool,
}

impl<G: GameModule> Application<G> {
    pub fn new(game: G, scene: Option<Scene>) -> Result<Self> {
        let scene = match scene { Some(scene) => scene, None => game.build_scene()? };
        Ok(Self {
            game, world: World::new(), schedule: Schedule::new(), scene,
            clock: FixedStepClock::with_defaults(), plugins: Vec::new(),
            time: 0.0, frame: 0, paused: false,
        })
    }

    pub fn world(&self) -> &World { &self.world }
    pub fn world_mut(&mut self) -> &mut World { &mut self.world }
    pub fn schedule(&self) -> &Schedule { &self.schedule }
    pub fn schedule_mut(&mut self) -> &mut Schedule { &mut self.schedule }
    pub fn scene(&self) -> &Scene { &self.scene }

    /// Mirror the current scene into the ECS world.
    pub fn mirror_scene(&mut self) -> std::collections::HashMap<String, crate::ecs::Entity> {
        let scene = self.scene.clone();
        sync_scene_to_world(&scene, &mut self.world)
    }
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

    /// Build the pure frame core view from the current shell state.
    /// The world resource read is the only non-pure input, performed at the edge.
    fn frame_core(&self) -> crate::frame_core::FrameState {
        let scale = self.world.resource::<TimeScale>().map(|value| value.0).unwrap_or(1.0);
        crate::frame_core::FrameState::new()
            .with_time(self.time)
            .with_frame(self.frame)
            .with_scale(scale)
            .with_paused(self.paused)
    }

    /// Advance exactly one fixed simulation step. The decision is pure; every
    /// side effect (resource insert, systems, game update) happens here only.
    pub fn step(&mut self, actions: &ActionState) -> Result<()> {
        use crate::frame_core::{decide, FrameEvent};
        let decision = decide(&self.frame_core(), FrameEvent::Tick);
        self.world.insert_resource(crate::ecs::SimulationStep(decision.dt));
        if decision.step {
            self.schedule.run(&mut self.world);
            self.game.update(decision.dt, actions)?;
        }
        self.time = decision.time;
        self.frame = decision.frame;
        Ok(())
    }

    /// Pause/resume the loop through the state machine (mode changes, not steps).
    pub fn pause(&mut self) {
        use crate::frame_core::{decide, FrameEvent};
        self.paused = decide(&self.frame_core(), FrameEvent::Pause).pause;
    }

    pub fn resume(&mut self) {
        use crate::frame_core::{decide, FrameEvent};
        self.paused = decide(&self.frame_core(), FrameEvent::Resume).pause;
    }

    pub fn paused(&self) -> bool { self.paused }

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

/// Mirror a scene graph into ECS entities, returning id/name -> entity links.
///
/// Nodes with ids use them as keys; unnamed nodes use their name. The mapping
/// lets games find an entity after loading a `.kscene` document.
pub fn sync_scene_to_world(scene: &Scene, world: &mut World) -> std::collections::HashMap<String, crate::ecs::Entity> {
    use crate::ecs::{Children, Entity, LocalTransform, Parent, Renderable};
    use std::collections::HashMap;

    let mut links = HashMap::new();
    for node in scene.nodes() {
        if node.id == "root" && node.name.is_empty() { continue; }
        let key = if node.id.is_empty() { node.name.clone() } else { node.id.clone() };
        let entity = world.spawn_with(LocalTransform {
            position: node.transform.position,
            rotation: node.transform.rotation,
            scale: node.transform.scale,
        });
        if let Some(mesh) = &node.mesh {
            world.insert(entity, Renderable {
                mesh: mesh.clone(),
                color: node.material.map(|material| {
                    let color = material.color;
                    [
                        (color.x.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (color.y.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (color.z.clamp(0.0, 1.0) * 255.0).round() as u8,
                    ]
                }).unwrap_or([200, 200, 200]),
            });
        }
        links.insert(key, entity);
    }

    // Link children by matching scene node names/ids against the mapping.
    for node in scene.nodes() {
        let Some(&entity) = links.get(&if node.id.is_empty() { node.name.clone() } else { node.id.clone() }) else { continue; };
        let children: Vec<Entity> = node.children.iter().filter_map(|child| {
            let key = if child.id.is_empty() { child.name.clone() } else { child.id.clone() };
            links.get(&key).copied()
        }).collect();
        if !children.is_empty() {
            world.insert(entity, Children(children.clone()));
            for child in children { world.insert(child, Parent(entity)); }
        }
    }
    links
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
    fn time_scale_affects_ecs_movement() {
        use crate::ecs::{Position, Velocity};

        let mut normal = Application::new(DemoGame { time: 0.0 }, None).unwrap();
        normal.add_plugin(CorePlugin).unwrap();
        let a = normal.world_mut().spawn_with(Position(Vec3::ZERO));
        normal.world_mut().insert(a, Velocity(Vec3::new(60.0, 0.0, 0.0)));
        normal.run(60).unwrap();
        let normal_x = normal.world().get::<Position>(a).unwrap().0.x;

        let mut fast = Application::new(DemoGame { time: 0.0 }, None).unwrap();
        fast.add_plugin(CorePlugin).unwrap();
        *fast.world_mut().resource_mut::<TimeScale>().unwrap() = TimeScale(2.0);
        let b = fast.world_mut().spawn_with(Position(Vec3::ZERO));
        fast.world_mut().insert(b, Velocity(Vec3::new(60.0, 0.0, 0.0)));
        fast.run(60).unwrap();
        let fast_x = fast.world().get::<Position>(b).unwrap().0.x;

        assert!((normal_x - 60.0).abs() < 1e-9, "normal 60-step movement: {normal_x}");
        assert!((fast_x - 120.0).abs() < 1e-9, "2x time scale must double movement: {fast_x}");
        assert!((fast.time() - 2.0).abs() < 1e-9, "scaled game time: {}", fast.time());
    }

    #[test]
    fn application_pause_resume_drives_the_pure_frame_core() {
        use crate::replay::FIXED_STEP;

        let mut app = Application::new(DemoGame { time: 0.0 }, None).unwrap();
        app.add_plugin(CorePlugin).unwrap();
        assert!(!app.paused());

        app.run(3).unwrap();
        assert_eq!(app.frame(), 3);
        assert!((app.time() - 3.0 * FIXED_STEP).abs() < 1e-12);

        app.pause();
        assert!(app.paused());
        let frame_before = app.frame();
        let time_before = app.time();
        app.run(5).unwrap();
        assert_eq!(app.frame(), frame_before, "paused ticks must not advance frames");
        assert!((app.time() - time_before).abs() < 1e-12, "paused ticks must not advance time");
        assert_eq!(app.game().time, time_before, "paused ticks must not update the game");

        app.resume();
        assert!(!app.paused());
        app.run(1).unwrap();
        assert_eq!(app.frame(), frame_before + 1);
        assert!((app.time() - (time_before + FIXED_STEP)).abs() < 1e-12);
    }

    #[test]
    fn scene_graph_mirrors_into_ecs() {
        use crate::ecs::{Children, LocalTransform, Parent, Renderable};

        let mut scene = Scene::new("demo");
        let root = crate::scene::Node::new("root-node").with_id("holder").unwrap();
        let mut cube = crate::scene::Node::new("cube")
            .with_id("cube-1").unwrap()
            .with_transform(crate::scene::Transform::with_position(Vec3::new(1.0, 0.0, 0.0)).unwrap());
        cube.mesh = Some(crate::primitives::cube_default());
        let mut child = crate::scene::Node::new("child").with_id("child-1").unwrap();
        child.transform = crate::scene::Transform::with_position(Vec3::new(0.0, 1.0, 0.0)).unwrap();
        cube.add_child(child).unwrap();
        // The scene root holds "root"; cube is a child of the scene root.
        let mut holder = root;
        holder.add_child(cube).unwrap();
        scene.add(holder).unwrap();

        let mut world = World::new();
        let links = sync_scene_to_world(&scene, &mut world);
        let cube_entity = links["cube-1"];
        let child_entity = links["child-1"];
        assert_eq!(world.get::<LocalTransform>(cube_entity).unwrap().position, Vec3::new(1.0, 0.0, 0.0));
        assert!(world.has::<Renderable>(cube_entity));
        assert_eq!(world.get::<Children>(cube_entity).unwrap().0, vec![child_entity]);
        assert_eq!(world.get::<Parent>(child_entity).unwrap().0, cube_entity);

        let mut app = Application::new(DemoGame { time: 0.0 }, Some(scene)).unwrap();
        app.add_plugin(CorePlugin).unwrap();
        let mirrored = app.mirror_scene();
        app.run(1).unwrap();
        let world_matrix = app.world().get::<crate::ecs::WorldTransform>(mirrored["child-1"]).unwrap().0;
        let point = world_matrix.transform_point(Vec3::ZERO).unwrap();
        assert!((point.x - 1.0).abs() < 1e-9 && (point.y - 1.0).abs() < 1e-9);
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
            json!("hierarchy"), json!("behavior"), json!("movement"), json!("physics"), json!("render-queue"),
        ]);

        app.advance_wall_time(1.0, &ActionState::default()).unwrap(); // prime the clock baseline
        let before = app.frame();
        let steps = app.advance_wall_time(61.0 / 60.0, &ActionState::default()).unwrap();
        assert_eq!(steps, 1);
        assert_eq!(app.frame(), before + 1);
    }
}
