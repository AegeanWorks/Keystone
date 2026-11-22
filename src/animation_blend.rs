//! Deterministic 1D and 2D animation blend spaces.
//! Port of `keystone.animation_blend`.

use crate::animation::{blend_poses, AnimationClip};
use crate::error::{KeystoneError, Result};
use crate::scene::Transform;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn finite(label: &str, value: f64) -> Result<f64> {
    if !value.is_finite() {
        return Err(KeystoneError::invalid(format!("{label} must be a finite number")));
    }
    Ok(value)
}

fn check_schema(value: &Value) -> Result<()> {
    let schema = value.get("schema").and_then(Value::as_i64).unwrap_or(1);
    if schema != 1 { return Err(KeystoneError::invalid("unsupported animation blend space schema")); }
    Ok(())
}

fn check_keys(obj: &serde_json::Map<String, Value>, allowed: &[&str], label: &str) -> Result<()> {
    if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(KeystoneError::invalid(format!("{label} has unknown fields: {key}")));
    }
    Ok(())
}

/// One clip anchored at a scalar threshold.
#[derive(Debug, Clone, PartialEq)]
pub struct BlendSample {
    pub clip: AnimationClip,
    pub threshold: f64,
}

impl BlendSample {
    pub fn new(clip: AnimationClip, threshold: f64) -> Result<Self> {
        finite("blend sample threshold", threshold)?;
        Ok(Self { clip, threshold })
    }

    pub fn to_json(&self) -> Value {
        json!({"clip": self.clip.to_json(), "threshold": self.threshold})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("blend sample must be a JSON object"))?;
        check_keys(obj, &["clip", "threshold"], "blend sample")?;
        let clip = AnimationClip::from_json(obj.get("clip")
            .ok_or_else(|| KeystoneError::invalid("blend sample needs a clip"))?)?;
        let threshold = match obj.get("threshold") {
            None => 0.0,
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            _ => return Err(KeystoneError::invalid("blend sample threshold must be a number")),
        };
        Self::new(clip, threshold)
    }
}

/// Ordered clips blended by one finite scalar parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct BlendSpace1D {
    pub samples: Vec<BlendSample>,
}

impl BlendSpace1D {
    pub fn new(samples: Vec<BlendSample>) -> Result<Self> {
        if samples.is_empty() { return Err(KeystoneError::invalid("blend space needs at least one sample")); }
        let mut samples = samples;
        samples.sort_by(|a, b| a.threshold.total_cmp(&b.threshold));
        for pair in samples.windows(2) {
            if pair[0].threshold == pair[1].threshold {
                return Err(KeystoneError::invalid("blend space thresholds must be unique"));
            }
        }
        Ok(Self { samples })
    }

    pub fn thresholds(&self) -> Vec<f64> {
        self.samples.iter().map(|sample| sample.threshold).collect()
    }

    pub fn duration(&self) -> f64 {
        self.samples.iter().map(|sample| sample.clip.duration()).fold(0.0f64, f64::max)
    }

    /// A blended pose for one scalar parameter and clip time.
    pub fn sample(&self, parameter: f64, time: f64) -> Result<BTreeMap<String, Transform>> {
        let value = finite("blend parameter", parameter)?;
        let at = finite("blend sample time", time)?.max(0.0);
        let first = &self.samples[0];
        let last = self.samples.last().unwrap();
        if value <= first.threshold { return first.clip.sample(at); }
        if value >= last.threshold { return last.clip.sample(at); }
        for pair in self.samples.windows(2) {
            let (left, right) = (&pair[0], &pair[1]);
            if left.threshold <= value && value <= right.threshold {
                let span = right.threshold - left.threshold;
                let factor = if span == 0.0 { 0.0 } else { (value - left.threshold) / span };
                return blend_poses(&left.clip.sample(at)?, &right.clip.sample(at)?, factor);
            }
        }
        last.clip.sample(at)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "samples": self.samples.iter().map(BlendSample::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("blend space must be a JSON object"))?;
        check_schema(value)?;
        check_keys(obj, &["schema", "samples"], "blend space")?;
        let raw = match obj.get("samples") {
            Some(Value::Array(items)) if !items.is_empty() => items,
            _ => return Err(KeystoneError::invalid("blend space samples must be a non-empty list")),
        };
        Self::new(raw.iter().map(BlendSample::from_json).collect::<Result<Vec<_>>>()?)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "samples": self.samples.iter().map(|s| json!({
                "clip": s.clip.name,
                "threshold": s.threshold,
                "duration": s.clip.duration(),
            })).collect::<Vec<_>>(),
            "thresholds": self.thresholds(),
            "duration": self.duration(),
        })
    }
}

