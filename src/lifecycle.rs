//! Deterministic start/update/stop lifecycle for scene components.
//! Port of `keystone.lifecycle` (hooks are Rust trait objects, not Python methods).

use crate::error::{KeystoneError, Result};
use crate::scene::Scene;
use serde_json::{json, Value};

pub const LIFECYCLE_HOOKS: &[&str] = &["start", "update", "stop"];

/// Arguments passed to one component lifecycle hook.
pub struct LifecycleContext {
    pub node_id: String,
    pub dt: f64,
    pub frame: usize,
}

/// A component that opts into the lifecycle.
pub trait LifecycleComponent {
    fn hooks(&self) -> &'static [&'static str] { &[] }
    fn start(&mut self, _context: &LifecycleContext) {}
    fn update(&mut self, _context: &LifecycleContext) {}
    fn stop(&mut self, _context: &LifecycleContext) {}
}

/// Run deterministic component lifecycle hooks for one scene.
pub struct ComponentRuntime {
    frame: usize,
    running: bool,
    started: Vec<usize>,
    components: Vec<(String, Box<dyn LifecycleComponent>)>,
}

impl ComponentRuntime {
    pub fn new(_scene: &Scene) -> Self {
        Self { frame: 0, running: false, started: Vec::new(), components: Vec::new() }
    }

    pub fn register(
        &mut self, node_id: impl Into<String>, component: Box<dyn LifecycleComponent>,
    ) {
        self.components.push((node_id.into(), component));
    }

    fn context(&self, index: usize, dt: f64) -> LifecycleContext {
        LifecycleContext { node_id: self.components[index].0.clone(), dt, frame: self.frame }
    }

    fn core_state(&self) -> crate::runtime_lifecycle::ComponentState {
        crate::runtime_lifecycle::ComponentState {
            running: self.running, frame: self.frame, started: self.started.clone(),
        }
    }

    fn hook_bearers(&self) -> Vec<usize> {
        (0..self.components.len()).filter(|i| !self.components[*i].1.hooks().is_empty()).collect()
    }

    /// Start every hook-bearing component once and return the count.
    pub fn start(&mut self) -> Result<usize> {
        use crate::runtime_lifecycle::component;
        let plan = component::start(&self.core_state(), &self.hook_bearers())
            .map_err(KeystoneError::invalid)?;
        let indexes = plan.started.clone();
        self.apply_component(plan);
        for index in indexes {
            if self.components[index].1.hooks().contains(&"start") {
                let context = self.context(index, 0.0);
                self.components[index].1.start(&context);
            }
        }
        Ok(self.started.len())
    }

    /// Advance one fixed tick and return the number of update hooks run.
    pub fn update(&mut self, dt: f64) -> Result<usize> {
        use crate::runtime_lifecycle::component;
        let bearers = self.hook_bearers();
        let updaters: Vec<usize> = (0..self.components.len())
            .filter(|i| self.components[*i].1.hooks().contains(&"update")).collect();
        let plan = component::update(&self.core_state(), dt, &bearers, &updaters)
            .map_err(KeystoneError::invalid)?;
        self.apply_component(plan.state.clone());
        for index in updaters {
            let context = self.context(index, dt);
            self.components[index].1.update(&context);
        }
        Ok(plan.update_count)
    }

    /// Stop started components in reverse order and return the count.
    pub fn stop(&mut self) -> Result<usize> {
        use crate::runtime_lifecycle::component;
        let stoppers: Vec<usize> = self.started.iter().rev().copied()
            .filter(|i| self.components[*i].1.hooks().contains(&"stop")).collect();
        let plan = component::stop(&self.core_state(), &stoppers)
            .map_err(KeystoneError::invalid)?;
        self.apply_component(plan.state);
        for index in stoppers {
            let context = self.context(index, 0.0);
            self.components[index].1.stop(&context);
        }
        Ok(plan.stop_count)
    }

    fn apply_component(&mut self, state: crate::runtime_lifecycle::ComponentState) {
        self.running = state.running;
        self.frame = state.frame;
        self.started = state.started;
    }

    pub fn describe(&self) -> Value {
        let mut hooks = Vec::new();
        for index in &self.started {
            for hook in self.components[*index].1.hooks() {
                if !hooks.contains(hook) { hooks.push(*hook); }
            }
        }
        let ordered: Vec<&str> = LIFECYCLE_HOOKS.iter().copied().filter(|hook| hooks.contains(hook)).collect();
        json!({
            "active": self.running,
            "frame": self.frame,
            "started": self.started.len(),
            "hooks": ordered,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Counter {
        log: Arc<Mutex<Vec<String>>>,
    }
    impl LifecycleComponent for Counter {
        fn hooks(&self) -> &'static [&'static str] { &["start", "update", "stop"] }
        fn start(&mut self, _: &LifecycleContext) { self.log.lock().unwrap().push("start".to_string()); }
        fn update(&mut self, _: &LifecycleContext) { self.log.lock().unwrap().push("update".to_string()); }
        fn stop(&mut self, _: &LifecycleContext) { self.log.lock().unwrap().push("stop".to_string()); }
    }

    #[test]
    fn start_update_stop_order() {
        let scene = Scene::default();
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut runtime = ComponentRuntime::new(&scene);
        runtime.register("a", Box::new(Counter { log: log.clone() }));
        runtime.register("b", Box::new(Counter { log: log.clone() }));
        assert_eq!(runtime.start().unwrap(), 2);
        assert_eq!(runtime.update(1.0 / 60.0).unwrap(), 2);
        assert_eq!(runtime.stop().unwrap(), 2);
        let entries = log.lock().unwrap();
        assert_eq!(&entries[0..4], &["start", "start", "update", "update"]);
        assert_eq!(&entries[entries.len() - 2..], &["stop", "stop"]);
    }

    #[test]
    fn guards_invalid_states() {
        let scene = Scene::default();
        let mut runtime = ComponentRuntime::new(&scene);
        assert!(runtime.update(0.0).is_err());
        assert!(runtime.stop().is_err());
        assert_eq!(runtime.describe()["active"], false);
    }
}
