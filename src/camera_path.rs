//! Deterministic camera paths: timed keys sampled into camera poses.
//! Port of `keystone.camera_path`.

use crate::camera::{PerspectiveCamera, MAX_PITCH};
use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use serde_json::{json, Value};

pub const CAMERA_PATH_SCHEMA: i32 = 1;

fn finite(label: &str, value: f64) -> Result<f64> {
    if !value.is_finite() { return Err(KeystoneError::invalid(format!("{label} must be finite"))); }
    Ok(value)
}

fn lens(value: f64, label: &str) -> Result<f64> {
    finite(label, value)?;
    if value <= 0.0 || value >= 180.0 {
        return Err(KeystoneError::invalid(format!("{label} must be between 0 and 180 degrees")));
    }
    Ok(value)
}

fn r(value: f64) -> f64 { (value * 1e6).round() / 1e6 }

/// One authored camera pose at a path time in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraKey {
    pub time: f64,
    pub position: Vec3,
    pub rotation: Quat,
    pub fov_y: f64,
}

impl CameraKey {
    pub fn new(time: f64, position: Vec3, rotation: Quat, fov_y: f64) -> Result<Self> {
        finite("camera key time", time)?;
        if time < 0.0 { return Err(KeystoneError::invalid("camera key time must be non-negative")); }
        position.require_finite("camera key position")?;
        rotation.require_finite("camera key rotation")?;
        lens(fov_y, "camera key fov_y")?;
        Ok(Self { time, position, rotation, fov_y })
    }

    pub fn look_at(time: f64, position: Vec3, target: Vec3, fov_y: f64) -> Result<Self> {
        let direction = (target - position).normalized();
        if direction.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("camera key cannot look at its own position"));
        }
        let yaw = direction.x.atan2(-direction.z);
        let pitch = direction.y.clamp(-1.0, 1.0).asin();
        let rotation = (Quat::from_axis_angle(Vec3::UP, -yaw)?
            * Quat::from_axis_angle(Vec3::RIGHT, pitch)?).normalized()?;
        Self::new(time, position, rotation, fov_y)
    }

    pub fn from_view(time: f64, position: Vec3, yaw: f64, pitch: f64, fov_y: f64) -> Result<Self> {
        let tilt = finite("camera key pitch", pitch)?.clamp(-MAX_PITCH, MAX_PITCH);
        let rotation = (Quat::from_axis_angle(Vec3::UP, -finite("camera key yaw", yaw)?)?
            * Quat::from_axis_angle(Vec3::RIGHT, tilt)?).normalized()?;
        Self::new(time, position, rotation, fov_y)
    }

    pub fn from_camera(time: f64, camera: &PerspectiveCamera) -> Result<Self> {
        Self::from_view(time, camera.position, camera.yaw, camera.pitch, camera.fov_y)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "time": self.time,
            "position": [r(self.position.x), r(self.position.y), r(self.position.z)],
            "rotation": [r(self.rotation.x), r(self.rotation.y), r(self.rotation.z), r(self.rotation.w)],
            "fov_y": r(self.fov_y),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("camera path key must be a JSON object"))?;
        let allowed = ["time", "position", "rotation", "fov_y"];
        if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(KeystoneError::invalid(format!("camera path key has unknown keys: {key}")));
        }
        let number = |key: &str, default: f64| -> Result<f64> {
            match obj.get(key) {
                None => Ok(default),
                Some(Value::Number(n)) => n.as_f64().ok_or_else(|| KeystoneError::invalid(format!("camera path key {key} must be numeric"))),
                _ => Err(KeystoneError::invalid(format!("camera path key {key} must be numeric"))),
            }
        };
        let vector = |key: &str, len: usize, default: [f64; 4]| -> Result<Vec<f64>> {
            match obj.get(key) {
                None => Ok(default[..len].to_vec()),
                Some(Value::Array(items)) if items.len() == len => items.iter().map(|v| v.as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| KeystoneError::invalid(format!("camera path key {key} must be finite")))).collect(),
                _ => Err(KeystoneError::invalid(format!("camera path key {key} must have {len} values"))),
            }
        };
        let time = number("time", f64::NAN)?;
        let position = vector("position", 3, [0.0; 4])?;
        let rotation = vector("rotation", 4, [0.0, 0.0, 0.0, 1.0])?;
        Self::new(
            time,
            Vec3::new(position[0], position[1], position[2]),
            Quat::new(rotation[3], rotation[0], rotation[1], rotation[2]),
            number("fov_y", 60.0)?,
        )
    }
}

/// A sampled camera state, independent of any camera instance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraPose {
    pub position: Vec3,
    pub rotation: Quat,
    pub fov_y: f64,
}

