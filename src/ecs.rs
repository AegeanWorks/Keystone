//! Entity-component-system core: sparse-set component storage, queries,
//! deferred commands and an ordered system schedule.
//!
//! This is the runtime foundation for a Unity/Unreal-style engine: games
//! compose behavior from entities, components and systems instead of a single
//! opaque game object.

use crate::math3d::Vec3;
use std::any::{Any, TypeId};
use std::cell::UnsafeCell;
use std::collections::{HashMap, HashSet};

/// A stable entity handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Entity(pub u64);

impl Entity {
    pub const NULL: Entity = Entity(0);
    pub fn is_null(self) -> bool { self == Self::NULL }
}

/// Change-detection ticks recorded for one component instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticks {
    pub added: u64,
    pub changed: u64,
}

/// Dense sparse-set storage for one component type.
///
/// Iteration walks a contiguous `Vec<T>` (cache-friendly) and entity lookup uses
/// a sparse index. Swap-removal keeps the dense arrays compact. This replaces
/// the previous `HashMap<Entity, Box<dyn Any>>` per type.
pub struct SparseSet<T> {
    sparse: HashMap<Entity, usize>,
    dense: Vec<Entity>,
    data: Vec<T>,
    ticks: Vec<Ticks>,
}

impl<T> Default for SparseSet<T> {
    fn default() -> Self { Self { sparse: HashMap::new(), dense: Vec::new(), data: Vec::new(), ticks: Vec::new() } }
}

impl<T> SparseSet<T> {
    fn insert(&mut self, entity: Entity, value: T, tick: u64) -> Option<T> {
        if let Some(&index) = self.sparse.get(&entity) {
            let old = std::mem::replace(&mut self.data[index], value);
            self.ticks[index].changed = tick;
            return Some(old);
        }
        let index = self.dense.len();
        self.sparse.insert(entity, index);
        self.dense.push(entity);
        self.data.push(value);
        self.ticks.push(Ticks { added: tick, changed: tick });
        None
    }

    fn get(&self, entity: Entity) -> Option<&T> {
        self.sparse.get(&entity).map(|&index| &self.data[index])
    }

    fn get_mut(&mut self, entity: Entity, tick: u64) -> Option<&mut T> {
        let index = *self.sparse.get(&entity)?;
        self.ticks[index].changed = tick;
        Some(&mut self.data[index])
    }

    fn remove(&mut self, entity: Entity) -> Option<T> {
        let index = self.sparse.remove(&entity)?;
        let last = self.dense.len() - 1;
        if index != last {
            self.dense.swap(index, last);
            self.data.swap(index, last);
            self.ticks.swap(index, last);
            let moved = self.dense[index];
            self.sparse.insert(moved, index);
        }
        self.dense.pop();
        self.ticks.pop();
        self.data.pop()
    }

    pub fn len(&self) -> usize { self.dense.len() }
    pub fn is_empty(&self) -> bool { self.dense.is_empty() }
}

/// Type-erased component column so `World` can drop/despawn across types.
trait ComponentColumn: Any + Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn remove_entity(&mut self, entity: Entity);
}

impl<T: 'static + Send + Sync> ComponentColumn for SparseSet<T> {
    fn as_any(&self) -> &dyn Any { self }
    fn as_any_mut(&mut self) -> &mut dyn Any { self }
    fn remove_entity(&mut self, entity: Entity) { self.remove(entity); }
}

