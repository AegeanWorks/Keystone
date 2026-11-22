//! Pure functional core for waypoint-following decisions.
//!
//! No body physics, no steering, no clock: given the route, cursor and current
//! position, decide the next waypoint index and wish velocity. `PathFollower`
//! in `navigation.rs` is the shell that owns the mutable cursor. See
//! `reports/keystone-architecture-audit-2026-11-22.md`.

use crate::math3d::Vec3;

/// Pure result of one follower tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdvanceDecision {
    pub index: usize,
    pub wish: Vec3,
    pub done: bool,
}

fn validate(speed: f64, arrive_radius: f64, position: Vec3) -> Result<(), String> {
    if !speed.is_finite() || speed <= 0.0 {
        return Err("follower speed must be positive".to_string());
    }
    if !arrive_radius.is_finite() || arrive_radius <= 0.0 {
        return Err("follower arrive radius must be positive".to_string());
    }
    position.require_finite("follower position")
        .map(|_| ()).map_err(|error| error.to_string())
}

/// Total decision: skip every reached waypoint, then steer toward the next.
pub fn advance(
    mut index: usize, path: &[Vec3], speed: f64, arrive_radius: f64, position: Vec3,
) -> Result<AdvanceDecision, String> {
    validate(speed, arrive_radius, position)?;
    while index < path.len() {
        if (path[index] - position).length() > arrive_radius { break; }
        index += 1;
    }
    if index >= path.len() {
        return Ok(AdvanceDecision { index, wish: Vec3::ZERO, done: true });
    }
    let offset = path[index] - position;
    let distance = offset.length();
    let wish = if distance <= 1e-12 { Vec3::ZERO } else { offset * (speed / distance) };
    Ok(AdvanceDecision { index, wish, done: false })
}

/// Straight-line distance from `position` through the route ahead.
pub fn remaining_distance(
    index: usize, path: &[Vec3], position: Vec3,
) -> Result<f64, String> {
    position.require_finite("follower position")
        .map(|_| ()).map_err(|error| error.to_string())?;
    if index >= path.len() { return Ok(0.0); }
    let mut total = (path[index] - position).length();
    for pair in path[index..].windows(2) {
        total += (pair[1] - pair[0]).length();
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_is_total() {
        let path = [Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        for index in 0..3 {
            let _ = advance(index, &path, 1.0, 0.1, Vec3::ZERO);
            let _ = remaining_distance(index, &path, Vec3::ZERO);
        }
    }
}
