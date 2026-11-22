//! Entity-component-system core: sparse-set component storage, queries,
//! deferred commands and an ordered system schedule.
//!
//! This is the runtime foundation for a Unity/Unreal-style engine: games
//! compose behavior from entities, components and systems instead of a single
//! opaque game object.

use crate::math3d::Vec3;
use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};

/// A stable entity handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Entity(pub u64);

impl Entity {
    pub const NULL: Entity = Entity(0);
    pub fn is_null(self) -> bool { self == Self::NULL }
}

type ComponentMap = HashMap<Entity, Box<dyn Any + Send + Sync>>;

/// The world holds entities, their components and global resources.
#[derive(Default)]
pub struct World {
    entities: HashSet<Entity>,
    components: HashMap<TypeId, ComponentMap>,
    resources: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
    next: u64,
}

impl World {
    pub fn new() -> Self { Self::default() }

    /// Spawn a new entity with no components.
    pub fn spawn(&mut self) -> Entity {
        self.next += 1;
        let entity = Entity(self.next);
        self.entities.insert(entity);
        entity
    }

    /// Spawn an entity with one component.
    pub fn spawn_with<T: 'static + Send + Sync>(&mut self, component: T) -> Entity {
        let entity = self.spawn();
        self.insert(entity, component);
        entity
    }

    pub fn contains(&self, entity: Entity) -> bool { self.entities.contains(&entity) }
    pub fn len(&self) -> usize { self.entities.len() }
    pub fn is_empty(&self) -> bool { self.entities.is_empty() }

    /// Destroy an entity and all of its components.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        if !self.entities.remove(&entity) { return false; }
        for map in self.components.values_mut() { map.remove(&entity); }
        true
    }

    /// Insert a component, replacing any previous value of the same type.
    pub fn insert<T: 'static + Send + Sync>(&mut self, entity: Entity, component: T) -> Option<T> {
        if !self.entities.contains(&entity) { return None; }
        let previous = self.components.entry(TypeId::of::<T>()).or_default()
            .insert(entity, Box::new(component));
        previous.and_then(|value| value.downcast::<T>().ok()).map(|value| *value)
    }

    pub fn get<T: 'static + Send + Sync>(&self, entity: Entity) -> Option<&T> {
        self.components.get(&TypeId::of::<T>())
            .and_then(|map| map.get(&entity))
            .and_then(|value| value.downcast_ref::<T>())
    }

    pub fn get_mut<T: 'static + Send + Sync>(&mut self, entity: Entity) -> Option<&mut T> {
        self.components.get_mut(&TypeId::of::<T>())
            .and_then(|map| map.get_mut(&entity))
            .and_then(|value| value.downcast_mut::<T>())
    }

    pub fn remove<T: 'static + Send + Sync>(&mut self, entity: Entity) -> Option<T> {
        self.components.get_mut(&TypeId::of::<T>())
            .and_then(|map| map.remove(&entity))
            .and_then(|value| value.downcast::<T>().ok())
            .map(|value| *value)
    }

    pub fn has<T: 'static + Send + Sync>(&self, entity: Entity) -> bool {
        self.components.get(&TypeId::of::<T>()).map(|map| map.contains_key(&entity)).unwrap_or(false)
    }

    /// Immutable query over all entities having `T`.
    pub fn query<T: 'static + Send + Sync>(&self) -> Vec<(Entity, &T)> {
        self.components.get(&TypeId::of::<T>())
            .map(|map| map.iter().filter_map(|(entity, value)| {
                value.downcast_ref::<T>().map(|value| (*entity, value))
            }).collect())
            .unwrap_or_default()
    }

    /// Mutable query over all entities having `T`.
    pub fn query_mut<T: 'static + Send + Sync>(&mut self) -> Vec<(Entity, &mut T)> {
        self.components.get_mut(&TypeId::of::<T>())
            .map(|map| map.iter_mut().filter_map(|(entity, value)| {
                value.downcast_mut::<T>().map(|value| (*entity, value))
            }).collect())
            .unwrap_or_default()
    }

    /// Query entities having both `A` and `B`, returning immutable references.
    pub fn query2<A: 'static + Send + Sync, B: 'static + Send + Sync>(&self) -> Vec<(Entity, &A, &B)> {
        let Some(a_map) = self.components.get(&TypeId::of::<A>()) else { return Vec::new(); };
        let Some(b_map) = self.components.get(&TypeId::of::<B>()) else { return Vec::new(); };
        let mut result = Vec::new();
        for (entity, value) in a_map {
            if let (Some(a), Some(b)) = (
                value.downcast_ref::<A>(),
                b_map.get(entity).and_then(|value| value.downcast_ref::<B>()),
            ) {
                result.push((*entity, a, b));
            }
        }
        result
    }

    /// Insert a global resource.
    pub fn insert_resource<T: 'static + Send + Sync>(&mut self, resource: T) -> Option<T> {
        self.resources.insert(TypeId::of::<T>(), Box::new(resource))
            .and_then(|value| value.downcast::<T>().ok()).map(|value| *value)
    }

    pub fn resource<T: 'static + Send + Sync>(&self) -> Option<&T> {
        self.resources.get(&TypeId::of::<T>())
            .and_then(|value| value.downcast_ref::<T>())
    }

    pub fn resource_mut<T: 'static + Send + Sync>(&mut self) -> Option<&mut T> {
        self.resources.get_mut(&TypeId::of::<T>())
            .and_then(|value| value.downcast_mut::<T>())
    }

    pub fn clear(&mut self) {
        self.entities.clear();
        self.components.clear();
        self.resources.clear();
        self.next = 0;
    }
}