/// The world holds entities, their components and global resources.
#[derive(Default)]
pub struct World {
    entities: HashSet<Entity>,
    components: HashMap<TypeId, Box<dyn ComponentColumn>>,
    resources: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
    next: u64,
    tick: u64,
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
        for column in self.components.values_mut() { column.remove_entity(entity); }
        true
    }

    /// Insert a component, replacing any previous value of the same type.
    pub fn insert<T: 'static + Send + Sync>(&mut self, entity: Entity, component: T) -> Option<T> {
        if !self.entities.contains(&entity) { return None; }
        self.tick = self.tick.wrapping_add(1);
        let column = self.components.entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(SparseSet::<T>::default()));
        let set = column.as_any_mut().downcast_mut::<SparseSet<T>>().expect("component column type");
        set.insert(entity, component, self.tick)
    }

    pub fn get<T: 'static + Send + Sync>(&self, entity: Entity) -> Option<&T> {
        self.components.get(&TypeId::of::<T>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<T>>())
            .and_then(|set| set.get(entity))
    }

    pub fn get_mut<T: 'static + Send + Sync>(&mut self, entity: Entity) -> Option<&mut T> {
        self.tick = self.tick.wrapping_add(1);
        let column = self.components.get_mut(&TypeId::of::<T>())?;
        let set = column.as_any_mut().downcast_mut::<SparseSet<T>>()?;
        let tick = self.tick;
        set.get_mut(entity, tick)
    }

    pub fn remove<T: 'static + Send + Sync>(&mut self, entity: Entity) -> Option<T> {
        let column = self.components.get_mut(&TypeId::of::<T>())?;
        column.as_any_mut().downcast_mut::<SparseSet<T>>()?.remove(entity)
    }

    pub fn has<T: 'static + Send + Sync>(&self, entity: Entity) -> bool {
        self.components.get(&TypeId::of::<T>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<T>>())
            .map(|set| set.sparse.contains_key(&entity)).unwrap_or(false)
    }

    /// Immutable query over all entities having `T`.
    pub fn query<T: 'static + Send + Sync>(&self) -> Vec<(Entity, &T)> {
        self.components.get(&TypeId::of::<T>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<T>>())
            .map(|set| set.dense.iter().copied().zip(set.data.iter()).collect())
            .unwrap_or_default()
    }

    /// Mutable query over all entities having `T`.
    pub fn query_mut<T: 'static + Send + Sync>(&mut self) -> Vec<(Entity, &mut T)> {
        self.tick = self.tick.wrapping_add(1);
        let column = self.components.get_mut(&TypeId::of::<T>());
        let Some(column) = column else { return Vec::new(); };
        let Some(set) = column.as_any_mut().downcast_mut::<SparseSet<T>>() else { return Vec::new(); };
        let tick = self.tick;
        set.dense.iter().copied().zip(set.data.iter_mut())
            .map(|(entity, value)| {
                if let Some(&index) = set.sparse.get(&entity) { set.ticks[index].changed = tick; }
                (entity, value)
            }).collect()
    }

    /// Query entities having both `A` and `B`, returning immutable references.
    pub fn query2<A: 'static + Send + Sync, B: 'static + Send + Sync>(&self) -> Vec<(Entity, &A, &B)> {
        let Some(a) = self.components.get(&TypeId::of::<A>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<A>>()) else { return Vec::new(); };
        let Some(b) = self.components.get(&TypeId::of::<B>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<B>>()) else { return Vec::new(); };
        a.dense.iter().copied().zip(a.data.iter()).filter_map(|(entity, av)| {
            b.sparse.get(&entity).map(|&index| (entity, av, &b.data[index]))
        }).collect()
    }

    /// Query entities having `A`, `B` and `C` (N-ary parity with Unity/Bevy).
    pub fn query3<A: 'static + Send + Sync, B: 'static + Send + Sync, C: 'static + Send + Sync>(
        &self,
    ) -> Vec<(Entity, &A, &B, &C)> {
        let Some(a) = self.components.get(&TypeId::of::<A>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<A>>()) else { return Vec::new(); };
        let Some(b) = self.components.get(&TypeId::of::<B>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<B>>()) else { return Vec::new(); };
        let Some(c) = self.components.get(&TypeId::of::<C>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<C>>()) else { return Vec::new(); };
        a.dense.iter().copied().zip(a.data.iter()).filter_map(|(entity, av)| {
            let bi = *b.sparse.get(&entity)?;
            let ci = *c.sparse.get(&entity)?;
            Some((entity, av, &b.data[bi], &c.data[ci]))
        }).collect()
    }

    /// Current change-detection tick, bumped on every component mutation.
    pub fn change_tick(&self) -> u64 { self.tick }

    /// Entities whose `T` was added at or after `since`.
    pub fn inserted_since<T: 'static + Send + Sync>(&self, since: u64) -> Vec<Entity> {
        self.components.get(&TypeId::of::<T>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<T>>())
            .map(|set| set.dense.iter().copied().zip(set.ticks.iter())
                .filter_map(|(entity, ticks)| (ticks.added > since).then_some(entity)).collect())
            .unwrap_or_default()
    }

    /// Entities whose `T` was modified at or after `since` (excluding additions).
    pub fn modified_since<T: 'static + Send + Sync>(&self, since: u64) -> Vec<Entity> {
        self.components.get(&TypeId::of::<T>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<T>>())
            .map(|set| set.dense.iter().copied().zip(set.ticks.iter())
                .filter_map(|(entity, ticks)| {
                    (ticks.changed > since && ticks.added <= since).then_some(entity)
                }).collect())
            .unwrap_or_default()
    }

    /// All recorded ticks for `T`, in dense iteration order.
    pub fn ticks<T: 'static + Send + Sync>(&self) -> Vec<(Entity, Ticks)> {
        self.components.get(&TypeId::of::<T>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<T>>())
            .map(|set| set.dense.iter().copied().zip(set.ticks.iter().copied()).collect())
            .unwrap_or_default()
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
    /// Type-erased closure so deferred inserts can build the right sparse set.
    Apply(Box<dyn FnOnce(&mut World) + Send>),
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
        self.commands.push(Command::Apply(Box::new(move |world: &mut World| {
            world.insert(entity, component);
        })));
    }

    /// Queue an arbitrary deferred mutation (e.g. remove or resource update).
    pub fn apply_fn<F: FnOnce(&mut World) + Send + 'static>(&mut self, function: F) {
        self.commands.push(Command::Apply(Box::new(function)));
    }

    pub fn len(&self) -> usize { self.commands.len() }
    pub fn is_empty(&self) -> bool { self.commands.is_empty() }

    /// Apply all queued commands in order.
    pub fn apply(self, world: &mut World) {
        for command in self.commands {
            match command {
                Command::Despawn(entity) => { world.despawn(entity); }
                Command::Apply(function) => function(world),
            }
        }
    }
}

