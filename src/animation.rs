//! Deterministic animation: keyframe clips, sampling, blending and playback.
//! Port of `keystone.animation`.

use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use crate::scene::{Scene, Transform};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// One keyframe value, either a position/scale vector or a rotation quaternion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackValue {
    Vec(Vec3),
    Quat(Quat),
}

impl TrackValue {
    fn lerp(self, other: TrackValue, factor: f64) -> Result<TrackValue> {
        match (self, other) {
            (TrackValue::Vec(a), TrackValue::Vec(b)) => Ok(TrackValue::Vec(a.lerp(b, factor))),
            (TrackValue::Quat(a), TrackValue::Quat(b)) => Ok(TrackValue::Quat(a.slerp(b, factor)?)),
            _ => Err(KeystoneError::invalid("track values must be all Vec3 or all Quat")),
        }
    }

    fn to_json(self) -> Value {
        match self {
            TrackValue::Vec(v) => json!({"v": v.as_array()}),
            TrackValue::Quat(q) => json!({"q": [q.x, q.y, q.z, q.w]}),
        }
    }
}

/// One keyframed channel: sorted times with values and interpolation mode.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub times: Vec<f64>,
    pub values: Vec<TrackValue>,
    pub interpolation: String,
}

impl Track {
    pub fn new(times: Vec<f64>, values: Vec<TrackValue>, interpolation: &str) -> Result<Self> {
        if !matches!(interpolation, "linear" | "step" | "ease-in" | "ease-out" | "ease-in-out") {
            return Err(KeystoneError::invalid(
                "interpolation must be 'linear', 'step', 'ease-in', 'ease-out' or 'ease-in-out'"));
        }
        if times.is_empty() {
            return Err(KeystoneError::invalid("a track needs at least one keyframe"));
        }
        if times.iter().any(|t| !t.is_finite() || *t < 0.0) {
            return Err(KeystoneError::invalid("keyframe times must be finite and non-negative"));
        }
        if times.windows(2).any(|pair| pair[1] <= pair[0]) {
            return Err(KeystoneError::invalid("keyframe times must be sorted"));
        }
        if times.len() != values.len() {
            return Err(KeystoneError::invalid("times and values must have equal length"));
        }
        let is_vec = matches!(values[0], TrackValue::Vec(_));
        if values.iter().any(|value| matches!(value, TrackValue::Vec(_)) != is_vec) {
            return Err(KeystoneError::invalid("track values must be all Vec3 or all Quat"));
        }
        for value in &values {
            match value {
                TrackValue::Vec(v) => { v.require_finite("track Vec3 values")?; }
                TrackValue::Quat(q) => { q.require_finite("track Quat values")?; }
            }
        }
        Ok(Self { times, values, interpolation: interpolation.to_string() })
    }

    pub fn vec(times: Vec<f64>, values: Vec<Vec3>) -> Result<Self> {
        Self::new(times, values.into_iter().map(TrackValue::Vec).collect(), "linear")
    }

    pub fn quat(times: Vec<f64>, values: Vec<Quat>) -> Result<Self> {
        Self::new(times, values.into_iter().map(TrackValue::Quat).collect(), "linear")
    }

    pub fn duration(&self) -> f64 { *self.times.last().unwrap_or(&0.0) }

    /// Remap a linear keyframe factor onto an eased curve, clamped to `[0, 1]`.
    fn eased_factor(&self, linear: f64) -> f64 {
        let factor = linear.clamp(0.0, 1.0);
        match self.interpolation.as_str() {
            "ease-in" => factor * factor,
            "ease-out" => factor * (2.0 - factor),
            "ease-in-out" => factor * factor * (3.0 - 2.0 * factor),
            _ => factor,
        }
    }

    pub fn sample(&self, time: f64) -> Result<TrackValue> {
        if !time.is_finite() { return Err(KeystoneError::invalid("sample time must be finite")); }
        let time = time.max(0.0);
        if time <= self.times[0] { return Ok(self.values[0]); }
        if time >= *self.times.last().unwrap() { return Ok(*self.values.last().unwrap()); }
        if self.interpolation == "step" {
            for index in (0..self.times.len()).rev() {
                if self.times[index] <= time { return Ok(self.values[index]); }
            }
            return Ok(self.values[0]);
        }
        for index in 0..self.times.len() - 1 {
            let (first, second) = (self.times[index], self.times[index + 1]);
            if first <= time && time <= second {
                let span = second - first;
                let factor = if span <= 0.0 { 0.0 } else { (time - first) / span };
                let factor = self.eased_factor(factor);
                return self.values[index].lerp(self.values[index + 1], factor);
            }
        }
        Ok(*self.values.last().unwrap())
    }