/// A deferred mutation applied after a system finishes.
pub enum Command {
    Despawn(Entity),
    InsertAny(Entity, TypeId, Box<dyn Any + Send + Sync>),
}

/// Collects deferred mutations from one system tick.
#[derive(Default)]
pub struct CommandBuffer {
    commands: Vec<Command>,
}

impl CommandBuffer {
    pub fn new() -> Self { Self::default() }

    pub fn despawn(&mut self, entity: Entity) { self.commands.push(Command::Despawn(entity)); }

    pub fn insert<T: 'static + Send + Sync>(&mut self, entity: Entity, component: T) {
        self.commands.push(Command::InsertAny(entity, TypeId::of::<T>(), Box::new(component)));
    }

    pub fn len(&self) -> usize { self.commands.len() }
    pub fn is_empty(&self) -> bool { self.commands.is_empty() }

    /// Apply all queued commands in order.
    pub fn apply(self, world: &mut World) {
        for command in self.commands {
            match command {
                Command::Despawn(entity) => { world.despawn(entity); }
                Command::InsertAny(entity, type_id, value) => {
                    if world.contains(entity) {
                        world.components.entry(type_id).or_default().insert(entity, value);
                    }
                }
            }
        }
    }
}

/// One unit of engine behavior executed by a [`Schedule`].
pub trait System: Send {
    fn name(&self) -> &'static str;
    fn run(&mut self, world: &mut World, commands: &mut CommandBuffer);
}

/// An ordered list of systems, run once per frame in insertion order.
#[derive(Default)]
pub struct Schedule {
    systems: Vec<Box<dyn System>>,
}

impl Schedule {
    pub fn new() -> Self { Self::default() }

    pub fn add<S: System + 'static>(&mut self, system: S) {
        self.systems.push(Box::new(system));
    }

    pub fn len(&self) -> usize { self.systems.len() }
    pub fn is_empty(&self) -> bool { self.systems.is_empty() }
    pub fn names(&self) -> Vec<&'static str> { self.systems.iter().map(|system| system.name()).collect() }

    /// Run every system, applying its deferred commands immediately afterwards.
    pub fn run(&mut self, world: &mut World) {
        for system in &mut self.systems {
            let mut commands = CommandBuffer::new();
            system.run(world, &mut commands);
            commands.apply(world);
        }
    }
}

/// Position component used by the built-in movement system.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position(pub Vec3);

/// Velocity component used by the built-in movement system.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Velocity(pub Vec3);

/// The simulation step used by built-in systems this frame.
///
/// Defaults to `FIXED_STEP` when absent. The application runtime inserts the
/// time-scale-adjusted value before running the schedule so that time scaling
/// affects ECS movement, not only `GameModule::update`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimulationStep(pub f64);

/// Integrates velocity into position for every entity having both.
pub struct MovementSystem;

impl System for MovementSystem {
    fn name(&self) -> &'static str { "movement" }

