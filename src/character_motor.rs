//! Deterministic fixed-step character motor with capsule collision and jumps.

use crate::character::{CharacterBody, CharacterController};
use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::physics::{sphere_aabb_overlap, AABB, Sphere};
use serde_json::{json, Value};

/// Capsule collider approximated by a vertical AABB for movement.
#[derive(Debug, Clone, PartialEq)]
pub struct CapsuleCollider {
    pub radius: f64,
    pub height: f64,
}

impl Default for CapsuleCollider {
    fn default() -> Self { Self { radius: 0.35, height: 1.8 } }
}

impl CapsuleCollider {
    pub fn new(radius: f64, height: f64) -> Result<Self> {
        if !radius.is_finite() || radius <= 0.0 || !height.is_finite() || height <= radius * 2.0 {
            return Err(KeystoneError::invalid("capsule needs positive radius and height"));
        }
        Ok(Self { radius, height })
    }

    pub fn half_extents(&self) -> Vec3 {
        Vec3::new(self.radius, self.height * 0.5, self.radius)
    }

    pub fn bottom_sphere(&self, position: Vec3) -> Result<Sphere> {
        Sphere::new(position - Vec3::UP * (self.height * 0.5 - self.radius), self.radius)
    }

    pub fn to_json(&self) -> Value {
        json!({"radius": self.radius, "height": self.height})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("radius").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("height").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }
}

/// Serializable motor tuning including jump timing.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterTuning {
    pub gravity: f64,
    pub skin: f64,
    pub step_height: f64,
    pub jump_speed: f64,
    pub coyote_time: f64,
    pub jump_buffer: f64,
    pub slope_rise: f64,
    pub slope_run: f64,
}

impl Default for CharacterTuning {
    fn default() -> Self {
        Self {
            gravity: 24.0, skin: 1e-4, step_height: 0.45, jump_speed: 8.0,
            coyote_time: 0.1, jump_buffer: 0.1, slope_rise: 0.55, slope_run: 1.0,
        }
    }
}

impl CharacterTuning {
    fn validate(&self) -> Result<()> {
        let finite_nonnegative = [
            self.gravity, self.skin, self.step_height, self.jump_speed,
            self.coyote_time, self.jump_buffer, self.slope_rise,
        ];
        if finite_nonnegative.iter().any(|value| !value.is_finite() || *value < 0.0)
            || !self.slope_run.is_finite() || self.slope_run <= 0.0 {
            return Err(KeystoneError::invalid("character tuning must be finite and non-negative"));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "gravity": self.gravity, "skin": self.skin, "step_height": self.step_height,
            "jump_speed": self.jump_speed, "coyote_time": self.coyote_time,
            "jump_buffer": self.jump_buffer, "slope_rise": self.slope_rise,
            "slope_run": self.slope_run,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let read = |key: &str| value.get(key).and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("character tuning field is missing"));
        let tuning = Self {
            gravity: read("gravity")?, skin: read("skin")?, step_height: read("step_height")?,
            jump_speed: read("jump_speed")?, coyote_time: read("coyote_time")?,
            jump_buffer: read("jump_buffer")?, slope_rise: read("slope_rise")?,
            slope_run: read("slope_run")?,
        };
        tuning.validate()?;
        Ok(tuning)
    }

    pub fn report(&self) -> Value {
        json!({"gravity": self.gravity, "jump_speed": self.jump_speed,
            "step_height": self.step_height, "coyote_time": self.coyote_time})
    }
}

/// Serializable fixed-step motor state.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterState {
    pub position: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
    pub coyote: f64,
    pub jump_buffered: f64,
    pub steps: u64,
}

impl CharacterState {
    pub fn report(&self) -> Value {
        json!({
            "position": self.position.as_array(), "velocity": self.velocity.as_array(),
            "velocity_y": self.velocity.y, "on_ground": self.on_ground,
            "coyote": self.coyote, "jump_buffered": self.jump_buffered,
        })
    }
}

/// Fixed-step character motor wrapping the existing AABB controller.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterMotor {
    pub tuning: CharacterTuning,
    pub collider: CapsuleCollider,
    state: CharacterState,
}

impl Default for CharacterMotor {
    fn default() -> Self {
        Self {
            tuning: CharacterTuning::default(), collider: CapsuleCollider::default(),
            state: CharacterState {
                position: Vec3::ZERO, velocity: Vec3::ZERO, on_ground: false,
                coyote: 0.0, jump_buffered: 0.0, steps: 0,
            },
        }
    }
}

impl CharacterMotor {
    pub fn new(tuning: CharacterTuning, collider: CapsuleCollider) -> Result<Self> {
        tuning.validate()?;
        Ok(Self { tuning, collider, ..Self::default() })
    }