    pub fn to_json(&self) -> Value {
        let keys: Vec<Value> = self.times.iter().zip(&self.values).map(|(time, value)| {
            let mut item = match value.to_json() {
                Value::Object(map) => map,
                _ => Map::new(),
            };
            item.insert("t".to_string(), json!(time));
            Value::Object(item)
        }).collect();
        json!({"interpolation": self.interpolation, "keys": keys})
    }

    pub fn from_json(data: &Value) -> Result<Self> {
        let obj = data.as_object().ok_or_else(|| KeystoneError::invalid("track document must be a mapping"))?;
        let interpolation = obj.get("interpolation").and_then(Value::as_str).unwrap_or("linear");
        let raw = match obj.get("keys") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => items.clone(),
            _ => return Err(KeystoneError::invalid("track keys must be a list")),
        };
        let mut times = Vec::new();
        let mut values = Vec::new();
        for key in raw {
            let item = key.as_object().ok_or_else(|| KeystoneError::invalid("track key must be a mapping"))?;
            let time = item.get("t").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("track key must hold 't'"))?;
            if !time.is_finite() { return Err(KeystoneError::invalid("track key time must be finite")); }
            let value = if let Some(raw) = item.get("v") {
                let arr = raw.as_array().ok_or_else(|| KeystoneError::invalid("track key 'v' must have three values"))?;
                if arr.len() != 3 { return Err(KeystoneError::invalid("track key 'v' must have three values")); }
                let components: Result<Vec<f64>> = arr.iter().map(|v| v.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("track key 'v' must be numeric"))).collect();
                let components = components?;
                TrackValue::Vec(Vec3::new(components[0], components[1], components[2]))
            } else if let Some(raw) = item.get("q") {
                let arr = raw.as_array().ok_or_else(|| KeystoneError::invalid("track key 'q' must have four values"))?;
                if arr.len() != 4 { return Err(KeystoneError::invalid("track key 'q' must have four values")); }
                let c: Result<Vec<f64>> = arr.iter().map(|v| v.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("track key 'q' must be numeric"))).collect();
                let c = c?;
                TrackValue::Quat(Quat::new(c[3], c[0], c[1], c[2]))
            } else {
                return Err(KeystoneError::invalid("track key must hold 'v' or 'q'"));
            };
            times.push(time);
            values.push(value);
        }
        Self::new(times, values, interpolation)
    }
}

type NamedTracks = Vec<(String, Track)>;

/// A named set of per-node tracks sharing one duration.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationClip {
    pub name: String,
    pub position_tracks: NamedTracks,
    pub rotation_tracks: NamedTracks,
    pub scale_tracks: NamedTracks,
    pub events: Vec<(f64, String)>,
}

impl AnimationClip {
    pub fn new(
        name: &str, position_tracks: NamedTracks, rotation_tracks: NamedTracks,
        scale_tracks: NamedTracks, events: Vec<(f64, String)>,
    ) -> Result<Self> {
        if name.trim().is_empty() { return Err(KeystoneError::invalid("clip name must be a non-blank string")); }
        let mut events = events;
        for (time, label) in &events {
            if !time.is_finite() || *time < 0.0 {
                return Err(KeystoneError::invalid("event times must be finite and non-negative"));
            }
            if label.trim().is_empty() { return Err(KeystoneError::invalid("event names must be non-blank strings")); }
        }
        events.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let mut clip = Self { name: name.to_string(), position_tracks, rotation_tracks, scale_tracks, events };
        for (label, tracks, expect_vec) in [
            ("position", &mut clip.position_tracks, true),
            ("rotation", &mut clip.rotation_tracks, false),
            ("scale", &mut clip.scale_tracks, true),
        ] {
            let mut seen = BTreeSet::new();
            for (node_id, track) in tracks.iter() {
                if node_id.trim().is_empty() { return Err(KeystoneError::invalid("clip node ids must be non-blank strings")); }
                if !seen.insert(node_id.clone()) {
                    return Err(KeystoneError::invalid(format!("clip has duplicate {label} track for {node_id:?}")));
                }
                let is_vec = matches!(track.values.first(), Some(TrackValue::Vec(_)) | None);
                if is_vec != expect_vec {
                    return Err(KeystoneError::invalid(format!("{label} tracks must hold the right value type")));
                }
            }
            tracks.sort_by(|a, b| a.0.cmp(&b.0));
        }
        Ok(clip)
    }