    fn run(&mut self, world: &mut World, _commands: &mut CommandBuffer) {
        let dt = world.resource::<SimulationStep>()
            .map(|step| step.0).unwrap_or(crate::replay::FIXED_STEP);
        let velocities: Vec<(Entity, Vec3)> = world.query::<Velocity>()
            .into_iter().map(|(entity, velocity)| (entity, velocity.0)).collect();
        for (entity, velocity) in velocities {
            if let Some(position) = world.get_mut::<Position>(entity) {
                position.0 = position.0 + velocity * dt;
            }
        }
    }
}

/// Local transform of an entity in parent space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocalTransform {
    pub position: Vec3,
    pub rotation: crate::math3d::Quat,
    pub scale: Vec3,
}

impl Default for LocalTransform {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: crate::math3d::Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl LocalTransform {
    pub fn at(position: Vec3) -> Self { Self { position, ..Self::default() } }
    pub fn matrix(&self) -> crate::math3d::Mat4 {
        crate::math3d::Mat4::translation(self.position.x, self.position.y, self.position.z)
            * self.rotation.to_mat4().unwrap_or(crate::math3d::Mat4::identity())
            * crate::math3d::Mat4::scale(self.scale.x, self.scale.y, self.scale.z)
    }
}

/// World-space transform computed from the hierarchy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldTransform(pub crate::math3d::Mat4);

/// Parent link; the entity's world transform is parent's world times local.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parent(pub Entity);

/// Child list maintained by games when building hierarchies.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Children(pub Vec<Entity>);

/// Computes world transforms for every entity with a local transform.
pub struct HierarchySystem;

impl System for HierarchySystem {
    fn name(&self) -> &'static str { "hierarchy" }

    fn run(&mut self, world: &mut World, _commands: &mut CommandBuffer) {
        let mut entries: Vec<(Entity, usize)> = world.query::<LocalTransform>()
            .into_iter()
            .map(|(entity, _)| {
                let mut depth = 0usize;
                let mut cursor = entity;
                while let Some(parent) = world.get::<Parent>(cursor) {
                    if parent.0 == cursor || depth > 64 { break; }
                    cursor = parent.0;
                    depth += 1;
                }
                (entity, depth)
            })
            .collect();
        entries.sort_by_key(|(_, depth)| *depth);
        for (entity, _) in entries {
            let Some(local) = world.get::<LocalTransform>(entity).map(|value| value.matrix()) else { continue; };
            let world_matrix = match world.get::<Parent>(entity) {
                Some(parent) => world.get::<WorldTransform>(parent.0).map(|value| value.0 * local).unwrap_or(local),
                None => local,
            };
            world.insert(entity, WorldTransform(world_matrix));
        }
    }
}

/// A renderable mesh attached to an entity.
#[derive(Debug, Clone, PartialEq)]
pub struct Renderable {
    pub mesh: crate::geometry::MeshData,
    pub color: [u8; 3],
}

/// One draw command produced for the renderer.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawCommand {
    pub entity: Entity,
    pub mesh: crate::geometry::MeshData,
    pub model: crate::math3d::Mat4,
    pub color: [u8; 3],
}

/// Global queue of draw commands filled by `RenderSystem`.
#[derive(Debug, Default, Clone)]
pub struct RenderQueue(pub Vec<DrawCommand>);

/// Collects visible renderables into the global `RenderQueue`.
pub struct RenderSystem;

impl System for RenderSystem {
    fn name(&self) -> &'static str { "render-queue" }