impl CameraPose {
    pub fn new(position: Vec3, rotation: Quat, fov_y: f64) -> Result<Self> {
        position.require_finite("camera pose position")?;
        rotation.require_finite("camera pose rotation")?;
        lens(fov_y, "camera pose fov_y")?;
        Ok(Self { position, rotation, fov_y })
    }

    pub fn forward(&self) -> Vec3 {
        self.rotation.normalized()
            .and_then(|quat| quat.rotate(Vec3::FORWARD))
            .unwrap_or(Vec3::FORWARD)
    }

    pub fn yaw(&self) -> f64 {
        let forward = self.forward();
        forward.x.atan2(-forward.z)
    }

    pub fn pitch(&self) -> f64 {
        self.forward().y.clamp(-1.0, 1.0).asin().clamp(-MAX_PITCH, MAX_PITCH)
    }

    pub fn to_camera(&self, base: Option<&PerspectiveCamera>) -> PerspectiveCamera {
        let mut camera = PerspectiveCamera::default();
        camera.position = self.position;
        camera.yaw = self.yaw();
        camera.pitch = self.pitch();
        camera.fov_y = self.fov_y;
        if let Some(base) = base { camera.near = base.near; camera.far = base.far; }
        camera
    }

    pub fn blend(&self, other: CameraPose, factor: f64) -> Result<Self> {
        finite("camera pose blend factor", factor)?;
        if !(0.0..=1.0).contains(&factor) {
            return Err(KeystoneError::invalid("camera pose blend factor must be between 0 and 1"));
        }
        Self::new(
            self.position * (1.0 - factor) + other.position * factor,
            self.rotation.normalized()?.slerp(other.rotation.normalized()?, factor)?.normalized()?,
            self.fov_y + (other.fov_y - self.fov_y) * factor,
        )
    }

    fn to_json(&self) -> Value {
        json!({
            "position": [r(self.position.x), r(self.position.y), r(self.position.z)],
            "rotation": [r(self.rotation.x), r(self.rotation.y), r(self.rotation.z), r(self.rotation.w)],
            "fov_y": r(self.fov_y),
            "yaw": r(self.yaw()),
            "pitch": r(self.pitch()),
        })
    }
}

fn hermite(start: Vec3, end: Vec3, start_tangent: Vec3, end_tangent: Vec3, span: f64, factor: f64) -> Vec3 {
    let squared = factor * factor;
    let cubed = squared * factor;
    let h00 = 2.0 * cubed - 3.0 * squared + 1.0;
    let h10 = cubed - 2.0 * squared + factor;
    let h01 = -2.0 * cubed + 3.0 * squared;
    let h11 = cubed - squared;
    start * h00 + start_tangent * (span * h10) + end * h01 + end_tangent * (span * h11)
}

/// Timed camera keys sampled as smooth, deterministic poses.
#[derive(Debug, Clone, PartialEq)]
pub struct CameraPath {
    pub keys: Vec<CameraKey>,
    pub loop_enabled: bool,
    pub duration: f64,
    times: Vec<f64>,
    tangents: Vec<Vec3>,
}

impl CameraPath {
    pub fn new(keys: Vec<CameraKey>, loop_enabled: bool, duration: Option<f64>) -> Result<Self> {
        if keys.is_empty() { return Err(KeystoneError::invalid("camera path needs at least one key")); }
        if keys[0].time != 0.0 { return Err(KeystoneError::invalid("camera path keys must start at time 0")); }
        for pair in keys.windows(2) {
            if pair[1].time <= pair[0].time {
                return Err(KeystoneError::invalid("camera path key times must strictly increase"));
            }
        }
        let cycle = if loop_enabled {
            if keys.len() < 2 { return Err(KeystoneError::invalid("a looping camera path needs at least two keys")); }
            let duration = duration.ok_or_else(|| KeystoneError::invalid("a looping camera path needs a duration"))?;
            let duration = finite("camera path duration", duration)?;
            if duration <= keys.last().unwrap().time {
                return Err(KeystoneError::invalid("camera path duration must exceed the last key time"));
            }
            duration
        } else {
            if duration.is_some() { return Err(KeystoneError::invalid("a one-shot camera path takes its duration from the last key")); }
            keys.last().unwrap().time
        };
        let times: Vec<f64> = keys.iter().map(|key| key.time).collect();
        let count = keys.len();
        let mut tangents = Vec::with_capacity(count);
        if count == 1 {
            tangents.push(Vec3::ZERO);
        } else if count == 2 && !loop_enabled {
            let step = keys[1].time - keys[0].time;
            let velocity = (keys[1].position - keys[0].position) / step;
            tangents.extend([velocity, velocity]);
        } else {
            for index in 0..count {
                let (previous, following, previous_time, following_time) = if loop_enabled {
                    let prev = (index + count - 1) % count;
                    let next = (index + 1) % count;
                    let prev_time = keys[prev].time - if index == 0 { cycle } else { 0.0 };
                    let next_time = keys[next].time + if index == count - 1 { cycle } else { 0.0 };
                    (prev, next, prev_time, next_time)
                } else {
                    let prev = index.saturating_sub(1);
                    let next = (index + 1).min(count - 1);
                    (prev, next, keys[prev].time, keys[next].time)
                };
                let span = following_time - previous_time;
                tangents.push((keys[following].position - keys[previous].position) / span);
            }
        }
        Ok(Self { keys, loop_enabled, duration: cycle, times, tangents })
    }