/// One clip anchored at a point in a two-parameter plane.
#[derive(Debug, Clone, PartialEq)]
pub struct BlendSample2D {
    pub clip: AnimationClip,
    pub x: f64,
    pub y: f64,
}

impl BlendSample2D {
    pub fn new(clip: AnimationClip, x: f64, y: f64) -> Result<Self> {
        finite("blend sample x", x)?;
        finite("blend sample y", y)?;
        Ok(Self { clip, x, y })
    }

    pub fn to_json(&self) -> Value {
        json!({"clip": self.clip.to_json(), "x": self.x, "y": self.y})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("2D blend sample must be a JSON object"))?;
        check_keys(obj, &["clip", "x", "y"], "2D blend sample")?;
        let clip = AnimationClip::from_json(obj.get("clip")
            .ok_or_else(|| KeystoneError::invalid("2D blend sample needs a clip"))?)?;
        let number = |key: &str, default: f64| -> Result<f64> {
            match obj.get(key) {
                None => Ok(default),
                Some(Value::Number(n)) => n.as_f64().ok_or_else(|| KeystoneError::invalid(format!("blend sample {key} must be a number"))),
                _ => Err(KeystoneError::invalid(format!("blend sample {key} must be a number"))),
            }
        };
        Self::new(clip, number("x", 0.0)?, number("y", 0.0)?)
    }
}

fn cell(axis: &[f64], value: f64) -> (usize, usize, f64) {
    if axis.len() == 1 { return (0, 0, 0.0); }
    for index in 0..axis.len() - 1 {
        if axis[index] <= value && value <= axis[index + 1] {
            let span = axis[index + 1] - axis[index];
            return (index, index + 1, if span == 0.0 { 0.0 } else { (value - axis[index]) / span });
        }
    }
    let last = axis.len() - 1;
    (last, last, 0.0)
}

/// A complete rectangular grid of clips blended bilinearly.
#[derive(Debug, Clone, PartialEq)]
pub struct BlendSpace2D {
    pub samples: Vec<BlendSample2D>,
}

impl BlendSpace2D {
    pub fn new(samples: Vec<BlendSample2D>) -> Result<Self> {
        if samples.is_empty() { return Err(KeystoneError::invalid("2D blend space needs at least one sample")); }
        let mut coords = std::collections::BTreeSet::new();
        for sample in &samples {
            if !coords.insert((sample.x.to_bits(), sample.y.to_bits())) {
                return Err(KeystoneError::invalid("2D blend space coordinates must be unique"));
            }
        }
        let xs = Self::axis(&samples, true);
        let ys = Self::axis(&samples, false);
        if samples.len() != xs.len() * ys.len() {
            return Err(KeystoneError::invalid(format!(
                "2D blend space samples must form a complete rectangular grid; got {} samples for {}x{} coordinates",
                samples.len(), xs.len(), ys.len()
            )));
        }
        let mut ordered = Vec::with_capacity(samples.len());
        for x in &xs {
            for y in &ys {
                let sample = samples.iter().find(|s| s.x == *x && s.y == *y)
                    .ok_or_else(|| KeystoneError::invalid(format!("missing ({x}, {y})")))?;
                ordered.push(sample.clone());
            }
        }
        Ok(Self { samples: ordered })
    }

    fn axis(samples: &[BlendSample2D], x_axis: bool) -> Vec<f64> {
        let mut values: Vec<f64> = samples.iter()
            .map(|s| if x_axis { s.x } else { s.y }).collect();
        values.sort_by(|a, b| a.total_cmp(b));
        values.dedup_by(|a, b| *a == *b);
        values
    }

    pub fn xs(&self) -> Vec<f64> { Self::axis(&self.samples, true) }
    pub fn ys(&self) -> Vec<f64> { Self::axis(&self.samples, false) }

    pub fn duration(&self) -> f64 {
        self.samples.iter().map(|s| s.clip.duration()).fold(0.0f64, f64::max)
    }

