//! Column-major 3D math primitives shared by the scene, camera and GPU layers.
//!
//! Port of `keystone.math3d`. All types are immutable value types (Rust `Copy`)
//! so they are cheap to pass by value and safe to share across threads.

use crate::error::{KeystoneError, Result};

/// An immutable 3-component vector with the usual right-handed operations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    pub const ONE: Vec3 = Vec3 { x: 1.0, y: 1.0, z: 1.0 };
    pub const UP: Vec3 = Vec3 { x: 0.0, y: 1.0, z: 0.0 };
    pub const RIGHT: Vec3 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
    pub const FORWARD: Vec3 = Vec3 { x: 0.0, y: 0.0, z: -1.0 };

    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, other: Vec3) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Vec3) -> Vec3 {
        Vec3::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn length(self) -> f64 {
        self.length_squared().sqrt()
    }

    pub fn length_squared(self) -> f64 {
        self.dot(self)
    }

    /// Return the unit vector, or the zero vector for a (near-)zero input.
    pub fn normalized(self) -> Vec3 {
        let length = self.length();
        if length > 1e-12 { self / length } else { Vec3::ZERO }
    }

    pub fn lerp(self, other: Vec3, t: f64) -> Vec3 {
        self + (other - self) * t
    }

    /// Require every component to be finite (the Python constructors reject NaN).
    pub fn require_finite(self, label: &str) -> Result<Self> {
        if !self.x.is_finite() || !self.y.is_finite() || !self.z.is_finite() {
            return Err(KeystoneError::invalid(format!("{label} must contain finite components")));
        }
        Ok(self)
    }

    pub fn as_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }
}

impl std::ops::Add for Vec3 {
    type Output = Vec3;
    fn add(self, rhs: Vec3) -> Vec3 {
        Vec3::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl std::ops::Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, rhs: Vec3) -> Vec3 {
        Vec3::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl std::ops::Mul<f64> for Vec3 {
    type Output = Vec3;
    fn mul(self, rhs: f64) -> Vec3 {
        Vec3::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

impl std::ops::Mul<Vec3> for f64 {
    type Output = Vec3;
    fn mul(self, rhs: Vec3) -> Vec3 {
        rhs * self
    }
}

impl std::ops::Div<f64> for Vec3 {
    type Output = Vec3;
    fn div(self, rhs: f64) -> Vec3 {
        Vec3::new(self.x / rhs, self.y / rhs, self.z / rhs)
    }
}

impl std::ops::Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        Vec3::new(-self.x, -self.y, -self.z)
    }
}

/// A 3x3 matrix stored column-major, used for normal transformation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat3 {
    pub m: [f64; 9],
}

impl Mat3 {
    pub const IDENTITY: Self = Self {
        m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
    };

    pub fn new(m: [f64; 9]) -> Self { Self { m } }

    pub fn transpose(&self) -> Self {
        let m = &self.m;
        Self::new([
            m[0], m[3], m[6],
            m[1], m[4], m[7],
            m[2], m[5], m[8],
        ])
    }

    pub fn determinant(&self) -> f64 {
        let m = &self.m;
        let (a, b, c) = (m[0], m[3], m[6]);
        let (d, e, f) = (m[1], m[4], m[7]);
        let (g, h, i) = (m[2], m[5], m[8]);
        a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
    }

    /// Inverse of the linear part; returns `None` for a singular matrix.
    pub fn inverse(&self) -> Option<Self> {
        let m = &self.m;
        let (a, b, c) = (m[0], m[3], m[6]);
        let (d, e, f) = (m[1], m[4], m[7]);
        let (g, h, i) = (m[2], m[5], m[8]);
        let determinant = self.determinant();
        if determinant.abs() < 1e-12 { return None; }
        let inv = 1.0 / determinant;
        // Adjugate rows, converted back to column-major storage.
        Some(Self::new([
            (e * i - f * h) * inv, (c * h - b * i) * inv, (b * f - c * e) * inv,
            (f * g - d * i) * inv, (a * i - c * g) * inv, (c * d - a * f) * inv,
            (d * h - e * g) * inv, (b * g - a * h) * inv, (a * e - b * d) * inv,
        ]))
    }

    /// Inverse-transpose: the correct normal transform under non-uniform scale.
    pub fn normal_matrix(&self) -> Option<Self> {
        self.inverse().map(|matrix| matrix.transpose())
    }