    pub fn sample(&self, time: f64) -> Result<CameraPose> {
        finite("camera path time", time)?;
        if time < 0.0 { return Err(KeystoneError::invalid("camera path time must be non-negative")); }
        if self.keys.len() == 1 {
            let key = self.keys[0];
            return CameraPose::new(key.position, key.rotation, key.fov_y);
        }
        let mut moment = time;
        if self.loop_enabled { moment %= self.duration; }
        else if moment >= self.duration {
            let key = *self.keys.last().unwrap();
            return CameraPose::new(key.position, key.rotation, key.fov_y);
        }
        let segment = self.times.iter().rposition(|value| *value <= moment).unwrap_or(0);
        let start = self.keys[segment];
        let (end, end_time, end_tangent) = if self.loop_enabled && segment == self.keys.len() - 1 {
            (self.keys[0], self.duration, self.tangents[0])
        } else {
            (self.keys[segment + 1], self.keys[segment + 1].time, self.tangents[segment + 1])
        };
        let span = end_time - start.time;
        let factor = if span <= 0.0 { 0.0 } else { (moment - start.time) / span };
        let position = hermite(
            start.position, end.position, self.tangents[segment], end_tangent, span, factor,
        );
        let rotation = start.rotation.normalized()?.slerp(end.rotation.normalized()?, factor)?.normalized()?;
        CameraPose::new(position, rotation, start.fov_y + (end.fov_y - start.fov_y) * factor)
    }

    pub fn to_json(&self) -> Value {
        let mut document = json!({
            "schema": CAMERA_PATH_SCHEMA,
            "loop": self.loop_enabled,
            "keys": self.keys.iter().map(CameraKey::to_json).collect::<Vec<_>>(),
        });
        if self.loop_enabled {
            document.as_object_mut().unwrap().insert("duration".to_string(), json!(r(self.duration)));
        }
        document
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("camera path document must be a JSON object"))?;
        let schema = obj.get("schema").and_then(Value::as_i64).unwrap_or(CAMERA_PATH_SCHEMA as i64);
        if schema != CAMERA_PATH_SCHEMA as i64 {
            return Err(KeystoneError::invalid("unsupported camera path schema; expected 1"));
        }
        let allowed = ["schema", "loop", "duration", "keys", "name"];
        if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(KeystoneError::invalid(format!("camera path has unknown keys: {key}")));
        }
        let loop_enabled = match obj.get("loop") {
            None => false,
            Some(Value::Bool(flag)) => *flag,
            _ => return Err(KeystoneError::invalid("camera path document loop must be a boolean")),
        };
        let raw_keys = match obj.get("keys") {
            Some(Value::Array(items)) => items,
            _ => return Err(KeystoneError::invalid("camera path document keys must be a list")),
        };
        let keys = raw_keys.iter().map(CameraKey::from_json).collect::<Result<Vec<_>>>()?;
        let duration = match obj.get("duration") {
            None => None,
            Some(Value::Number(n)) => Some(n.as_f64().unwrap_or(f64::NAN)),
            _ => return Err(KeystoneError::invalid("camera path duration must be a number")),
        };
        if loop_enabled && duration.is_none() {
            return Err(KeystoneError::invalid("a looping camera path document needs a duration"));
        }
        if !loop_enabled && duration.is_some() {
            return Err(KeystoneError::invalid("a one-shot camera path document must omit duration"));
        }
        Self::new(keys, loop_enabled, duration)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "duration": r(self.duration),
            "loop": self.loop_enabled,
            "keys": self.keys.iter().map(|key| {
                let unit = key.rotation.normalized().unwrap_or(Quat::IDENTITY);
                json!({
                    "time": r(key.time),
                    "position": [r(key.position.x), r(key.position.y), r(key.position.z)],
                    "rotation": [r(unit.x), r(unit.y), r(unit.z), r(unit.w)],
                    "fov_y": r(key.fov_y),
                })
            }).collect::<Vec<_>>(),
        })
    }
}

/// Own one path's clock and return its pose as time advances.
pub struct CameraPathPlayer {
    pub path: CameraPath,
    pub loop_enabled: bool,
    pub speed: f64,
    pub time: f64,
    pub done: bool,
}

