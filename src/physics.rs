//! Generic collision primitives and ray queries (port of `keystone.physics`).

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;

/// A ray with finite origin/direction and a non-negative max distance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
    pub t_max: f64,
}

impl Ray {
    pub fn new(origin: Vec3, direction: Vec3, t_max: f64) -> Result<Self> {
        let values = [origin.x, origin.y, origin.z, direction.x, direction.y, direction.z];
        if !values.iter().all(|v| v.is_finite()) {
            return Err(KeystoneError::invalid("ray origin and direction must be finite"));
        }
        if direction.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("ray direction must be non-zero"));
        }
        if t_max.is_nan() || t_max < 0.0 {
            return Err(KeystoneError::invalid("ray t_max must be non-negative"));
        }
        Ok(Self { origin, direction, t_max })
    }
}

/// An axis-aligned bounding box described by center and non-negative half extents.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AABB {
    pub center: Vec3,
    pub half_extents: Vec3,
}

impl AABB {
    pub fn new(center: Vec3, half_extents: Vec3) -> Result<Self> {
        center.require_finite("AABB center")?;
        half_extents.require_finite("AABB half extents")?;
        if half_extents.x < 0.0 || half_extents.y < 0.0 || half_extents.z < 0.0 {
            return Err(KeystoneError::invalid("AABB half extents must be non-negative"));
        }
        Ok(Self { center, half_extents })
    }

    pub fn low(self) -> Vec3 { self.center - self.half_extents }
    pub fn high(self) -> Vec3 { self.center + self.half_extents }

    pub fn contains(self, point: Vec3) -> bool {
        (point.x - self.center.x).abs() <= self.half_extents.x
            && (point.y - self.center.y).abs() <= self.half_extents.y
            && (point.z - self.center.z).abs() <= self.half_extents.z
    }

    pub fn overlaps(self, other: AABB) -> bool { aabb_overlap(self, other) }

    /// Distance along `ray` to the first AABB face hit, or `None`.
    pub fn ray_hit(self, ray: Ray) -> Option<f64> {
        let mut t_min = 0.0f64;
        let mut t_max = ray.t_max;
        let low = self.low().as_array();
        let high = self.high().as_array();
        let origin = ray.origin.as_array();
        let direction = ray.direction.as_array();
        for axis in 0..3 {
            if direction[axis].abs() < 1e-12 {
                if origin[axis] < low[axis] || origin[axis] > high[axis] {
                    return None;
                }
                continue;
            }
            let inverse = 1.0 / direction[axis];
            let mut near = (low[axis] - origin[axis]) * inverse;
            let mut far = (high[axis] - origin[axis]) * inverse;
            if near > far { std::mem::swap(&mut near, &mut far); }
            t_min = t_min.max(near);
            t_max = t_max.min(far);
            if t_min > t_max { return None; }
        }
        Some(t_min)
    }
}

/// A sphere with a non-negative radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sphere {
    pub center: Vec3,
    pub radius: f64,
}

impl Sphere {
    pub fn new(center: Vec3, radius: f64) -> Result<Self> {
        center.require_finite("sphere center")?;
        if !radius.is_finite() || radius < 0.0 {
            return Err(KeystoneError::invalid("sphere radius must be non-negative and finite"));
        }
        Ok(Self { center, radius })
    }
}

/// A ray hit against a keyed collider.
#[derive(Debug, Clone, PartialEq)]
pub struct RayHit {
    pub key: String,
    pub box_: AABB,
    pub distance: f64,
}

/// Nearest positive world-space hit distance against one AABB, or `None`.
pub fn ray_aabb(ray: Ray, box_: AABB) -> Option<f64> {
    let length = ray.direction.length();
    let direction = ray.direction / length;
    let mut t_min = f64::NEG_INFINITY;
    let mut t_max = f64::INFINITY;
    for axis in 0..3 {
        let origin = ray.origin.as_array()[axis];
        let dir = direction.as_array()[axis];
        let center = box_.center.as_array()[axis];
        let half = box_.half_extents.as_array()[axis];
        let (low, high) = (center - half, center + half);
        if dir.abs() < 1e-12 {
            if origin < low || origin > high { return None; }
            continue;
        }
        let mut t1 = (low - origin) / dir;
        let mut t2 = (high - origin) / dir;
        if t1 > t2 { std::mem::swap(&mut t1, &mut t2); }
        t_min = t_min.max(t1);
        t_max = t_max.min(t2);
        if t_min > t_max { return None; }
    }
    if t_max < 0.0 || t_min > ray.t_max { return None; }
    Some(t_min.max(0.0))
}

