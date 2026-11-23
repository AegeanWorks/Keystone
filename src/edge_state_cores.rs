//! Pure cores for stateful edge modules: shake decay, trigger-set diffing and
//! nav-agent goal transitions. No clocks, no bodies, no scene access.

pub mod shake {
    /// Deterministic linear trauma decay; a non-finite dt is a typed rejection.
    pub fn decay(trauma: f64, dt: f64, decay: f64) -> Result<f64, String> {
        if !dt.is_finite() || !trauma.is_finite() || !decay.is_finite() {
            return Err("shake dt, trauma and decay must be finite".to_string());
        }
        Ok((trauma - decay * dt).max(0.0))
    }
}

pub mod triggers {
    use std::collections::BTreeSet;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Diff {
        pub entered: Vec<String>,
        pub exited: Vec<String>,
        pub still: Vec<String>,
    }

    /// Compare previously active ids with the current touching ids.
    pub fn diff(active: &BTreeSet<String>, current: &[String]) -> Diff {
        let now: BTreeSet<String> = current.iter().cloned().collect();
        let entered = now.difference(active).cloned().collect();
        let exited = active.difference(&now).cloned().collect();
        let still = active.intersection(&now).cloned().collect();
        Diff { entered, exited, still }
    }
}

pub mod nav_agent {
    /// Goal state after planning or reaching the destination.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct GoalState {
        pub goal: Option<(i64, i64)>,
        pub found: bool,
    }

    /// Pure transition: a failed plan clears the goal; reaching it also clears
    /// it while preserving the last successful plan flag.
    pub fn goal_transition(current: Option<(i64, i64)>, planned: Option<(i64, i64)>,
                           finished: bool) -> GoalState {
        if planned.is_none() {
            return GoalState { goal: None, found: false };
        }
        if finished {
            return GoalState { goal: None, found: true };
        }
        GoalState { goal: planned.or(current), found: true }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn cores_are_total() {
        let _ = shake::decay(1.0, 0.0, 1.0);
        let _ = triggers::diff(&BTreeSet::new(), &[]);
        let _ = nav_agent::goal_transition(None, None, false);
    }
}