/// Declares which component/resource types a system touches.
///
/// Unknown access conflicts with everything, so a system that does not
/// declare access is never reordered. `Schedule::plan` uses these declarations
/// to report which systems could share a parallel batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemAccess {
    pub reads: Vec<TypeId>,
    pub writes: Vec<TypeId>,
    pub unknown: bool,
}

impl SystemAccess {
    pub fn known(reads: Vec<TypeId>, writes: Vec<TypeId>) -> Self {
        Self { reads, writes, unknown: false }
    }

    pub fn conflicts_with(&self, other: &Self) -> bool {
        if self.unknown || other.unknown { return true; }
        self.writes.iter().any(|id| other.reads.contains(id) || other.writes.contains(id))
            || other.writes.iter().any(|id| self.reads.contains(id))
    }
}

/// Enables deterministic chunk-parallel execution for independent systems.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParallelConfig {
    pub enabled: bool,
    pub workers: usize,
}

impl Default for ParallelConfig {
    fn default() -> Self { Self { enabled: false, workers: 4 } }
}

/// A partitioned, temporarily mutable view over one world's component columns.
///
/// Safety invariant: the scheduler creates one view per system in a batch and
/// guarantees their `writes` sets are pairwise disjoint. Reads of a column
/// written by another system in the same batch are excluded by
/// [`SystemAccess::conflicts_with`], so no two threads dereference the same
/// column mutably at once. The `UnsafeCell` exists solely to split one table
/// into independently borrowable columns; access is gated by `permitted`.
struct Shared<'a, T> { inner: UnsafeCell<&'a mut T> }
unsafe impl<'a, T> Sync for Shared<'a, T> {}

pub struct SystemView<'a> {
    columns: &'a Shared<'a, HashMap<TypeId, Box<dyn ComponentColumn>>>,
    resources: &'a Shared<'a, HashMap<TypeId, Box<dyn Any + Send + Sync>>>,
    tick: &'a Shared<'a, u64>,
    reads: HashSet<TypeId>,
    writes: HashSet<TypeId>,
}

unsafe impl<'a> Send for SystemView<'a> {}
unsafe impl<'a> Sync for SystemView<'a> {}

impl<'a> SystemView<'a> {
    fn permitted<T: 'static>(&self, write: bool) -> bool {
        let id = TypeId::of::<T>();
        if write { self.writes.contains(&id) } else { self.writes.contains(&id) || self.reads.contains(&id) }
    }

    fn bump(&self) -> u64 {
        unsafe {
            let tick = &mut **self.tick.inner.get();
            *tick = tick.wrapping_add(1);
            *tick
        }
    }

    pub fn get<T: 'static + Send + Sync>(&self, entity: Entity) -> Option<&T> {
        if !self.permitted::<T>(false) { return None; }
        let columns = unsafe { &*self.columns.inner.get() };
        columns.get(&TypeId::of::<T>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<T>>())
            .and_then(|set| set.get(entity))
    }

    pub fn get_mut<T: 'static + Send + Sync>(&self, entity: Entity) -> Option<&mut T> {
        if !self.permitted::<T>(true) { return None; }
        let tick = self.bump();
        let columns = unsafe { &mut *self.columns.inner.get() };
        columns.get_mut(&TypeId::of::<T>())
            .and_then(|column| column.as_any_mut().downcast_mut::<SparseSet<T>>())
            .and_then(|set| set.get_mut(entity, tick))
    }

    pub fn query<T: 'static + Send + Sync>(&self) -> Vec<(Entity, &T)> {
        if !self.permitted::<T>(false) { return Vec::new(); }
        let columns = unsafe { &*self.columns.inner.get() };
        columns.get(&TypeId::of::<T>())
            .and_then(|column| column.as_any().downcast_ref::<SparseSet<T>>())
            .map(|set| set.dense.iter().copied().zip(set.data.iter()).collect())
            .unwrap_or_default()
    }

    pub fn query2<A: 'static + Send + Sync, B: 'static + Send + Sync>(&self) -> Vec<(Entity, &A, &B)> {
        if !self.permitted::<A>(false) || !self.permitted::<B>(false) { return Vec::new(); }
        let columns = unsafe { &*self.columns.inner.get() };
        let a = columns.get(&TypeId::of::<A>()).and_then(|c| c.as_any().downcast_ref::<SparseSet<A>>());
        let b = columns.get(&TypeId::of::<B>()).and_then(|c| c.as_any().downcast_ref::<SparseSet<B>>());
        match (a, b) {
            (Some(a), Some(b)) => a.dense.iter().copied().zip(a.data.iter()).filter_map(|(entity, av)| {
                b.sparse.get(&entity).map(|&index| (entity, av, &b.data[index]))
            }).collect(),
            _ => Vec::new(),
        }
    }

    /// Read a global resource declared in this system's access set.
    pub fn resource<T: 'static + Send + Sync>(&self) -> Option<&T> {
        if !self.permitted::<T>(false) { return None; }
        let resources = unsafe { &*self.resources.inner.get() };
        resources.get(&TypeId::of::<T>())
            .and_then(|resource| resource.downcast_ref::<T>())
    }

    pub fn insert<T: 'static + Send + Sync>(&self, entity: Entity, component: T) -> Option<T> {
        if !self.permitted::<T>(true) { return None; }
        let tick = self.bump();
        let columns = unsafe { &mut *self.columns.inner.get() };
        let column = columns.entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(SparseSet::<T>::default()));
        column.as_any_mut().downcast_mut::<SparseSet<T>>().expect("component column type")
            .insert(entity, component, tick)
    }
}