    pub fn transform_direction(&self, direction: Vec3) -> Vec3 {
        let m = &self.m;
        Vec3::new(
            m[0] * direction.x + m[3] * direction.y + m[6] * direction.z,
            m[1] * direction.x + m[4] * direction.y + m[7] * direction.z,
            m[2] * direction.x + m[5] * direction.y + m[8] * direction.z,
        )
    }
}

/// An immutable 4x4 matrix stored column-major, ready for GPU upload.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4 {
    pub m: [f64; 16],
}

impl Mat4 {
    /// Build from 16 column-major values, rejecting any other length at the
    /// call site (the fixed-size array makes that a compile-time guarantee).
    pub const fn new(m: [f64; 16]) -> Self {
        Self { m }
    }

    pub const fn identity() -> Self {
        Self::new([
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ])
    }

    pub fn translation(x: f64, y: f64, z: f64) -> Self {
        let mut m = Self::identity().m;
        m[12] = x;
        m[13] = y;
        m[14] = z;
        Self::new(m)
    }

    pub fn scale(x: f64, y: f64, z: f64) -> Self {
        let mut m = Self::identity().m;
        m[0] = x;
        m[5] = y;
        m[10] = z;
        Self::new(m)
    }

    pub fn rotation_x(radians: f64) -> Self {
        let (c, s) = (radians.cos(), radians.sin());
        Self::new([
            1.0, 0.0, 0.0, 0.0,
            0.0, c, s, 0.0,
            0.0, -s, c, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ])
    }

    pub fn rotation_y(radians: f64) -> Self {
        let (c, s) = (radians.cos(), radians.sin());
        Self::new([
            c, 0.0, -s, 0.0,
            0.0, 1.0, 0.0, 0.0,
            s, 0.0, c, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ])
    }

    pub fn rotation_z(radians: f64) -> Self {
        let (c, s) = (radians.cos(), radians.sin());
        Self::new([
            c, s, 0.0, 0.0,
            -s, c, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ])
    }