    pub fn empty(name: &str) -> Result<Self> {
        Self::new(name, Vec::new(), Vec::new(), Vec::new(), Vec::new())
    }

    pub fn duration(&self) -> f64 {
        let mut longest: f64 = 0.0;
        for (_, track) in self.position_tracks.iter()
            .chain(&self.rotation_tracks).chain(&self.scale_tracks) {
            longest = longest.max(track.duration());
        }
        if self.position_tracks.is_empty() && self.rotation_tracks.is_empty() && self.scale_tracks.is_empty() {
            for (time, _) in &self.events { longest = longest.max(*time); }
        }
        longest
    }

    pub fn node_ids(&self) -> Vec<String> {
        let mut ids = BTreeSet::new();
        for (id, _) in self.position_tracks.iter().chain(&self.rotation_tracks).chain(&self.scale_tracks) {
            ids.insert(id.clone());
        }
        ids.into_iter().collect()
    }

    pub fn sample(&self, time: f64) -> Result<BTreeMap<String, Transform>> {
        if !time.is_finite() { return Err(KeystoneError::invalid("sample time must be finite")); }
        let time = time.max(0.0);
        let sample_tracks = |tracks: &NamedTracks| -> Result<BTreeMap<String, TrackValue>> {
            tracks.iter().map(|(id, track)| Ok((id.clone(), track.sample(time)?))).collect()
        };
        let positions = sample_tracks(&self.position_tracks)?;
        let rotations = sample_tracks(&self.rotation_tracks)?;
        let scales = sample_tracks(&self.scale_tracks)?;
        let mut pose = BTreeMap::new();
        for id in self.node_ids() {
            let position = match positions.get(&id) { Some(TrackValue::Vec(v)) => *v, _ => Vec3::ZERO };
            let rotation = match rotations.get(&id) { Some(TrackValue::Quat(q)) => *q, _ => Quat::IDENTITY };
            let scale = match scales.get(&id) { Some(TrackValue::Vec(v)) => *v, _ => Vec3::ONE };
            pose.insert(id, Transform::new(position, rotation, scale)?);
        }
        Ok(pose)
    }

    pub fn events_in_range(&self, start: f64, end: f64) -> Vec<String> {
        self.events.iter().filter(|(time, _)| *time > start && *time <= end)
            .map(|(_, label)| label.clone()).collect()
    }

    /// Return a copy whose tracks play on the given node ids.
    pub fn bind(&self, targets: &BTreeMap<String, String>, name: Option<&str>) -> Result<Self> {
        let known = self.node_ids();
        if let Some(source) = targets.keys().find(|source| !known.contains(source)) {
            return Err(KeystoneError::invalid(format!(
                "animation binding names tracks the clip does not animate: {source}"
            )));
        }
        let retarget = |tracks: &NamedTracks| -> NamedTracks {
            tracks.iter().map(|(id, track)| (targets.get(id).cloned().unwrap_or_else(|| id.clone()), track.clone())).collect()
        };
        Self::new(
            name.unwrap_or(&self.name),
            retarget(&self.position_tracks), retarget(&self.rotation_tracks),
            retarget(&self.scale_tracks), self.events.clone(),
        )
    }

    pub fn to_json(&self) -> Value {
        let pack = |tracks: &NamedTracks| -> Map<String, Value> {
            tracks.iter().map(|(id, track)| (id.clone(), track.to_json())).collect()
        };
        json!({
            "schema": 1,
            "name": self.name,
            "position": pack(&self.position_tracks),
            "rotation": pack(&self.rotation_tracks),
            "scale": pack(&self.scale_tracks),
            "events": self.events.iter().map(|(t, name)| json!({"t": t, "name": name})).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(data: &Value) -> Result<Self> {
        let obj = data.as_object().ok_or_else(|| KeystoneError::invalid("clip document must be a mapping"))?;
        let schema = obj.get("schema").and_then(Value::as_i64).unwrap_or(1);
        if schema != 1 { return Err(KeystoneError::invalid("unsupported animation clip schema")); }
        let unpack = |key: &str| -> Result<NamedTracks> {
            match obj.get(key) {
                None | Some(Value::Null) => Ok(Vec::new()),
                Some(Value::Object(map)) => map.iter()
                    .map(|(id, track)| Ok((id.clone(), Track::from_json(track)?))).collect(),
                _ => Err(KeystoneError::invalid("clip tracks must be a mapping")),
            }
        };
        let raw_events = match obj.get("events") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => items.clone(),
            _ => return Err(KeystoneError::invalid("clip events must be a list")),
        };
        let mut events = Vec::new();
        for item in raw_events {
            let event = item.as_object().ok_or_else(|| KeystoneError::invalid("clip event must be a mapping"))?;
            let time = event.get("t").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("clip event must be a mapping with 't' and 'name'"))?;
            let name = event.get("name").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("clip event must be a mapping with 't' and 'name'"))?;
            events.push((time, name.to_string()));
        }
        Self::new(
            obj.get("name").and_then(Value::as_str).unwrap_or("clip"),
            unpack("position")?, unpack("rotation")?, unpack("scale")?, events,
        )
    }
}