/// One unit of engine behavior executed by a [`Schedule`].
pub trait System: Send {
    fn name(&self) -> &'static str;
    fn run(&mut self, world: &mut World, commands: &mut CommandBuffer);

    /// Component/resource access, or `None` when unknown (conservative).
    fn access(&self) -> Option<SystemAccess> { None }

    /// Parallel-capable implementation. The default runs serially; overrides
    /// must produce byte-identical world state to `run`.
    fn par_run(&mut self, world: &mut World, commands: &mut CommandBuffer, _workers: usize) {
        self.run(world, commands);
    }

    /// Whether `run_view` can execute this system concurrently with others.
    fn supports_view(&self) -> bool { false }

    /// Component-only execution against a disjoint view. Systems touching
    /// global resources keep `supports_view()` false and run serially.
    fn run_view(&mut self, _view: &mut SystemView, _commands: &mut CommandBuffer) {}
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

    /// Greedy independent batches derived from declared access.
    ///
    /// Systems with unknown access each get their own batch. Reporting the
    /// plan (rather than reordering execution) keeps frame order deterministic.
    pub fn plan(&self) -> Vec<Vec<&'static str>> {
        let accesses: Vec<Option<SystemAccess>> = self.systems.iter()
            .map(|system| system.access()).collect();
        let mut batches: Vec<Vec<&'static str>> = Vec::new();
        let mut claimed: Vec<bool> = vec![false; self.systems.len()];
        for index in 0..self.systems.len() {
            if claimed[index] { continue; }
            let mut batch = vec![self.systems[index].name()];
            claimed[index] = true;
            for other in index + 1..self.systems.len() {
                if claimed[other] { continue; }
                let compatible = match (&accesses[index], &accesses[other]) {
                    (Some(a), Some(b)) => !a.conflicts_with(b),
                    _ => false,
                };
                if compatible {
                    batch.push(self.systems[other].name());
                    claimed[other] = true;
                }
            }
            batches.push(batch);
        }
        batches
    }

    /// Independent batches as system indices (see [`Schedule::plan`]).
    pub fn plan_indices(&self) -> Vec<Vec<usize>> {
        let accesses: Vec<Option<SystemAccess>> = self.systems.iter()
            .map(|system| system.access()).collect();
        let mut batches = Vec::new();
        let mut claimed = vec![false; self.systems.len()];
        for index in 0..self.systems.len() {
            if claimed[index] { continue; }
            let mut batch = vec![index];
            claimed[index] = true;
            for other in index + 1..self.systems.len() {
                if claimed[other] { continue; }
                let compatible = match (&accesses[index], &accesses[other]) {
                    (Some(a), Some(b)) => !a.conflicts_with(b),
                    _ => false,
                };
                if compatible { batch.push(other); claimed[other] = true; }
            }
            batches.push(batch);
        }
        batches
    }

    /// Run every system, applying its deferred commands immediately afterwards.
    ///
    /// If a `Profiler` resource is installed and enabled, each system's wall
    /// time is recorded. Timing is observational and cannot affect simulation.
    /// A `ParallelConfig` resource switches independent systems to their
    /// chunk-parallel implementation; results are applied in stable order.
    pub fn run(&mut self, world: &mut World) {
        let profiling = world.resource::<crate::profiler::Profiler>()
            .map(|profiler| profiler.enabled).unwrap_or(false);
        let parallel = world.resource::<ParallelConfig>().copied().unwrap_or_default();
        for batch in self.plan_indices() {
            let concurrent = parallel.enabled && batch.len() > 1
                && batch.iter().all(|&index| self.systems[index].supports_view());
            if concurrent {
                self.run_batch_concurrent(world, &batch, profiling);
            } else {
                for index in batch {
                    let system = &mut self.systems[index];
                    let mut commands = CommandBuffer::new();
                    let start = std::time::Instant::now();
                    if parallel.enabled {
                        system.par_run(world, &mut commands, parallel.workers.max(1));
                    } else {
                        system.run(world, &mut commands);
                    }
                    let nanos = start.elapsed().as_nanos();
                    if profiling {
                        let name = system.name();
                        if let Some(profiler) = world.resource_mut::<crate::profiler::Profiler>() {
                            profiler.record(name, nanos);
                        }
                    }
                    commands.apply(world);
                }
            }
        }
    }

    /// Run a batch of disjoint systems simultaneously on separate views.
    fn run_batch_concurrent(&mut self, world: &mut World, batch: &[usize], profiling: bool) {
        let columns = Shared { inner: UnsafeCell::new(&mut world.components) };
        let resources = Shared { inner: UnsafeCell::new(&mut world.resources) };
        let tick = Shared { inner: UnsafeCell::new(&mut world.tick) };
        let mut buffers: Vec<CommandBuffer> = (0..batch.len()).map(|_| CommandBuffer::new()).collect();
        let accesses: Vec<SystemAccess> = batch.iter()
            .map(|&index| self.systems[index].access().expect("concurrent systems declare access"))
            .collect();
        let names: Vec<&'static str> = batch.iter()
            .map(|&index| self.systems[index].name()).collect();
        let all_systems = &mut self.systems;
        let mut systems: Vec<&mut Box<dyn System>> = Vec::new();
        for (index, system) in all_systems.iter_mut().enumerate() {
            if batch.contains(&index) { systems.push(system); }
        }
        let start = std::time::Instant::now();
        std::thread::scope(|scope| {
            for (((system, commands), access), name) in systems.into_iter()
                .zip(buffers.iter_mut()).zip(accesses).zip(names.iter())
            {
                let mut view = SystemView {
                    columns: &columns, resources: &resources, tick: &tick,
                    reads: access.reads.into_iter().collect(),
                    writes: access.writes.into_iter().collect(),
                };
                let _ = name;
                scope.spawn(move || system.run_view(&mut view, commands));
            }
        });
        let nanos = start.elapsed().as_nanos();
        if profiling {
            for name in names {
                if let Some(profiler) = world.resource_mut::<crate::profiler::Profiler>() {
                    profiler.record(name, nanos);
                }
            }
        }
        for commands in buffers { commands.apply(world); }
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

    fn access(&self) -> Option<SystemAccess> {
        Some(SystemAccess::known(
            vec![TypeId::of::<Velocity>(), TypeId::of::<SimulationStep>()],
            vec![TypeId::of::<Position>()],
        ))
    }

    fn supports_view(&self) -> bool { true }

    fn run_view(&mut self, view: &mut SystemView, _commands: &mut CommandBuffer) {
        let dt = view.resource::<SimulationStep>()
            .map(|step| step.0).unwrap_or(crate::replay::FIXED_STEP);
        let movers: Vec<(Entity, Vec3)> = view.query::<Velocity>()
            .into_iter().map(|(entity, velocity)| (entity, velocity.0)).collect();
        for (entity, velocity) in movers {
            if let Some(position) = view.get_mut::<Position>(entity) {
                position.0 = position.0 + velocity * dt;
            }
        }
    }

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

    /// Each entity's new position depends only on its own components, so the
    /// integration can be chunked across threads and written back in stable
    /// entity order — byte-identical to `run`.
    fn par_run(&mut self, world: &mut World, _commands: &mut CommandBuffer, workers: usize) {
        let dt = world.resource::<SimulationStep>()
            .map(|step| step.0).unwrap_or(crate::replay::FIXED_STEP);
        let mut work: Vec<(Entity, Vec3, Vec3)> = world.query2::<Position, Velocity>()
            .into_iter().map(|(entity, position, velocity)| (entity, position.0, velocity.0)).collect();
        if work.len() < 32 || workers <= 1 {
            self.run(world, _commands);
            return;
        }
        let chunk_size = (work.len() + workers - 1) / workers;
        std::thread::scope(|scope| {
            for chunk in work.chunks_mut(chunk_size) {
                scope.spawn(move || {
                    for (_, position, velocity) in chunk {
                        *position = *position + *velocity * dt;
                    }
                });
            }
        });
        for (entity, position, _) in work {
            if let Some(stored) = world.get_mut::<Position>(entity) { stored.0 = position; }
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

/// Inverse-transpose of the world linear matrix.
///
/// Using the world matrix directly skews normals under non-uniform scale; this
/// component is computed by `HierarchySystem` for shading and collision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldNormal(pub crate::math3d::Mat3);

/// Parent link; the entity's world transform is parent's world times local.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parent(pub Entity);

/// Child list maintained by games when building hierarchies.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Children(pub Vec<Entity>);

/// Cached hierarchy state used to recompute only dirty subtrees.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct HierarchyCache {
    pub last_tick: u64,
    pub recomputed: usize,
}

/// Computes world transforms for every entity with a local transform.
pub struct HierarchySystem;

impl System for HierarchySystem {
    fn name(&self) -> &'static str { "hierarchy" }

    fn access(&self) -> Option<SystemAccess> {
        Some(SystemAccess::known(
            vec![TypeId::of::<LocalTransform>(), TypeId::of::<Parent>()],
            vec![TypeId::of::<WorldTransform>(), TypeId::of::<WorldNormal>()],
        ))
    }

    fn supports_view(&self) -> bool { true }

    fn run_view(&mut self, view: &mut SystemView, _commands: &mut CommandBuffer) {
        let entries: Vec<(Entity, usize)> = view.query::<LocalTransform>()
            .into_iter()
            .map(|(entity, _)| {
                let mut depth = 0usize;
                let mut cursor = entity;
                while let Some(parent) = view.get::<Parent>(cursor) {
                    if parent.0 == cursor || depth > 64 { break; }
                    cursor = parent.0;
                    depth += 1;
                }
                (entity, depth)
            })
            .collect();
        let mut ordered = entries;
        ordered.sort_by_key(|(_, depth)| *depth);
        for (entity, _) in ordered {
            let Some(local) = view.get::<LocalTransform>(entity).map(|value| value.matrix()) else { continue; };
            let world_matrix = match view.get::<Parent>(entity) {
                Some(parent) => view.get::<WorldTransform>(parent.0)
                    .map(|value| value.0 * local).unwrap_or(local),
                None => local,
            };
            view.insert(entity, WorldTransform(world_matrix));
            if let Some(normal) = world_matrix.linear_part().normal_matrix() {
                view.insert(entity, WorldNormal(normal));
            }
        }
    }

    fn run(&mut self, world: &mut World, _commands: &mut CommandBuffer) {
        let tick = world.change_tick();
        let last_tick = world.resource::<HierarchyCache>().map(|cache| cache.last_tick).unwrap_or(0);
        let mut dirty: Vec<Entity> = world.inserted_since::<LocalTransform>(last_tick);
        dirty.extend(world.modified_since::<LocalTransform>(last_tick));
        dirty.extend(world.inserted_since::<Parent>(last_tick));
        dirty.extend(world.modified_since::<Parent>(last_tick));
        dirty.sort_unstable();
        dirty.dedup();

        // A changed parent forces every descendant to recompute.
        let all: Vec<(Entity, Option<Entity>)> = world.query::<LocalTransform>()
            .into_iter()
            .map(|(entity, _)| (entity, world.get::<Parent>(entity).map(|parent| parent.0)))
            .collect();
        let mut selected: std::collections::HashSet<Entity> = dirty.into_iter().collect();
        let mut grew = true;
        while grew {
            grew = false;
            for (entity, parent) in &all {
                if let Some(parent) = parent {
                    if selected.contains(parent) && selected.insert(*entity) { grew = true; }
                }
            }
        }

        let mut entries: Vec<(Entity, usize)> = all.iter()
            .filter(|(entity, _)| selected.contains(entity))
            .map(|(entity, _)| {
                let mut depth = 0usize;
                let mut cursor = *entity;
                while let Some(parent) = world.get::<Parent>(cursor) {
                    if parent.0 == cursor || depth > 64 { break; }
                    cursor = parent.0;
                    depth += 1;
                }
                (*entity, depth)
            })
            .collect();
        entries.sort_by_key(|(_, depth)| *depth);
        let recomputed = entries.len();
        for (entity, _) in entries {
            let Some(local) = world.get::<LocalTransform>(entity).map(|value| value.matrix()) else { continue; };
            let world_matrix = match world.get::<Parent>(entity) {
                Some(parent) => world.get::<WorldTransform>(parent.0).map(|value| value.0 * local).unwrap_or(local),
                None => local,
            };
            world.insert(entity, WorldTransform(world_matrix));
            if let Some(normal) = world_matrix.linear_part().normal_matrix() {
                world.insert(entity, WorldNormal(normal));
            }
        }
        world.insert_resource(HierarchyCache { last_tick: tick, recomputed });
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

    fn access(&self) -> Option<SystemAccess> {
        Some(SystemAccess::known(
            vec![TypeId::of::<WorldTransform>(), TypeId::of::<Renderable>()],
            vec![TypeId::of::<RenderQueue>()],
        ))
    }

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
    fn access_declarations_detect_conflicts() {
        use std::any::TypeId;
        let reads_a = SystemAccess::known(vec![TypeId::of::<Position>()], vec![]);
        let writes_a = SystemAccess::known(vec![], vec![TypeId::of::<Position>()]);
        let unrelated = SystemAccess::known(vec![TypeId::of::<Velocity>()], vec![]);
        assert!(reads_a.conflicts_with(&writes_a));
        assert!(writes_a.conflicts_with(&reads_a));
        assert!(!reads_a.conflicts_with(&unrelated));
        assert!(reads_a.conflicts_with(&SystemAccess {
            reads: vec![], writes: vec![], unknown: true,
        }));

        struct PositionWriter;
        impl System for PositionWriter {
            fn name(&self) -> &'static str { "writer" }
            fn access(&self) -> Option<SystemAccess> {
                Some(SystemAccess::known(vec![], vec![TypeId::of::<Position>()]))
            }
            fn run(&mut self, _world: &mut World, _commands: &mut CommandBuffer) {}
        }
        let mut schedule = Schedule::new();
        schedule.add(MovementSystem);
        schedule.add(PositionWriter);
        assert_eq!(schedule.plan().len(), 2, "both write Position, so they cannot share a batch");

        let mut independent = Schedule::new();
        independent.add(MovementSystem);
        independent.add(HierarchySystem);
        assert_eq!(independent.plan(), vec![vec!["movement", "hierarchy"]]);
    }

    #[test]
    fn parallel_integration_matches_serial_state() {
        let build = || -> World {
            let mut world = World::new();
            for index in 0..64 {
                let entity = world.spawn_with(Position(Vec3::new(index as f64, 0.0, 0.0)));
                world.insert(entity, Velocity(Vec3::new(1.0, index as f64 * 0.01, 0.0)));
            }
            world.insert_resource(SimulationStep(1.0 / 60.0));
            world
        };
        let signature = |world: &World| -> Vec<(f64, f64)> {
            world.query::<Position>().iter()
                .map(|(_, position)| (position.0.x, position.0.y)).collect()
        };

        let mut serial = build();
        let mut serial_schedule = Schedule::new();
        serial_schedule.add(MovementSystem);
        serial_schedule.run(&mut serial);

        let mut parallel = build();
        parallel.insert_resource(ParallelConfig { enabled: true, workers: 4 });
        let mut parallel_schedule = Schedule::new();
        parallel_schedule.add(MovementSystem);
        parallel_schedule.run(&mut parallel);

        assert_eq!(signature(&serial), signature(&parallel),
                   "chunk-parallel integration must be byte-identical to serial");
        assert_eq!(parallel_schedule.plan(), vec![vec!["movement"]]);
    }

    #[test]
    fn sparse_set_swap_removal_keeps_storage_compact() {
        let mut world = World::new();
        let a = world.spawn_with(Position(Vec3::new(1.0, 0.0, 0.0)));
        let b = world.spawn_with(Position(Vec3::new(2.0, 0.0, 0.0)));
        let c = world.spawn_with(Position(Vec3::new(3.0, 0.0, 0.0)));
        assert_eq!(world.remove::<Position>(b), Some(Position(Vec3::new(2.0, 0.0, 0.0))));
        let positions: Vec<f64> = world.query::<Position>().iter()
            .map(|(_, value)| value.0.x).collect();
        assert_eq!(positions, vec![1.0, 3.0], "swap-remove must keep dense order compact");
        assert_eq!(world.get::<Position>(a).unwrap().0.x, 1.0);
        assert_eq!(world.get::<Position>(c).unwrap().0.x, 3.0);
        assert!(!world.has::<Position>(b));
    }

    #[test]
    fn concurrent_batches_match_serial_execution() {
        let build = |concurrent: bool| -> (World, Schedule) {
            let mut world = World::new();
            let root = world.spawn_with(LocalTransform::at(Vec3::new(1.0, 0.0, 0.0)));
            for index in 0..48 {
                let entity = world.spawn_with(LocalTransform::at(Vec3::new(index as f64, 2.0, 0.0)));
                world.insert(entity, Parent(root));
                world.insert(entity, Position(Vec3::ZERO));
                world.insert(entity, Velocity(Vec3::new(1.0, index as f64 * 0.01, 0.0)));
            }
            world.insert_resource(SimulationStep(1.0 / 60.0));
            world.insert_resource(ParallelConfig { enabled: concurrent, workers: 4 });
            let mut schedule = Schedule::new();
            schedule.add(HierarchySystem);
            schedule.add(MovementSystem);
            (world, schedule)
        };
        let signature = |world: &World| -> Vec<(f64, f64, f64)> {
            world.query::<Position>().iter()
                .map(|(_, position)| (position.0.x, position.0.y, position.0.z)).collect()
        };

        let (mut serial, mut serial_schedule) = build(false);
        serial_schedule.run(&mut serial);
        let (mut concurrent, mut concurrent_schedule) = build(true);
        let shared = concurrent_schedule.plan_indices().into_iter()
            .find(|batch| batch.len() > 1).expect("an independent batch must exist");
        assert!(shared.iter().all(|&index| concurrent_schedule.systems[index].supports_view()),
                "the shared batch must actually run concurrently");
        concurrent_schedule.run(&mut concurrent);

        assert_eq!(signature(&serial), signature(&concurrent),
                   "concurrent multi-system scheduling must be byte-identical to serial");
        assert_eq!(
            serial.query::<WorldTransform>().len(),
            concurrent.query::<WorldTransform>().len(),
        );
    }

    #[test]
    fn hierarchy_computes_normals_under_nonuniform_scale() {
        let mut world = World::new();
        let entity = world.spawn_with(LocalTransform {
            position: Vec3::ZERO,
            rotation: crate::math3d::Quat::IDENTITY,
            scale: Vec3::new(2.0, 0.5, 1.0),
        });
        let mut schedule = Schedule::new();
        schedule.add(HierarchySystem);
        schedule.run(&mut world);

        let normal = world.get::<WorldNormal>(entity).unwrap().0;
        let transformed = normal.transform_direction(Vec3::new(1.0, 1.0, 1.0));
        assert!((transformed.x - 0.5).abs() < 1e-9, "{:?}", transformed);
        assert!((transformed.y - 2.0).abs() < 1e-9, "{:?}", transformed);
        assert!((transformed.z - 1.0).abs() < 1e-9, "{:?}", transformed);

        let direct = world.get::<WorldTransform>(entity).unwrap().0
            .linear_part().transform_direction(Vec3::new(1.0, 1.0, 1.0));
        assert_ne!(transformed, direct, "the normal matrix must differ from the world matrix");
    }

    #[test]
    fn hierarchy_recomputes_only_dirty_subtrees() {
        let mut world = World::new();
        let root = world.spawn_with(LocalTransform::at(Vec3::ZERO));
        let child = world.spawn_with(LocalTransform::at(Vec3::UP));
        world.insert(child, Parent(root));
        let mut schedule = Schedule::new();
        schedule.add(HierarchySystem);

        schedule.run(&mut world);
        assert_eq!(world.resource::<HierarchyCache>().unwrap().recomputed, 2);
        schedule.run(&mut world);
        assert_eq!(world.resource::<HierarchyCache>().unwrap().recomputed, 0,
                   "an unchanged frame must recompute nothing");

        world.get_mut::<LocalTransform>(root).unwrap().position = Vec3::RIGHT;
        schedule.run(&mut world);
        assert_eq!(world.resource::<HierarchyCache>().unwrap().recomputed, 2,
                   "moving a parent must refresh it and its descendant");
        let point = world.get::<WorldTransform>(child).unwrap().0
            .transform_point(Vec3::ZERO).unwrap();
        assert!((point.x - 1.0).abs() < 1e-9 && (point.y - 1.0).abs() < 1e-9);
    }

    #[test]
    fn ternary_queries_and_change_detection() {
        let mut world = World::new();
        let entity = world.spawn_with(Position(Vec3::ZERO));
        world.insert(entity, Velocity(Vec3::RIGHT));
        world.insert(entity, LocalTransform::at(Vec3::UP));
        assert_eq!(world.query3::<Position, Velocity, LocalTransform>().len(), 1);
        assert_eq!(world.query3::<Position, Velocity, RenderQueue>().len(), 0);

        let tick = world.change_tick();
        assert!(!world.modified_since::<Position>(tick).contains(&entity));
        world.get_mut::<Position>(entity).unwrap().0 = Vec3::RIGHT;
        assert!(world.modified_since::<Position>(tick).contains(&entity));
        assert!(!world.inserted_since::<Position>(tick).contains(&entity),
                "a mutation is not an insertion");

        let later = world.change_tick();
        let other = world.spawn_with(Velocity(Vec3::UP));
        assert!(world.inserted_since::<Velocity>(later).contains(&other));
        assert!(!world.inserted_since::<Velocity>(later).contains(&entity));
        assert_eq!(world.ticks::<Velocity>().len(), 2);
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
