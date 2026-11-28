//! Waypoint following that turns a path route into movement.
//! Port of `keystone.navigation`.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

pub type Cell = (i64, i64);

/// Follow a world-space waypoint route with a fixed speed.
#[derive(Debug, Clone, PartialEq)]
pub struct PathFollower {
    pub path: Vec<Vec3>,
    pub speed: f64,
    pub arrive_radius: f64,
    pub index: usize,
}

impl Default for PathFollower {
    fn default() -> Self {
        Self { path: Vec::new(), speed: 3.0, arrive_radius: 0.12, index: 0 }
    }
}

impl PathFollower {
    pub fn new(path: Vec<Vec3>, speed: f64, arrive_radius: f64) -> Result<Self> {
        for point in &path { point.require_finite("waypoint")?; }
        if !speed.is_finite() || speed <= 0.0 { return Err(KeystoneError::invalid("follower speed must be positive")); }
        if !arrive_radius.is_finite() || arrive_radius <= 0.0 { return Err(KeystoneError::invalid("follower arrive radius must be positive")); }
        if index_out_of_range(path.len(), 0) { return Err(KeystoneError::invalid("follower index must point inside the path")); }
        Ok(Self { path, speed, arrive_radius, index: 0 })
    }

    pub fn with_index(path: Vec<Vec3>, speed: f64, arrive_radius: f64, index: usize) -> Result<Self> {
        if index > path.len() { return Err(KeystoneError::invalid("follower index must point inside the path")); }
        let mut follower = Self::new(path, speed, arrive_radius)?;
        follower.index = index;
        Ok(follower)
    }

    pub fn done(&self) -> bool { self.index >= self.path.len() }
    pub fn target(&self) -> Option<Vec3> {
        if self.done() { None } else { Some(self.path[self.index]) }
    }

    /// Wish velocity toward the next waypoint and the done flag. The pure core
    /// decides the cursor and wish; this shell only stores the new cursor.
    pub fn advance(&mut self, position: Vec3) -> Result<(Vec3, bool)> {
        let decision = crate::navigation_core::advance(
            self.index, &self.path, self.speed, self.arrive_radius, position,
        ).map_err(KeystoneError::invalid)?;
        self.index = decision.index;
        Ok((decision.wish, decision.done))
    }

    /// Straight-line distance from `position` through the route ahead.
    pub fn remaining_distance(&self, position: Vec3) -> Result<f64> {
        crate::navigation_core::remaining_distance(self.index, &self.path, position)
            .map_err(KeystoneError::invalid)
    }
}

fn index_out_of_range(length: usize, index: usize) -> bool { index > length }

/// Route across a polygon navmesh and return world-space waypoints.
pub fn navmesh_route(
    mesh: &crate::navmesh::NavMesh, start: Vec3, goal: Vec3,
) -> Result<Vec<Vec3>> {
    Ok(mesh.find_path(start, goal)?.points)
}

/// Build an existing `PathFollower` directly from a navmesh route.
pub fn navmesh_path_follower(
    mesh: &crate::navmesh::NavMesh, start: Vec3, goal: Vec3,
    speed: f64, arrive_radius: f64,
) -> Result<PathFollower> {
    PathFollower::new(navmesh_route(mesh, start, goal)?, speed, arrive_radius)
}

/// Convert grid cells to world-space cell centres on a horizontal plane.
pub fn grid_path_points(
    cells: &[Cell], cell_size: f64, origin: Option<Vec3>, height: f64,
) -> Result<Vec<Vec3>> {
    if !cell_size.is_finite() || cell_size <= 0.0 { return Err(KeystoneError::invalid("cell size must be positive")); }
    let start = origin.unwrap_or(Vec3::ZERO);
    start.require_finite("grid origin")?;
    if !height.is_finite() { return Err(KeystoneError::invalid("route height must be finite")); }
    let mut points = Vec::with_capacity(cells.len());
    for (x, z) in cells {
        points.push(Vec3::new(
            start.x + (*x as f64 + 0.5) * cell_size,
            start.y + height,
            start.z + (*z as f64 + 0.5) * cell_size,
        ));
    }
    Ok(points)
}

/// A JSON-safe follower state for frame or agent reports.
pub fn navigation_report(follower: &PathFollower, position: Vec3) -> Result<Value> {
    position.require_finite("follower position")?;
    let target = follower.target();
    Ok(json!({
        "schema": 1,
        "done": follower.done(),
        "waypoint": follower.index,
        "waypoints": follower.path.len(),
        "target": target.map(|t| json!(t.as_array())).unwrap_or(Value::Null),
        "remaining_distance": (follower.remaining_distance(position)? * 1e6).round() / 1e6,
        "speed": follower.speed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follower_skips_reached_waypoints_and_walks_the_route() {
        let route = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)];
        let mut follower = PathFollower::new(route, 3.0, 0.12).unwrap();
        let (wish, done) = follower.advance(Vec3::ZERO).unwrap();
        assert!(!done);
        assert_eq!(wish, Vec3::new(3.0, 0.0, 0.0));
        // The follower advances only when the caller reports reaching a waypoint.
        let (_, done) = follower.advance(Vec3::new(0.05, 0.0, 0.0)).unwrap();
        assert!(!done);
        let (_, done) = follower.advance(Vec3::new(1.05, 0.0, 0.0)).unwrap();
        assert!(!done);
        let (wish, done) = follower.advance(Vec3::new(2.0, 0.0, 0.0)).unwrap();
        assert!(done);
        assert_eq!(wish, Vec3::ZERO);
        assert_eq!(follower.remaining_distance(Vec3::ZERO).unwrap(), 0.0);
    }

    #[test]
    fn grid_points_and_report() {
        let points = grid_path_points(&[(0, 0), (1, 2)], 2.0, Some(Vec3::new(1.0, 5.0, 1.0)), 0.5).unwrap();
        assert_eq!(points[0], Vec3::new(2.0, 5.5, 2.0));
        assert_eq!(points[1], Vec3::new(4.0, 5.5, 6.0));
        let follower = PathFollower::new(points, 3.0, 0.12).unwrap();
        let report = navigation_report(&follower, Vec3::ZERO).unwrap();
        assert_eq!(report["waypoints"], 2);
        assert!(report["remaining_distance"].as_f64().unwrap() > 0.0);
        assert!(grid_path_points(&[(0, 0)], 0.0, None, 0.0).is_err());
    }
}