    fn run(&mut self, world: &mut World, _commands: &mut CommandBuffer) {
        if world.resource::<RenderQueue>().is_none() {
            world.insert_resource(RenderQueue::default());
        }
        let mut commands = Vec::new();
        for (entity, transform, renderable) in world.query2::<WorldTransform, Renderable>() {
            commands.push(DrawCommand {
                entity, mesh: renderable.mesh.clone(),
                model: transform.0, color: renderable.color,
            });
        }
        if let Some(queue) = world.resource_mut::<RenderQueue>() {
            queue.0 = commands;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_spawn_query_and_despawn() {
        let mut world = World::new();
        let a = world.spawn_with(Position(Vec3::ZERO));
        let b = world.spawn_with(Position(Vec3::RIGHT));
        assert_eq!(world.len(), 2);
        assert_eq!(world.query::<Position>().len(), 2);
        assert!(world.has::<Position>(a));
        assert!(!world.has::<Velocity>(a));
        assert_eq!(world.insert(a, Velocity(Vec3::UP)), None);
        assert_eq!(world.query2::<Position, Velocity>().len(), 1);
        world.get_mut::<Position>(b).unwrap().0 = Vec3::UP;
        assert_eq!(world.get::<Position>(b).unwrap().0, Vec3::UP);
        assert_eq!(world.remove::<Velocity>(a), Some(Velocity(Vec3::UP)));
        assert!(world.despawn(a));
        assert!(!world.despawn(a));
        assert_eq!(world.len(), 1);
    }

    #[test]
    fn schedule_runs_systems_in_order() {
        use std::sync::{Arc, Mutex};

        struct Stamp(&'static str, Arc<Mutex<Vec<&'static str>>>);
        impl System for Stamp {
            fn name(&self) -> &'static str { self.0 }
            fn run(&mut self, _world: &mut World, _commands: &mut CommandBuffer) {
                self.1.lock().unwrap().push(self.0);
            }
        }
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut schedule = Schedule::new();
        schedule.add(Stamp("first", log.clone()));
        schedule.add(Stamp("second", log.clone()));
        assert_eq!(schedule.names(), vec!["first", "second"]);
        assert_eq!(schedule.len(), 2);
        let mut world = World::new();
        schedule.run(&mut world);
        assert_eq!(*log.lock().unwrap(), vec!["first", "second"]);
    }

    #[test]
    fn movement_system_integrates_velocity() {
        let mut world = World::new();
        let entity = world.spawn_with(Position(Vec3::ZERO));
        world.insert(entity, Velocity(Vec3::new(60.0, 0.0, 0.0)));
        let mut schedule = Schedule::new();
        schedule.add(MovementSystem);
        schedule.run(&mut world);
        let position = world.get::<Position>(entity).unwrap().0;
        assert!((position.x - 1.0).abs() < 1e-9);
    }

    #[test]
    fn command_buffer_defers_changes() {
        let mut world = World::new();
        let entity = world.spawn_with(Position(Vec3::ZERO));
        let mut commands = CommandBuffer::new();
        commands.insert(entity, Velocity(Vec3::RIGHT));
        commands.despawn(Entity::NULL);
        assert_eq!(commands.len(), 2);
        assert!(!world.has::<Velocity>(entity));
        commands.apply(&mut world);
        assert!(world.has::<Velocity>(entity));
    }

    #[test]
    fn hierarchy_computes_world_transforms() {
        let mut world = World::new();
        let root = world.spawn_with(LocalTransform::at(Vec3::new(1.0, 0.0, 0.0)));
        let child = world.spawn_with(LocalTransform::at(Vec3::new(0.0, 1.0, 0.0)));
        world.insert(child, Parent(root));
        world.insert(root, Children(vec![child]));
        let mut schedule = Schedule::new();
        schedule.add(HierarchySystem);
        schedule.run(&mut world);
        let world_matrix = world.get::<WorldTransform>(child).unwrap().0;
        let point = world_matrix.transform_point(Vec3::ZERO).unwrap();
        assert!((point.x - 1.0).abs() < 1e-9 && (point.y - 1.0).abs() < 1e-9);
    }

    #[test]
    fn render_system_builds_a_draw_queue() {
        let mut world = World::new();
        world.insert_resource(RenderQueue::default());
        let entity = world.spawn_with(WorldTransform(crate::math3d::Mat4::identity()));
        world.insert(entity, Renderable {
            mesh: crate::primitives::cube_default(), color: [255, 0, 0],
        });
        let mut schedule = Schedule::new();
        schedule.add(RenderSystem);
        schedule.run(&mut world);
        let queue = world.resource::<RenderQueue>().unwrap();
        assert_eq!(queue.0.len(), 1);
        assert_eq!(queue.0[0].entity, entity);
        assert_eq!(queue.0[0].color, [255, 0, 0]);
        assert_eq!(queue.0[0].mesh.triangle_count(), 12);
    }

    #[test]
    fn resources_are_typed_globals() {
        let mut world = World::new();
        assert_eq!(world.insert_resource(42i32), None);
        assert_eq!(world.resource::<i32>(), Some(&42));
        *world.resource_mut::<i32>().unwrap() = 7;
        assert_eq!(world.resource::<i32>(), Some(&7));
    }
}