    pub fn rotation_axis(axis: Vec3, radians: f64) -> Result<Self> {
        let a = axis.normalized();
        if a.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("rotation axis must be non-zero"));
        }
        let (c, s) = (radians.cos(), radians.sin());
        let t = 1.0 - c;
        let (x, y, z) = (a.x, a.y, a.z);
        Ok(Self::new([
            t * x * x + c, t * x * y + s * z, t * x * z - s * y, 0.0,
            t * x * y - s * z, t * y * y + c, t * y * z + s * x, 0.0,
            t * x * z + s * y, t * y * z - s * x, t * z * z + c, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ]))
    }

    /// Extract the upper-left 3x3 (linear) part of a transform.
    pub fn linear_part(&self) -> Mat3 {
        let m = &self.m;
        Mat3::new([
            m[0], m[1], m[2],
            m[4], m[5], m[6],
            m[8], m[9], m[10],
        ])
    }

    pub fn perspective(fov_y_degrees: f64, aspect: f64, near: f64, far: f64) -> Result<Self> {
        let values = [fov_y_degrees, aspect, near, far];
        if !values.iter().all(|v| v.is_finite()) {
            return Err(KeystoneError::invalid("perspective parameters must be finite"));
        }
        if fov_y_degrees <= 0.0 || fov_y_degrees >= 180.0 {
            return Err(KeystoneError::invalid("fov_y_degrees must be between 0 and 180"));
        }
        if aspect <= 0.0 || near <= 0.0 || far <= near {
            return Err(KeystoneError::invalid("require aspect > 0, near > 0 and far > near"));
        }
        let f = 1.0 / (fov_y_degrees.to_radians() / 2.0).tan();
        let depth = near - far;
        Ok(Self::new([
            f / aspect, 0.0, 0.0, 0.0,
            0.0, f, 0.0, 0.0,
            0.0, 0.0, (far + near) / depth, -1.0,
            0.0, 0.0, (2.0 * far * near) / depth, 0.0,
        ]))
    }

    pub fn orthographic(
        left: f64, right: f64, bottom: f64, top: f64, near: f64, far: f64,
    ) -> Result<Self> {
        let values = [left, right, bottom, top, near, far];
        if !values.iter().all(|value| value.is_finite()) {
            return Err(KeystoneError::invalid("orthographic parameters must be finite"));
        }
        if left >= right || bottom >= top || near <= 0.0 || far <= near {
            return Err(KeystoneError::invalid("require left < right, bottom < top, near > 0 and far > near"));
        }
        Ok(Self::new([
            2.0 / (right - left), 0.0, 0.0, 0.0,
            0.0, 2.0 / (top - bottom), 0.0, 0.0,
            0.0, 0.0, -2.0 / (far - near), 0.0,
            -(right + left) / (right - left), -(top + bottom) / (top - bottom),
            -(far + near) / (far - near), 1.0,
        ]))
    }

    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Result<Self> {
        let forward = (target - eye).normalized();
        if forward.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("look_at needs eye and target to differ"));
        }
        let right = forward.cross(up).normalized();
        if right.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid(
                "look_at needs an up vector not parallel to the view direction",
            ));
        }
        let true_up = right.cross(forward);
        Ok(Self::new([
            right.x, true_up.x, -forward.x, 0.0,
            right.y, true_up.y, -forward.y, 0.0,
            right.z, true_up.z, -forward.z, 0.0,
            -right.dot(eye), -true_up.dot(eye), forward.dot(eye), 1.0,
        ]))
    }

    /// Column-major matrix product `self * other`.
    pub fn mul_mat(self, other: Mat4) -> Mat4 {
        let mut out = [0.0f64; 16];
        for col in 0..4 {
            for row in 0..4 {
                let mut sum = 0.0;
                for k in 0..4 {
                    sum += self.m[k * 4 + row] * other.m[col * 4 + k];
                }
                out[col * 4 + row] = sum;
            }
        }
        Mat4::new(out)
    }

    fn is_affine(&self) -> bool {
        self.m[3].abs() <= 1e-9 && self.m[7].abs() <= 1e-9
            && self.m[11].abs() <= 1e-9 && (self.m[15] - 1.0).abs() <= 1e-9
    }

    pub fn transform_point(self, point: Vec3) -> Result<Vec3> {
        if !self.is_affine() {
            return Err(KeystoneError::invalid(
                "transform_point needs an affine matrix; use project_point for projections",
            ));
        }
        let m = &self.m;
        Ok(Vec3::new(
            m[0] * point.x + m[4] * point.y + m[8] * point.z + m[12],
            m[1] * point.x + m[5] * point.y + m[9] * point.z + m[13],
            m[2] * point.x + m[6] * point.y + m[10] * point.z + m[14],
        ))
    }

    pub fn project_point(self, point: Vec3) -> Result<Vec3> {
        let m = &self.m;
        let w = m[3] * point.x + m[7] * point.y + m[11] * point.z + m[15];
        if w.abs() < 1e-12 {
            return Err(KeystoneError::invalid("point lies on the projection plane (w == 0)"));
        }
        Ok(Vec3::new(
            (m[0] * point.x + m[4] * point.y + m[8] * point.z + m[12]) / w,
            (m[1] * point.x + m[5] * point.y + m[9] * point.z + m[13]) / w,
            (m[2] * point.x + m[6] * point.y + m[10] * point.z + m[14]) / w,
        ))
    }

    pub fn transform_direction(self, direction: Vec3) -> Vec3 {
        let m = &self.m;
        Vec3::new(
            m[0] * direction.x + m[4] * direction.y + m[8] * direction.z,
            m[1] * direction.x + m[5] * direction.y + m[9] * direction.z,
            m[2] * direction.x + m[6] * direction.y + m[10] * direction.z,
        )
    }

    /// Invert an affine transform; reject perspective matrices.
    pub fn inverse(self) -> Result<Mat4> {
        if !self.is_affine() {
            return Err(KeystoneError::invalid("inverse supports affine transforms only"));
        }
        let m = self.m;
        let (a00, a10, a20) = (m[0], m[1], m[2]);
        let (a01, a11, a21) = (m[4], m[5], m[6]);
        let (a02, a12, a22) = (m[8], m[9], m[10]);
        let det = a00 * (a11 * a22 - a12 * a21)
            - a01 * (a10 * a22 - a12 * a20)
            + a02 * (a10 * a21 - a11 * a20);
        if det.abs() < 1e-12 {
            return Err(KeystoneError::invalid("matrix is not invertible"));
        }
        let b00 = (a11 * a22 - a12 * a21) / det;
        let b01 = (a02 * a21 - a01 * a22) / det;
        let b02 = (a01 * a12 - a02 * a11) / det;
        let b10 = (a12 * a20 - a10 * a22) / det;
        let b11 = (a00 * a22 - a02 * a20) / det;
        let b12 = (a02 * a10 - a00 * a12) / det;
        let b20 = (a10 * a21 - a11 * a20) / det;
        let b21 = (a01 * a20 - a00 * a21) / det;
        let b22 = (a00 * a11 - a01 * a10) / det;
        let (tx, ty, tz) = (m[12], m[13], m[14]);
        Ok(Self::new([
            b00, b10, b20, 0.0,
            b01, b11, b21, 0.0,
            b02, b12, b22, 0.0,
            -(b00 * tx + b01 * ty + b02 * tz),
            -(b10 * tx + b11 * ty + b12 * tz),
            -(b20 * tx + b21 * ty + b22 * tz),
            1.0,
        ]))
    }

    pub fn flat(self) -> [f64; 16] {
        self.m
    }
}