/// Nearest AABB hit among keyed colliders, with `(distance, key)` tie-breaking.
pub fn raycast(ray: Ray, colliders: &[(String, AABB)]) -> Option<RayHit> {
    let mut best: Option<RayHit> = None;
    for (key, box_) in colliders {
        let Some(distance) = ray_aabb(ray, *box_) else { continue; };
        let better = match &best {
            None => true,
            Some(hit) => (distance, key.as_str()) < (hit.distance, hit.key.as_str()),
        };
        if better {
            best = Some(RayHit { key: key.clone(), box_: *box_, distance });
        }
    }
    best
}

pub fn aabb_overlap(first: AABB, second: AABB) -> bool {
    (first.center.x - second.center.x).abs() <= first.half_extents.x + second.half_extents.x
        && (first.center.y - second.center.y).abs() <= first.half_extents.y + second.half_extents.y
        && (first.center.z - second.center.z).abs() <= first.half_extents.z + second.half_extents.z
}

pub fn sphere_aabb_overlap(sphere: Sphere, box_: AABB) -> bool {
    let low = box_.low();
    let high = box_.high();
    let closest = Vec3::new(
        sphere.center.x.clamp(low.x, high.x),
        sphere.center.y.clamp(low.y, high.y),
        sphere.center.z.clamp(low.z, high.z),
    );
    (closest - sphere.center).length_squared() < sphere.radius * sphere.radius
}

/// Push a sphere out of an AABB along the shallowest axis.
pub fn resolve_sphere_aabb(sphere: Sphere, box_: AABB) -> Vec3 {
    if !sphere_aabb_overlap(sphere, box_) {
        return sphere.center;
    }
    let low = box_.low().as_array();
    let high = box_.high().as_array();
    let c = sphere.center.as_array();
    let r = sphere.radius;
    // Mirror Python: choose the nearest of the six face placements, in a
    // fixed order so ties are deterministic.
    let mut candidates: Vec<(f64, Vec3)> = Vec::with_capacity(6);
    candidates.push((((low[0] - r) - c[0]).abs(), Vec3::new(low[0] - r, c[1], c[2])));
    candidates.push((((high[0] + r) - c[0]).abs(), Vec3::new(high[0] + r, c[1], c[2])));
    candidates.push((((low[1] - r) - c[1]).abs(), Vec3::new(c[0], low[1] - r, c[2])));
    candidates.push((((high[1] + r) - c[1]).abs(), Vec3::new(c[0], high[1] + r, c[2])));
    candidates.push((((low[2] - r) - c[2]).abs(), Vec3::new(c[0], c[1], low[2] - r)));
    candidates.push((((high[2] + r) - c[2]).abs(), Vec3::new(c[0], c[1], high[2] + r)));
    let mut best = 0usize;
    for index in 1..candidates.len() {
        if candidates[index].0 < candidates[best].0 { best = index; }
    }
    candidates[best].1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aabb_overlap_and_containment() {
        let a = AABB::new(Vec3::ZERO, Vec3::ONE).unwrap();
        let b = AABB::new(Vec3::new(1.5, 0.0, 0.0), Vec3::ONE).unwrap();
        assert!(aabb_overlap(a, b));
        assert!(!aabb_overlap(a, AABB::new(Vec3::new(3.0, 0.0, 0.0), Vec3::ONE).unwrap()));
        assert!(a.contains(Vec3::new(0.5, 0.5, 0.5)));
        assert!(!a.contains(Vec3::new(1.5, 0.0, 0.0)));
    }

    #[test]
    fn ray_hit_and_sphere_resolution() {
        let ray = Ray::new(Vec3::new(-2.0, 0.0, 0.0), Vec3::RIGHT, 10.0).unwrap();
        let box_ = AABB::new(Vec3::ZERO, Vec3::ONE).unwrap();
        assert_eq!(box_.ray_hit(ray), Some(1.0));
        let miss = Ray::new(Vec3::new(-2.0, 4.0, 0.0), Vec3::RIGHT, 10.0).unwrap();
        assert_eq!(box_.ray_hit(miss), None);

        let sphere = Sphere::new(Vec3::new(0.5, 0.0, 0.0), 1.0).unwrap();
        assert!(sphere_aabb_overlap(sphere, box_));
        let pushed = resolve_sphere_aabb(sphere, box_);
        assert!(pushed.x >= 2.0 - 1e-9);
    }

    #[test]
    fn validation() {
        assert!(AABB::new(Vec3::ZERO, Vec3::new(-1.0, 0.0, 0.0)).is_err());
        assert!(Ray::new(Vec3::ZERO, Vec3::ZERO, 1.0).is_err());
        assert!(Sphere::new(Vec3::ZERO, -1.0).is_err());
    }
}