/// Blend two sampled poses; factor 0 returns `first`, 1 returns `second`.
pub fn blend_poses(
    first: &BTreeMap<String, Transform>, second: &BTreeMap<String, Transform>, factor: f64,
) -> Result<BTreeMap<String, Transform>> {
    if !factor.is_finite() { return Err(KeystoneError::invalid("blend factor must be finite")); }
    let factor = factor.clamp(0.0, 1.0);
    let ids: BTreeSet<String> = first.keys().chain(second.keys()).cloned().collect();
    let mut pose = BTreeMap::new();
    for id in ids {
        let a = first.get(&id).copied().unwrap_or(Transform::default());
        let b = second.get(&id).copied().unwrap_or(Transform::default());
        pose.insert(id, Transform::new(
            a.position.lerp(b.position, factor),
            a.rotation.slerp(b.rotation, factor)?,
            a.scale.lerp(b.scale, factor),
        )?);
    }
    Ok(pose)
}

/// Write sampled Transforms onto nodes by id or name; return updated ids.
pub fn apply_pose(
    scene: &mut Scene, pose: &BTreeMap<String, Transform>, mask: Option<&[&str]>,
) -> Result<Vec<String>> {
    if let Some(channels) = mask {
        for name in channels {
            if !matches!(*name, "position" | "rotation" | "scale") {
                return Err(KeystoneError::invalid(format!("pose mask has unknown channels: {name}")));
            }
        }
    }
    let keys: Vec<String> = scene.nodes().iter().map(|node| {
        if !node.id.is_empty() { node.id.clone() } else { node.name.clone() }
    }).collect();
    let mut updated = BTreeSet::new();
    for (key, transform) in pose {
        if key.trim().is_empty() { return Err(KeystoneError::invalid("pose keys must be non-blank strings")); }
        let Some(id) = keys.iter().find(|id| *id == key) else { continue; };
        let node = if let Some(node) = scene.find_mut(id) {
            Some(node)
        } else {
            scene.root.find_by_name_mut(id)
        };
        if let Some(node) = node {
            match mask {
                None => node.transform = *transform,
                Some(channels) => {
                    let current = node.transform;
                    node.transform = Transform::new(
                        if channels.contains(&"position") { transform.position } else { current.position },
                        if channels.contains(&"rotation") { transform.rotation } else { current.rotation },
                        if channels.contains(&"scale") { transform.scale } else { current.scale },
                    )?;
                }
            }
            updated.insert(id.clone());
        }
    }
    Ok(updated.into_iter().collect())
}

/// Deterministic playback: advance time, loop, blend and write Transforms.
pub struct AnimationController {
    pub clips: BTreeMap<String, AnimationClip>,
    pub current: String,
    pub time: f64,
    pub speed: f64,
    pub loop_enabled: bool,
    pub blending: bool,
    blend_from: BTreeMap<String, Transform>,
    blend_to: String,
    blend_duration: f64,
    blend_elapsed: f64,
    fresh_start: bool,
    pose_provider: Option<Box<dyn Fn(f64) -> Result<BTreeMap<String, Transform>>>>,
    wrap_duration: Option<Box<dyn Fn() -> f64>>,
}

impl Default for AnimationController {
    fn default() -> Self {
        Self {
            clips: BTreeMap::new(), current: String::new(), time: 0.0, speed: 1.0,
            loop_enabled: true, blending: false, blend_from: BTreeMap::new(),
            blend_to: String::new(), blend_duration: 0.0, blend_elapsed: 0.0,
            fresh_start: true, pose_provider: None, wrap_duration: None,
        }
    }
}

