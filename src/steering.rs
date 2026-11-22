//! Deterministic local steering for moving agents (port of `keystone.steering`).

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// One steering body: position, optional velocity, radius and max speed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Agent {
    pub position: Vec3,
    pub velocity: Vec3,
    pub radius: f64,
    pub max_speed: f64,
}

impl Default for Agent {
    fn default() -> Self {
        Self { position: Vec3::ZERO, velocity: Vec3::ZERO, radius: 0.35, max_speed: 3.0 }
    }
}

impl Agent {
    pub fn new(position: Vec3, velocity: Vec3, radius: f64, max_speed: f64) -> Result<Self> {
        position.require_finite("agent position")?;
        velocity.require_finite("agent velocity")?;
        if !radius.is_finite() || radius <= 0.0 {
            return Err(KeystoneError::invalid("agent radius must be positive"));
        }
        if !max_speed.is_finite() || max_speed <= 0.0 {
            return Err(KeystoneError::invalid("agent max speed must be positive"));
        }
        Ok(Self { position, velocity, radius, max_speed })
    }
}

/// Velocity of `max_speed` toward `target`, or zero when already there.
pub fn seek(position: Vec3, target: Vec3, max_speed: f64) -> Result<Vec3> {
    position.require_finite("seek position")?;
    target.require_finite("seek target")?;
    if !max_speed.is_finite() || max_speed <= 0.0 {
        return Err(KeystoneError::invalid("seek max speed must be positive"));
    }
    let offset = target - position;
    let distance = offset.length();
    if distance <= 1e-12 { return Ok(Vec3::ZERO); }
    Ok(offset * (max_speed / distance))
}

/// Seek at full speed outside `slow_radius`, then slow linearly to zero.
pub fn arrive(position: Vec3, target: Vec3, max_speed: f64, slow_radius: f64) -> Result<Vec3> {
    position.require_finite("arrive position")?;
    target.require_finite("arrive target")?;
    if !max_speed.is_finite() || max_speed <= 0.0 {
        return Err(KeystoneError::invalid("arrive max speed must be positive"));
    }
    if !slow_radius.is_finite() || slow_radius <= 0.0 {
        return Err(KeystoneError::invalid("arrive slow radius must be positive"));
    }
    let offset = target - position;
    let distance = offset.length();
    if distance <= 1e-12 { return Ok(Vec3::ZERO); }
    if distance >= slow_radius { return Ok(offset * (max_speed / distance)); }
    Ok(offset * (max_speed * (distance / slow_radius) / distance))
}

/// Repulsion from every neighbour within contact distance.
pub fn separation(
    position: Vec3, neighbours: &[(Vec3, f64)], radius: f64, strength: f64, margin: f64,
) -> Result<Vec3> {
    position.require_finite("separation position")?;
    if !radius.is_finite() || radius < 0.0 {
        return Err(KeystoneError::invalid("separation radius must be non-negative"));
    }
    if !strength.is_finite() || strength < 0.0 {
        return Err(KeystoneError::invalid("separation strength must be non-negative"));
    }
    if !margin.is_finite() || margin < 0.0 {
        return Err(KeystoneError::invalid("separation margin must be non-negative"));
    }
    let mut push = Vec3::ZERO;
    for (point, other_radius) in neighbours {
        point.require_finite("neighbour position")?;
        if !other_radius.is_finite() || *other_radius < 0.0 {
            return Err(KeystoneError::invalid("neighbour radius must be non-negative"));
        }
        let offset = position - *point;
        let distance = offset.length();
        let limit = radius + *other_radius + margin;
        if distance <= 1e-12 || distance >= limit { continue; }
        let weight = (limit - distance) / limit;
        push = push + offset * (strength * weight * weight / distance);
    }
    Ok(push)
}

/// Combine a wish velocity with agent separation and clamp to max speed.
pub fn steer(
    agent: &Agent, wish: Vec3, neighbours: &[Agent], separation_weight: f64, margin: f64,
) -> Result<Vec3> {
    let wish = wish.require_finite("steer wish")?;
    if !separation_weight.is_finite() || separation_weight < 0.0 {
        return Err(KeystoneError::invalid("steer separation weight must be non-negative"));
    }
    let others: Vec<(Vec3, f64)> = neighbours.iter()
        .filter(|other| !std::ptr::eq(*other, agent))
        .map(|other| (other.position, other.radius))
        .collect();
    let adjusted = wish + separation(
        agent.position, &others, agent.radius, separation_weight, margin,
    )?;
    let speed = adjusted.length();
    if speed > agent.max_speed { Ok(adjusted * (agent.max_speed / speed)) }
    else { Ok(adjusted) }
}

/// A JSON-safe summary of one steering wish.
pub fn steering_report(agent: &Agent, wish: Vec3) -> Result<Value> {
    let wish = wish.require_finite("steering report wish")?;
    let speed = wish.length();
    let r = |value: f64| (value * 1e6).round() / 1e6;
    Ok(json!({
        "schema": 1,
        "wish": wish.as_array(),
        "speed": r(speed),
        "max_speed": agent.max_speed,
        "limited": speed > agent.max_speed + 1e-12,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_and_arrive_scale_correctly() {
        let here = Vec3::ZERO;
        let target = Vec3::new(3.0, 4.0, 0.0);
        let velocity = seek(here, target, 10.0).unwrap();
        assert!((velocity.length() - 10.0).abs() < 1e-9);
        assert!((velocity.x - 6.0).abs() < 1e-9);
        assert_eq!(seek(here, here, 1.0).unwrap(), Vec3::ZERO);

        let slow = arrive(here, target, 10.0, 10.0).unwrap();
        assert!((slow.length() - 5.0).abs() < 1e-9);
        let full = arrive(here, target, 10.0, 1.0).unwrap();
        assert!((full.length() - 10.0).abs() < 1e-9);
        let closer = arrive(here, Vec3::new(1.0, 0.0, 0.0), 10.0, 10.0).unwrap();
        assert!((closer.length() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn separation_pushes_away_and_clamps_at_max_speed() {
        let agent = Agent::default();
        let neighbour = Agent::new(Vec3::new(0.4, 0.0, 0.0), Vec3::ZERO, 0.35, 3.0).unwrap();
        let push = separation(agent.position, &[(neighbour.position, neighbour.radius)], 0.35, 1.0, 0.0).unwrap();
        assert!(push.x < 0.0);
        let wish = Vec3::new(100.0, 0.0, 0.0);
        let limited = steer(&agent, wish, &[neighbour], 1.0, 0.0).unwrap();
        assert!(limited.length() <= 3.0 + 1e-9);
        let report = steering_report(&agent, wish).unwrap();
        assert_eq!(report["limited"], true);
    }

    #[test]
    fn validation() {
        assert!(Agent::new(Vec3::ZERO, Vec3::ZERO, 0.0, 1.0).is_err());
        assert!(seek(Vec3::ZERO, Vec3::RIGHT, 0.0).is_err());
        assert!(separation(Vec3::ZERO, &[], -1.0, 1.0, 0.0).is_err());
    }
}
