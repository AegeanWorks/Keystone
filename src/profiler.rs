//! Opt-in per-system frame profiler.
//!
//! Timing is observational: it never feeds simulation, so enabling the
//! profiler cannot change a replay hash. Install it as a world resource and
//! `Schedule::run` records one entry per system per frame.

use serde_json::{json, Value};

/// Accumulated timing for one system.
#[derive(Debug, Clone, Copy)]
pub struct ProfileEntry {
    pub name: &'static str,
    pub calls: u64,
    pub total_ns: u128,
    pub max_ns: u128,
}

impl ProfileEntry {
    pub fn average_ns(&self) -> f64 {
        if self.calls == 0 { 0.0 } else { self.total_ns as f64 / self.calls as f64 }
    }
}

/// World resource collecting system timings. Disabled by default.
#[derive(Debug, Clone)]
pub struct Profiler {
    pub enabled: bool,
    entries: Vec<ProfileEntry>,
    frames: u64,
}

impl Default for Profiler {
    fn default() -> Self { Self { enabled: false, entries: Vec::new(), frames: 0 } }
}

impl Profiler {
    pub fn new() -> Self { Self::default() }
    pub fn enabled() -> Self { Self { enabled: true, ..Self::default() } }

    pub fn record(&mut self, name: &'static str, nanos: u128) {
        self.frames += 1;
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.name == name) {
            entry.calls += 1;
            entry.total_ns += nanos;
            entry.max_ns = entry.max_ns.max(nanos);
        } else {
            self.entries.push(ProfileEntry { name, calls: 1, total_ns: nanos, max_ns: nanos });
        }
    }

    pub fn entries(&self) -> &[ProfileEntry] { &self.entries }
    pub fn frames(&self) -> u64 { self.frames }

    pub fn report(&self) -> Value {
        let systems: Vec<Value> = self.entries.iter().map(|entry| json!({
            "name": entry.name,
            "calls": entry.calls,
            "total_ns": entry.total_ns,
            "average_ns": entry.average_ns(),
            "max_ns": entry.max_ns,
        })).collect();
        json!({"schema": 1, "frames": self.frames, "systems": systems})
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.frames = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_aggregates_timings() {
        let mut profiler = Profiler::enabled();
        profiler.record("movement", 100);
        profiler.record("movement", 300);
        profiler.record("render", 50);
        assert_eq!(profiler.frames(), 3);
        assert_eq!(profiler.entries().len(), 2);
        let movement = profiler.entries().iter().find(|e| e.name == "movement").unwrap();
        assert_eq!(movement.calls, 2);
        assert_eq!(movement.total_ns, 400);
        assert_eq!(movement.max_ns, 300);
        assert_eq!(movement.average_ns(), 200.0);
        assert_eq!(profiler.report()["systems"].as_array().unwrap().len(), 2);
        profiler.clear();
        assert!(profiler.entries().is_empty());
    }

    #[test]
    fn schedule_records_system_timings() {
        use crate::ecs::{MovementSystem, Schedule, World};

        let mut world = World::new();
        world.insert_resource(Profiler::enabled());
        let mut schedule = Schedule::new();
        schedule.add(MovementSystem);
        schedule.run(&mut world);

        let profiler = world.resource::<Profiler>().unwrap();
        assert_eq!(profiler.frames(), 1);
        assert_eq!(profiler.entries().len(), 1);
        assert_eq!(profiler.entries()[0].name, "movement");
        assert_eq!(profiler.entries()[0].calls, 1);
    }

    #[test]
    fn disabled_by_default() {
        assert!(!Profiler::default().enabled);
        assert!(Profiler::new().report()["systems"].as_array().unwrap().is_empty());
    }
}