impl AnimationController {
    pub fn new() -> Self { Self::default() }

    /// Let a caller-supplied sampler own the pose and the loop length.
    pub fn set_pose_provider(
        &mut self,
        pose: Option<Box<dyn Fn(f64) -> Result<BTreeMap<String, Transform>>>>,
        wrap: Option<Box<dyn Fn() -> f64>>,
    ) {
        self.wrap_duration = if pose.is_some() { wrap } else { None };
        self.pose_provider = pose;
    }

    pub fn add(&mut self, clip: AnimationClip) {
        let name = clip.name.clone();
        if self.current.is_empty() { self.current = name.clone(); }
        self.clips.insert(name, clip);
    }

    pub fn play(&mut self, name: &str, restart: bool) -> Result<()> {
        if !self.clips.contains_key(name) {
            return Err(KeystoneError::invalid(format!("unknown animation clip {name:?}")));
        }
        self.current = name.to_string();
        self.blending = false;
        self.blend_from.clear();
        self.blend_to.clear();
        self.pose_provider = None;
        self.wrap_duration = None;
        if restart { self.time = 0.0; self.fresh_start = true; }
        Ok(())
    }

    pub fn crossfade(&mut self, name: &str, duration: f64) -> Result<()> {
        if !self.clips.contains_key(name) {
            return Err(KeystoneError::invalid(format!("unknown animation clip {name:?}")));
        }
        if !duration.is_finite() || duration < 0.0 {
            return Err(KeystoneError::invalid("crossfade duration must be finite and non-negative"));
        }
        let has_current = !self.current.is_empty() && self.clips.contains_key(&self.current);
        if !has_current || duration == 0.0 { return self.play(name, true); }
        let moment = self.moment();
        let current_clip = self.clips[&self.current].clone();
        let source = if self.blending && self.blend_duration > 0.0 {
            let factor = (self.blend_elapsed / self.blend_duration).min(1.0);
            blend_poses(&self.blend_from, &self.pose_at(moment, &current_clip)?, factor)?
        } else {
            self.pose_at(moment, &current_clip)?
        };
        self.blend_from = source;
        self.blend_to = name.to_string();
        self.blend_duration = duration;
        self.blend_elapsed = 0.0;
        self.blending = true;
        self.current = name.to_string();
        self.time = 0.0;
        self.fresh_start = true;
        Ok(())
    }

    fn moment(&self) -> f64 {
        let Some(clip) = self.clips.get(&self.current) else { return 0.0; };
        let duration = self.wrap_duration.as_ref().map(|f| f()).unwrap_or_else(|| clip.duration());
        if duration > 0.0 && self.loop_enabled { self.time.rem_euclid(duration) }
        else { self.time.min(duration) }
    }

    fn pose_at(&self, moment: f64, clip: &AnimationClip) -> Result<BTreeMap<String, Transform>> {
        match &self.pose_provider {
            Some(provider) => provider(moment),
            None => clip.sample(moment),
        }
    }

    pub fn advance(&mut self, dt: f64) -> Result<BTreeMap<String, Transform>> {
        let (pose, _) = self.advance_with_events(dt)?;
        Ok(pose)
    }