impl std::ops::Mul<Mat4> for Mat4 {
    type Output = Mat4;
    fn mul(self, rhs: Mat4) -> Mat4 {
        self.mul_mat(rhs)
    }
}

impl std::ops::Mul<Vec3> for Mat4 {
    type Output = Result<Vec3>;
    fn mul(self, rhs: Vec3) -> Result<Vec3> {
        self.transform_point(rhs)
    }
}

/// A unit quaternion `(w, x, y, z)` for rotation without gimbal lock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub w: f64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Quat {
    pub const IDENTITY: Quat = Quat { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };

    pub const fn new(w: f64, x: f64, y: f64, z: f64) -> Self {
        Self { w, x, y, z }
    }

    pub const fn identity() -> Self {
        Self::IDENTITY
    }

    pub fn from_axis_angle(axis: Vec3, radians: f64) -> Result<Self> {
        let unit = axis.normalized();
        if unit.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("quaternion axis must be non-zero"));
        }
        let half = radians / 2.0;
        let s = half.sin();
        Ok(Self::new(half.cos(), unit.x * s, unit.y * s, unit.z * s))
    }

    pub fn conjugate(self) -> Self {
        Self::new(self.w, -self.x, -self.y, -self.z)
    }

    pub fn normalized(self) -> Result<Self> {
        let length = (self.w * self.w + self.x * self.x + self.y * self.y + self.z * self.z).sqrt();
        if length < 1e-12 {
            return Err(KeystoneError::invalid("cannot normalize a zero quaternion"));
        }
        Ok(Self::new(self.w / length, self.x / length, self.y / length, self.z / length))
    }

    pub fn rotate(self, vector: Vec3) -> Result<Vec3> {
        let q = self.normalized()?;
        let v = Vec3::new(q.x, q.y, q.z);
        Ok(vector + (v.cross(v.cross(vector) + vector * q.w)) * 2.0)
    }

    pub fn to_mat4(self) -> Result<Mat4> {
        let q = self.normalized()?;
        let (xx, yy, zz) = (q.x * q.x, q.y * q.y, q.z * q.z);
        let (xy, xz, yz) = (q.x * q.y, q.x * q.z, q.y * q.z);
        let (wx, wy, wz) = (q.w * q.x, q.w * q.y, q.w * q.z);
        Ok(Mat4::new([
            1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz), 2.0 * (xz - wy), 0.0,
            2.0 * (xy - wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz + wx), 0.0,
            2.0 * (xz + wy), 2.0 * (yz - wx), 1.0 - 2.0 * (xx + yy), 0.0,
            0.0, 0.0, 0.0, 1.0,
        ]))
    }

    pub fn slerp(self, other: Quat, t: f64) -> Result<Self> {
        let raw_dot = self.w * other.w + self.x * other.x + self.y * other.y + self.z * other.z;
        let target = if raw_dot >= 0.0 {
            other
        } else {
            Quat::new(-other.w, -other.x, -other.y, -other.z)
        };
        let dot = raw_dot.abs();
        if dot > 0.9995 {
            return Self::new(
                self.w + (target.w - self.w) * t,
                self.x + (target.x - self.x) * t,
                self.y + (target.y - self.y) * t,
                self.z + (target.z - self.z) * t,
            ).normalized();
        }
        let theta = dot.acos();
        let sin_theta = theta.sin();
        let a = ((1.0 - t) * theta).sin() / sin_theta;
        let b = (t * theta).sin() / sin_theta;
        Ok(Self::new(
            self.w * a + target.w * b,
            self.x * a + target.x * b,
            self.y * a + target.y * b,
            self.z * a + target.z * b,
        ))
    }

    pub fn almost_equal(self, other: Quat, places: u32) -> bool {
        let factor = 10f64.powi(places as i32);
        let comps = [
            (self.w - other.w), (self.x - other.x), (self.y - other.y), (self.z - other.z),
        ];
        comps.iter().all(|d| (d * factor).round() == 0.0)
    }

    pub fn require_finite(self, label: &str) -> Result<Self> {
        let values = [self.w, self.x, self.y, self.z];
        if !values.iter().all(|v| v.is_finite()) {
            return Err(KeystoneError::invalid(format!("{label} must contain finite components")));
        }
        if values.iter().map(|v| v * v).sum::<f64>() < 1e-12 {
            return Err(KeystoneError::invalid("transform rotation must be a non-zero quaternion"));
        }
        Ok(self)
    }
}