impl CameraPathPlayer {
    pub fn new(path: CameraPath, loop_override: Option<bool>, speed: f64) -> Result<Self> {
        let speed = finite("camera path speed", speed)?;
        if speed <= 0.0 { return Err(KeystoneError::invalid("camera path speed must be positive")); }
        Ok(Self {
            loop_enabled: loop_override.unwrap_or(path.loop_enabled),
            path, speed, time: 0.0, done: false,
        })
    }

    pub fn sample(&self) -> Result<CameraPose> { self.path.sample(self.time) }

    fn cursor(&self) -> crate::camera_path_core::PlaybackState {
        crate::camera_path_core::PlaybackState { time: self.time, done: self.done }
    }

    fn commit(
        &mut self,
        result: std::result::Result<crate::camera_path_core::PlaybackState, String>,
    ) -> Result<()> {
        let next = result.map_err(KeystoneError::invalid)?;
        self.time = next.time;
        self.done = next.done;
        Ok(())
    }

    /// Advance the clock through the pure core, then sample the path at the edge.
    pub fn advance(&mut self, dt: f64) -> Result<CameraPose> {
        let next = crate::camera_path_core::transition(self.cursor(),
            crate::camera_path_core::PlaybackEvent::Advance {
                dt, speed: self.speed, duration: self.path.duration,
                loop_enabled: self.loop_enabled,
            });
        self.commit(next)?;
        self.path.sample(self.time)
    }

    /// Seek through the same pure clock rules.
    pub fn seek(&mut self, time: f64) -> Result<CameraPose> {
        let next = crate::camera_path_core::transition(self.cursor(),
            crate::camera_path_core::PlaybackEvent::Seek {
                time, duration: self.path.duration, loop_enabled: self.loop_enabled,
            });
        self.commit(next)?;
        self.path.sample(self.time)
    }

    pub fn reset(&mut self) {
        if let Ok(next) = crate::camera_path_core::transition(self.cursor(),
            crate::camera_path_core::PlaybackEvent::Reset)
        {
            self.time = next.time;
            self.done = next.done;
        }
    }

    pub fn report(&self) -> Result<Value> {
        let pose = self.sample()?;
        let mut pose_doc = pose.to_json();
        pose_doc.as_object_mut().unwrap().remove("yaw");
        pose_doc.as_object_mut().unwrap().remove("pitch");
        pose_doc.as_object_mut().unwrap().insert("yaw".to_string(), json!(r(pose.yaw())));
        pose_doc.as_object_mut().unwrap().insert("pitch".to_string(), json!(r(pose.pitch())));
        Ok(json!({
            "schema": 1, "time": r(self.time), "speed": r(self.speed),
            "loop": self.loop_enabled, "done": self.done, "pose": pose_doc,
            "path": self.path.report(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path() -> CameraPath {
        CameraPath::new(vec![
            CameraKey::new(0.0, Vec3::ZERO, Quat::IDENTITY, 60.0).unwrap(),
            CameraKey::new(2.0, Vec3::new(2.0, 0.0, 0.0), Quat::IDENTITY, 90.0).unwrap(),
        ], false, None).unwrap()
    }

    #[test]
    fn samples_positions_lens_and_rotation() {
        let path = path();
        let pose = path.sample(1.0).unwrap();
        assert_eq!(pose.position, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(pose.fov_y, 75.0);
        assert_eq!(path.sample(3.0).unwrap().position, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(path.sample(-1.0).is_err(), true);
    }

    #[test]
    fn loops_and_one_shot_validation() {
        let path = CameraPath::new(vec![
            CameraKey::new(0.0, Vec3::ZERO, Quat::IDENTITY, 60.0).unwrap(),
            CameraKey::new(1.0, Vec3::RIGHT, Quat::IDENTITY, 60.0).unwrap(),
        ], true, Some(2.0)).unwrap();
        assert_eq!(path.sample(2.0).unwrap().position, Vec3::ZERO);
        assert!(CameraPath::new(vec![CameraKey::new(0.0, Vec3::ZERO, Quat::IDENTITY, 60.0).unwrap()], true, Some(2.0)).is_err());
    }

    #[test]
    fn player_advances_and_reports() {
        let mut player = CameraPathPlayer::new(path(), None, 2.0).unwrap();
        let pose = player.advance(0.25).unwrap();
        assert_eq!(pose.position, Vec3::new(0.5, 0.0, 0.0));
        assert!(!player.done);
        player.advance(10.0).unwrap();
        assert!(player.done);
        assert_eq!(player.report().unwrap()["schema"], 1);
        player.reset();
        assert_eq!(player.time, 0.0);
    }

    #[test]
    fn document_round_trip() {
        let path = path();
        assert_eq!(CameraPath::from_json(&path.to_json()).unwrap(), path);
        assert!(CameraPath::from_json(&json!({"schema": 9, "keys": []})).is_err());
    }
}