    pub fn state(&self) -> &CharacterState { &self.state }

    pub fn set_state(&mut self, state: CharacterState) -> Result<()> {
        if !state.position.require_finite("character position").is_ok()
            || state.velocity.require_finite("character velocity").is_err() {
            return Err(KeystoneError::invalid("character state must be finite"));
        }
        self.state = state;
        Ok(())
    }

    /// Advance exactly one fixed step with optional jump input.
    pub fn step(
        &mut self, wish: Vec3, jump: bool, dt: f64, colliders: &[AABB],
    ) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("character step needs positive dt"));
        }
        let mut state = self.state.clone();
        state.coyote = (state.coyote - dt).max(0.0);
        state.jump_buffered = (state.jump_buffered - dt).max(0.0);
        if jump { state.jump_buffered = self.tuning.jump_buffer; }
        if state.on_ground { state.coyote = self.tuning.coyote_time; }
        if state.jump_buffered > 0.0 && state.coyote > 0.0 {
            state.velocity.y = self.tuning.jump_speed;
            state.jump_buffered = 0.0;
            state.coyote = 0.0;
            state.on_ground = false;
        }
        let body = CharacterBody::new(
            state.position, self.collider.half_extents(), state.velocity, state.on_ground)?;
        let controller = CharacterController::new(
            self.tuning.gravity, self.tuning.skin, self.tuning.slope_rise,
            self.tuning.slope_run, self.tuning.step_height)?;
        // Ground surfaces below the capsule feet must not act as horizontal walls.
        let feet = state.position.y - self.collider.half_extents().y;
        let movement: Vec<AABB> = colliders.iter().copied()
            .filter(|box_| box_.high().y > feet + 1e-4)
            .collect();
        let next = controller.step(&body, wish, dt, &movement, None)?;
        state.position = next.position;
        state.velocity = next.velocity;
        state.on_ground = next.on_ground;

        // Capsule bottom-sphere ground probe supplements the AABB sweep.
        if state.velocity.y <= 0.0 {
            let sphere = self.collider.bottom_sphere(state.position)?;
            if colliders.iter().any(|box_| sphere_aabb_overlap(sphere, *box_)) {
                state.on_ground = true;
                if state.velocity.y < 0.0 { state.velocity.y = 0.0; }
            }
        }
        if state.on_ground { state.coyote = self.tuning.coyote_time; }
        state.steps += 1;
        self.state = state;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1, "tuning": self.tuning.to_json(),
            "collider": self.collider.to_json(),
            "state": {
                "position": self.state.position.as_array(),
                "velocity": self.state.velocity.as_array(),
                "on_ground": self.state.on_ground, "coyote": self.state.coyote,
                "jump_buffered": self.state.jump_buffered, "steps": self.state.steps,
            },
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tuning = CharacterTuning::from_json(
            value.get("tuning").ok_or_else(|| KeystoneError::invalid("motor tuning is required"))?)?;
        let collider = value.get("collider").map(CapsuleCollider::from_json).transpose()?
            .unwrap_or_default();
        let state = value.get("state")
            .ok_or_else(|| KeystoneError::invalid("motor state is required"))?;
        let vec = |key: &str| -> Result<Vec3> {
            let array = state.get(key).and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("motor vector is required"))?;
            if array.len() != 3 { return Err(KeystoneError::invalid("motor vector needs three axes")); }
            let number = |index: usize| array[index].as_f64()
                .ok_or_else(|| KeystoneError::invalid("motor vector must be numeric"));
            Ok(Vec3::new(number(0)?, number(1)?, number(2)?))
        };
        let motor_state = CharacterState {
            position: vec("position")?, velocity: vec("velocity")?,
            on_ground: state.get("on_ground").and_then(Value::as_bool).unwrap_or(false),
            coyote: state.get("coyote").and_then(Value::as_f64).unwrap_or(0.0),
            jump_buffered: state.get("jump_buffered").and_then(Value::as_f64).unwrap_or(0.0),
            steps: state.get("steps").and_then(Value::as_u64).unwrap_or(0),
        };
        let mut motor = Self::new(tuning, collider)?;
        motor.set_state(motor_state)?;
        Ok(motor)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "state": self.state.report(),
            "tuning": self.tuning.report(), "steps": self.state.steps})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_motor_has_a_capsule() {
        let motor = CharacterMotor::default();
        assert_eq!(motor.report()["steps"], 0);
        assert!(motor.collider.radius > 0.0);
    }

    #[test]
    fn motor_rejects_bad_step() {
        let mut motor = CharacterMotor::default();
        assert!(motor.step(Vec3::ZERO, false, 0.0, &[]).is_err());
    }
}