impl std::ops::Mul for Quat {
    type Output = Quat;
    fn mul(self, rhs: Quat) -> Quat {
        Quat::new(
            self.w * rhs.w - self.x * rhs.x - self.y * rhs.y - self.z * rhs.z,
            self.w * rhs.x + self.x * rhs.w + self.y * rhs.z - self.z * rhs.y,
            self.w * rhs.y - self.x * rhs.z + self.y * rhs.w + self.z * rhs.x,
            self.w * rhs.z + self.x * rhs.y - self.y * rhs.x + self.z * rhs.w,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn vec_close(a: Vec3, b: Vec3) -> bool {
        close(a.x, b.x) && close(a.y, b.y) && close(a.z, b.z)
    }

    #[test]
    fn vec3_operations_match_python() {
        let a = Vec3::new(1.0, 2.0, 3.0);
        let b = Vec3::new(4.0, -5.0, 6.0);
        assert_eq!(a + b, Vec3::new(5.0, -3.0, 9.0));
        assert_eq!(a - b, Vec3::new(-3.0, 7.0, -3.0));
        assert_eq!(a * 2.0, Vec3::new(2.0, 4.0, 6.0));
        assert_eq!(-a, Vec3::new(-1.0, -2.0, -3.0));
        assert_eq!(a.dot(b), 1.0 * 4.0 + 2.0 * -5.0 + 3.0 * 6.0);
        assert_eq!(a.cross(b), Vec3::new(27.0, 6.0, -13.0));
        assert!(close(a.length(), 14.0_f64.sqrt()));
        assert_eq!(Vec3::ZERO.normalized(), Vec3::ZERO);
        assert!(vec_close(Vec3::new(3.0, 0.0, 0.0).normalized(), Vec3::RIGHT));
    }

    #[test]
    fn mat4_translation_scale_and_inverse() {
        let t = Mat4::translation(1.0, 2.0, 3.0);
        assert!(vec_close(t.transform_point(Vec3::ZERO).unwrap(), Vec3::new(1.0, 2.0, 3.0)));
        let s = Mat4::scale(2.0, 3.0, 4.0);
        let ts = t * s;
        assert!(vec_close(ts.transform_point(Vec3::ONE).unwrap(), Vec3::new(3.0, 5.0, 7.0)));
        let inv = ts.inverse().unwrap();
        assert!(vec_close(inv.transform_point(Vec3::new(3.0, 5.0, 7.0)).unwrap(), Vec3::ONE));
    }

    #[test]
    fn mat4_rotation_axis_and_perspective() {
        let r = Mat4::rotation_axis(Vec3::UP, std::f64::consts::FRAC_PI_2).unwrap();
        assert!(vec_close(r.transform_point(Vec3::RIGHT).unwrap(), Vec3::new(0.0, 0.0, -1.0)));
        let p = Mat4::perspective(90.0, 1.0, 0.1, 100.0).unwrap();
        let ndc = p.project_point(Vec3::new(0.0, 0.0, -1.0)).unwrap();
        // z_clip = -(far+near)/(near-far) + 2*far*near/(near-far); w = 1.
        let expected = (2.0 * 100.0 * 0.1 - (100.0 + 0.1)) / (0.1 - 100.0);
        assert!(close(ndc.z, expected), "got {} expected {}", ndc.z, expected);
        assert!(Mat4::perspective(0.0, 1.0, 0.1, 100.0).is_err());
    }

    #[test]
    fn quat_rotation_and_slerp() {
        let q = Quat::from_axis_angle(Vec3::UP, std::f64::consts::FRAC_PI_2).unwrap();
        assert!(vec_close(q.rotate(Vec3::RIGHT).unwrap(), Vec3::new(0.0, 0.0, -1.0)));
        let m = q.to_mat4().unwrap();
        assert!(vec_close(m.transform_point(Vec3::RIGHT).unwrap(), Vec3::new(0.0, 0.0, -1.0)));
        let doubled = q * q;
        assert!(vec_close(doubled.rotate(Vec3::RIGHT).unwrap(), Vec3::new(-1.0, 0.0, 0.0)));
        let half = Quat::from_axis_angle(Vec3::UP, std::f64::consts::FRAC_PI_4).unwrap();
        let mid = Quat::identity().slerp(q, 0.5).unwrap();
        assert!(mid.almost_equal(half, 6));
    }

    #[test]
    fn mat4_affine_guards() {
        let p = Mat4::perspective(60.0, 1.0, 0.1, 10.0).unwrap();
        assert!(p.transform_point(Vec3::ZERO).is_err());
        assert!(p.inverse().is_err());
    }
}
