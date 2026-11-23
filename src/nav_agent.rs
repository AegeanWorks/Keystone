//! A reusable agent that walks a nav route with collision and avoidance.
//! Port of `keystone.nav_agent`.

use crate::character::{CharacterBody, CharacterController};
use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::navigation::{navigation_report, grid_path_points, Cell, PathFollower};
use crate::pathfinding::{find_path, smooth_path, NavGrid};
use crate::physics::AABB;
use crate::steering::{steer, Agent};
use serde_json::{json, Value};

/// One character that walks a `NavGrid` route with a controller.
pub struct NavAgent {
    pub grid: NavGrid,
    pub controller: CharacterController,
    pub body: CharacterBody,
    pub cell_size: f64,
    pub origin: Vec3,
    pub height: f64,
    pub speed: f64,
    pub arrive_radius: f64,
    pub diagonal: bool,
    pub smooth: bool,
    pub separation_weight: f64,
    pub follower: PathFollower,
    pub goal: Option<Cell>,
    pub last_plan_found: bool,
}

impl NavAgent {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        grid: NavGrid, controller: CharacterController, body: CharacterBody,
        cell_size: f64, origin: Option<Vec3>, height: Option<f64>, speed: f64,
        arrive_radius: f64, diagonal: bool, smooth: bool, separation_weight: f64,
    ) -> Result<Self> {
        if !cell_size.is_finite() || cell_size <= 0.0 { return Err(KeystoneError::invalid("nav agent cell size must be positive")); }
        let start = origin.unwrap_or(Vec3::ZERO);
        start.require_finite("nav agent origin")?;
        let level = height.unwrap_or(body.position.y);
        if !level.is_finite() { return Err(KeystoneError::invalid("nav agent height must be finite")); }
        if !speed.is_finite() || speed <= 0.0 { return Err(KeystoneError::invalid("nav agent speed must be positive")); }
        if !arrive_radius.is_finite() || arrive_radius <= 0.0 { return Err(KeystoneError::invalid("nav agent arrive radius must be positive")); }
        if !separation_weight.is_finite() || separation_weight < 0.0 {
            return Err(KeystoneError::invalid("nav agent separation weight must be non-negative"));
        }
        Ok(Self {
            grid, controller, body, cell_size, origin: start, height: level,
            speed, arrive_radius, diagonal, smooth, separation_weight,
            follower: PathFollower::new(Vec::new(), speed, arrive_radius)?,
            goal: None, last_plan_found: false,
        })
    }

    pub fn with_defaults(grid: NavGrid, body: CharacterBody) -> Result<Self> {
        Self::new(
            grid, CharacterController::default(), body, 1.0, None, None,
            3.0, 0.12, true, true, 1.5,
        )
    }

    pub fn position(&self) -> Vec3 { self.body.position }
    pub fn done(&self) -> bool { self.goal.is_none() || self.follower.done() }

    pub fn current_cell(&self) -> Result<Cell> {
        let x = ((self.body.position.x - self.origin.x) / self.cell_size).floor() as i64;
        let z = ((self.body.position.z - self.origin.z) / self.cell_size).floor() as i64;
        let cell = (x, z);
        if !self.grid.in_bounds(cell) {
            return Err(KeystoneError::invalid(format!("agent position is outside the nav grid (cell {cell:?})")));
        }
        if !self.grid.is_open(cell) {
            return Err(KeystoneError::invalid(format!("agent start cell {cell:?} is blocked")));
        }
        Ok(cell)
    }

    /// Plan to `goal`; return `false` and clear the route when unreachable.
    pub fn set_goal(&mut self, goal: Cell) -> Result<bool> {
        if !self.grid.in_bounds(goal) { return Err(KeystoneError::invalid(format!("nav agent goal {goal:?} is outside the grid"))); }
        if !self.grid.is_open(goal) { return Err(KeystoneError::invalid(format!("nav agent goal {goal:?} is blocked"))); }
        let start = self.current_cell()?;
        let result = find_path(&self.grid, start, goal, self.diagonal)?;
        if !result.found() {
            let state = crate::edge_state_cores::nav_agent::goal_transition(self.goal, None, false);
            self.goal = state.goal;
            self.last_plan_found = state.found;
            self.follower = PathFollower::new(Vec::new(), self.speed, self.arrive_radius)?;
            return Ok(false);
        }
        let cells = if self.smooth { smooth_path(&self.grid, &result.path)? } else { result.path };
        let points = grid_path_points(&cells, self.cell_size, Some(self.origin), self.height)?;
        self.follower = PathFollower::new(points, self.speed, self.arrive_radius)?;
        self.goal = Some(goal);
        self.last_plan_found = true;
        Ok(true)
    }

    pub fn replan(&mut self) -> Result<bool> {
        match self.goal { Some(goal) => self.set_goal(goal), None => Ok(false) }
    }

    /// Advance the body one step and return a JSON-safe progress report.
    pub fn step(
        &mut self, dt: f64, obstacles: &[AABB], neighbours: &[&NavAgent],
    ) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 { return Err(KeystoneError::invalid("nav agent dt must be positive")); }
        let (mut wish, finished) = self.follower.advance(self.body.position)?;
        if finished {
            let state = crate::edge_state_cores::nav_agent::goal_transition(
                self.goal, self.goal, true);
            self.goal = state.goal;
            self.last_plan_found = state.found;
            return self.report();
        }
        if self.separation_weight > 0.0 {
            let others: Vec<Agent> = neighbours.iter().filter(|other| !std::ptr::eq(**other, self))
                .map(|other| Agent::new(
                    other.body.position, Vec3::ZERO,
                    other.body.half_extents.x.max(other.body.half_extents.z),
                    other.speed,
                ))
                .collect::<Result<Vec<_>>>()?;
            if !others.is_empty() {
                let own = Agent::new(
                    self.body.position, Vec3::ZERO,
                    self.body.half_extents.x.max(self.body.half_extents.z), self.speed,
                )?;
                wish = steer(&own, wish, &others, self.separation_weight, 0.0)?;
            }
        }
        self.body = self.controller.step(&self.body, wish, dt, obstacles, None)?;
        if self.follower.done() { self.goal = None; }
        self.report()
    }

    pub fn report(&self) -> Result<Value> {
        let following = navigation_report(&self.follower, self.body.position)?;
        let r = |value: f64| (value * 1e6).round() / 1e6;
        Ok(json!({
            "schema": 1,
            "done": self.done(),
            "goal": self.goal.map(|(x, y)| json!([x, y])).unwrap_or(Value::Null),
            "plan_found": self.last_plan_found,
            "position": [
                r(self.body.position.x), r(self.body.position.y), r(self.body.position.z),
            ],
            "velocity": [
                r(self.body.velocity.x), r(self.body.velocity.y), r(self.body.velocity.z),
            ],
            "on_ground": self.body.on_ground,
            "waypoint": following["waypoint"],
            "waypoints": following["waypoints"],
            "remaining_distance": following["remaining_distance"],
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn agent_plans_and_walks_a_route() {
        let grid = NavGrid::empty(10, 10).unwrap();
        let body = CharacterBody::new(Vec3::new(0.5, 0.0, 0.5), Vec3::new(0.35, 0.9, 0.35), Vec3::ZERO, false).unwrap();
        let mut agent = NavAgent::with_defaults(grid, body).unwrap();
        assert!(agent.set_goal((5, 0)).unwrap());
        assert_eq!(agent.current_cell().unwrap(), (0, 0));
        let report = agent.step(0.1, &[], &[]).unwrap();
        assert_eq!(report["schema"], 1);
        assert!(agent.body.position.x > 0.5);
        assert!(agent.replan().unwrap());
    }

    #[test]
    fn blocked_and_out_of_range_goals() {
        let blocked: HashSet<Cell> = [(1, 0)].into_iter().collect();
        let grid = NavGrid::new(10, 10, blocked).unwrap();
        let body = CharacterBody::new(Vec3::new(0.5, 0.0, 0.5), Vec3::new(0.35, 0.9, 0.35), Vec3::ZERO, false).unwrap();
        let mut agent = NavAgent::with_defaults(grid, body).unwrap();
        assert!(agent.set_goal((20, 0)).is_err());
        assert!(agent.set_goal((1, 0)).is_err());
        assert!(!agent.replan().unwrap());
        assert!(agent.step(0.0, &[], &[]).is_err());
    }
}