    pub fn advance_with_events(&mut self, dt: f64) -> Result<(BTreeMap<String, Transform>, Vec<String>)> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(KeystoneError::invalid("dt must be finite and non-negative"));
        }
        if self.current.is_empty() || !self.clips.contains_key(&self.current) {
            return Ok((BTreeMap::new(), Vec::new()));
        }
        let clip = self.clips[&self.current].clone();
        let duration = clip.duration();
        let previous = self.moment();
        let distance = dt * self.speed;
        let first_step = self.fresh_start && distance > 0.0;
        self.time += distance;
        if distance > 0.0 { self.fresh_start = false; }
        let moment = self.moment();
        let fired = if duration > 0.0 && self.loop_enabled && distance > 0.0 && previous + distance >= duration {
            let mut events = clip.events_in_range(previous, duration);
            events.extend(clip.events_in_range(-1.0, moment));
            events
        } else if duration > 0.0 && self.loop_enabled && distance < 0.0 && previous + distance < 0.0 {
            let mut events = clip.events_in_range(moment, duration);
            events.extend(clip.events_in_range(-1.0, previous));
            events
        } else if distance < 0.0 {
            clip.events_in_range(moment, previous)
        } else if first_step {
            clip.events_in_range(-1.0, moment)
        } else {
            clip.events_in_range(previous, moment)
        };
        let mut pose = self.pose_at(moment, &clip)?;
        if self.blending {
            self.blend_elapsed += dt;
            let factor = if self.blend_duration <= 0.0 { 1.0 }
                else { (self.blend_elapsed / self.blend_duration).min(1.0) };
            if !self.blend_from.is_empty() { pose = blend_poses(&self.blend_from, &pose, factor)?; }
            if factor >= 1.0 {
                self.blending = false;
                self.blend_from.clear();
            }
        }
        Ok((pose, fired))
    }

    pub fn report(&self) -> Value {
        let r = |v: f64| (v * 1e4).round() / 1e4;
        json!({
            "schema": 1,
            "clips": self.clips.keys().collect::<Vec<_>>(),
            "current": self.current,
            "time": r(self.time),
            "speed": self.speed,
            "loop": self.loop_enabled,
            "blending": self.blending,
            "blend_to": if self.blending { Value::String(self.blend_to.clone()) } else { Value::Null },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Node;

    fn sample_clip() -> AnimationClip {
        AnimationClip::new(
            "move",
            vec![("cube".to_string(), Track::vec(vec![0.0, 1.0], vec![Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)]).unwrap())],
            vec![("cube".to_string(), Track::quat(vec![0.0], vec![Quat::IDENTITY]).unwrap())],
            vec![],
            vec![(0.5, "half".to_string())],
        ).unwrap()
    }

    #[test]
    fn track_sampling_linear_and_step() {
        let track = Track::vec(vec![0.0, 2.0], vec![Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)]).unwrap();
        assert_eq!(track.sample(1.0).unwrap(), TrackValue::Vec(Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(track.sample(-1.0).unwrap(), TrackValue::Vec(Vec3::ZERO));
        let mut step = Track::vec(vec![0.0, 2.0], vec![Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)]).unwrap();
        step.interpolation = "step".to_string();
        assert_eq!(step.sample(1.0).unwrap(), TrackValue::Vec(Vec3::ZERO));
    }

    #[test]
    fn clip_json_round_trip_and_binding() {
        let clip = sample_clip();
        assert_eq!(clip.duration(), 1.0);
        assert_eq!(clip.node_ids(), vec!["cube"]);
        assert!(AnimationClip::from_json(&clip.to_json()).unwrap() == clip);
        let targets = BTreeMap::from([("cube".to_string(), "enemy-07".to_string())]);
        let bound = clip.bind(&targets, Some("move@enemy-07")).unwrap();
        assert_eq!(bound.node_ids(), vec!["enemy-07"]);
        assert!(clip.bind(&BTreeMap::from([("nope".to_string(), "x".to_string())]), None).is_err());
    }

    #[test]
    fn controller_loops_and_crossfades() {
        let mut controller = AnimationController::new();
        controller.add(sample_clip());
        let pose = controller.advance(0.5).unwrap();
        assert_eq!(pose["cube"].position, Vec3::new(1.0, 0.0, 0.0));
        let (pose, events) = controller.advance_with_events(0.5).unwrap();
        // The loop wraps at duration 1.0, so time 1.0 samples the first key.
        assert_eq!(pose["cube"].position, Vec3::ZERO);
        assert!(events.is_empty());
        controller.crossfade("move", 0.5).unwrap();
        assert!(controller.blending);
        let _ = controller.advance(0.5).unwrap();
        assert!(!controller.blending);
    }

    #[test]
    fn apply_pose_respects_channel_mask() {
        let mut scene = Scene::new("demo");
        let mut node = Node::new("cube");
        node.transform = Transform::with_position(Vec3::new(9.0, 0.0, 0.0)).unwrap();
        scene.add(node).unwrap();
        let mut pose = BTreeMap::new();
        pose.insert("cube".to_string(), Transform::new(
            Vec3::new(1.0, 1.0, 1.0), Quat::from_axis_angle(Vec3::UP, 0.5).unwrap(), Vec3::ONE,
        ).unwrap());
        let updated = apply_pose(&mut scene, &pose, Some(&["rotation"])).unwrap();
        assert_eq!(updated, vec!["cube"]);
        assert_eq!(scene.root.find_by_name("cube").unwrap().transform.position, Vec3::new(9.0, 0.0, 0.0));
        assert_ne!(scene.root.find_by_name("cube").unwrap().transform.rotation, Quat::IDENTITY);
    }
}