    pub fn sample(&self, x_parameter: f64, y_parameter: f64, time: f64) -> Result<BTreeMap<String, Transform>> {
        let x_value = finite("blend x parameter", x_parameter)?;
        let y_value = finite("blend y parameter", y_parameter)?;
        let at = finite("blend sample time", time)?.max(0.0);
        let xs = self.xs();
        let ys = self.ys();
        if xs.len() == 1 && ys.len() == 1 { return self.samples[0].clip.sample(at); }
        let clamped_x = x_value.clamp(xs[0], *xs.last().unwrap());
        let clamped_y = y_value.clamp(ys[0], *ys.last().unwrap());
        let (x0, x1, fx) = cell(&xs, clamped_x);
        let (y0, y1, fy) = cell(&ys, clamped_y);
        let width = ys.len();
        let bottom_left = self.samples[x0 * width + y0].clip.sample(at)?;
        let bottom_right = self.samples[x1 * width + y0].clip.sample(at)?;
        let top_left = self.samples[x0 * width + y1].clip.sample(at)?;
        let top_right = self.samples[x1 * width + y1].clip.sample(at)?;
        let bottom = blend_poses(&bottom_left, &bottom_right, fx)?;
        let top = blend_poses(&top_left, &top_right, fx)?;
        blend_poses(&bottom, &top, fy)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "samples": self.samples.iter().map(BlendSample2D::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("2D blend space must be a JSON object"))?;
        check_schema(value)?;
        check_keys(obj, &["schema", "samples"], "2D blend space")?;
        let raw = match obj.get("samples") {
            Some(Value::Array(items)) if !items.is_empty() => items,
            _ => return Err(KeystoneError::invalid("2D blend space samples must be a non-empty list")),
        };
        Self::new(raw.iter().map(BlendSample2D::from_json).collect::<Result<Vec<_>>>()?)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "xs": self.xs(),
            "ys": self.ys(),
            "samples": self.samples.iter().map(|s| json!({
                "clip": s.clip.name, "x": s.x, "y": s.y, "duration": s.clip.duration(),
            })).collect::<Vec<_>>(),
            "duration": self.duration(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Track;
    use crate::math3d::Vec3;

    fn clip(name: &str, x: f64) -> AnimationClip {
        AnimationClip::new(
            name,
            vec![("n".to_string(), Track::vec(vec![0.0], vec![Vec3::new(x, 0.0, 0.0)]).unwrap())],
            vec![], vec![], vec![],
        ).unwrap()
    }

    #[test]
    fn blend_space_1d_clamps_and_interpolates() {
        let space = BlendSpace1D::new(vec![
            BlendSample::new(clip("slow", 0.0), 0.0).unwrap(),
            BlendSample::new(clip("fast", 10.0), 10.0).unwrap(),
        ]).unwrap();
        assert_eq!(space.thresholds(), vec![0.0, 10.0]);
        assert_eq!(space.sample(-1.0, 0.0).unwrap()["n"].position, Vec3::ZERO);
        assert_eq!(space.sample(11.0, 0.0).unwrap()["n"].position, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(space.sample(5.0, 0.0).unwrap()["n"].position, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(BlendSpace1D::from_json(&space.to_json()).unwrap(), space);
        assert_eq!(space.report()["duration"], 0.0);
    }

    #[test]
    fn blend_space_2d_is_bilinear() {
        let samples = vec![
            BlendSample2D::new(clip("a", 0.0), 0.0, 0.0).unwrap(),
            BlendSample2D::new(clip("b", 1.0), 0.0, 1.0).unwrap(),
            BlendSample2D::new(clip("c", 2.0), 1.0, 0.0).unwrap(),
            BlendSample2D::new(clip("d", 3.0), 1.0, 1.0).unwrap(),
        ];
        let space = BlendSpace2D::new(samples.clone()).unwrap();
        assert_eq!(space.xs(), vec![0.0, 1.0]);
        assert_eq!(space.ys(), vec![0.0, 1.0]);
        assert_eq!(space.sample(0.5, 0.0, 0.0).unwrap()["n"].position, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(space.sample(0.5, 1.0, 0.0).unwrap()["n"].position, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(BlendSpace2D::from_json(&space.to_json()).unwrap(), space);
        let mut one = samples.clone();
        one.truncate(1);
        assert!(BlendSpace2D::new(one).is_ok());
    }

    #[test]
    fn validation() {
        assert!(BlendSpace1D::new(vec![]).is_err());
        assert!(BlendSpace1D::new(vec![
            BlendSample::new(clip("a", 0.0), 1.0).unwrap(),
            BlendSample::new(clip("b", 1.0), 1.0).unwrap(),
        ]).is_err());
        assert!(BlendSpace2D::new(vec![
            BlendSample2D::new(clip("a", 0.0), 0.0, 0.0).unwrap(),
            BlendSample2D::new(clip("b", 1.0), 1.0, 1.0).unwrap(),
        ]).is_err());
    }
}
