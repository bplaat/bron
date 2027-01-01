/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Vectors, quaternions, matrices and the shapes that cull and pick. The world is right-handed
//! with Y up, cameras look down -Z and clip depth goes from 0 to 1 like WebGPU.

use std::ops::{Add, AddAssign, Div, Mul, MulAssign, Neg, Sub, SubAssign};

// MARK: Vec2
/// A 2D vector, also used for screen positions in logical pixels.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    /// The X component.
    pub x: f32,
    /// The Y component.
    pub y: f32,
}

/// Creates a [`Vec2`].
pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

impl Vec2 {
    /// All zeros.
    pub const ZERO: Self = vec2(0.0, 0.0);

    /// The dot product.
    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    /// The length.
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// The point `t` of the way to another.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        self + (other - self) * t
    }
}

// MARK: Vec3
/// A 3D vector.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    /// The X component.
    pub x: f32,
    /// The Y component.
    pub y: f32,
    /// The Z component.
    pub z: f32,
}

/// Creates a [`Vec3`].
pub const fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

impl Vec3 {
    /// All zeros.
    pub const ZERO: Self = vec3(0.0, 0.0, 0.0);
    /// All ones.
    pub const ONE: Self = vec3(1.0, 1.0, 1.0);
    /// The X axis.
    pub const X: Self = vec3(1.0, 0.0, 0.0);
    /// The Y axis, up.
    pub const Y: Self = vec3(0.0, 1.0, 0.0);
    /// The Z axis, towards the default camera.
    pub const Z: Self = vec3(0.0, 0.0, 1.0);

    /// A vector with all components set to the value.
    pub const fn splat(value: f32) -> Self {
        vec3(value, value, value)
    }

    /// The dot product.
    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    /// The cross product.
    pub fn cross(self, other: Self) -> Self {
        vec3(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    /// The length.
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// The vector with a length of one, or zero when it has no length.
    pub fn normalize(self) -> Self {
        let length = self.length();
        if length > 0.0 {
            self / length
        } else {
            Self::ZERO
        }
    }

    /// The component-wise product.
    pub fn mul_elements(self, other: Self) -> Self {
        vec3(self.x * other.x, self.y * other.y, self.z * other.z)
    }

    /// The component-wise minimum.
    pub const fn min(self, other: Self) -> Self {
        vec3(
            self.x.min(other.x),
            self.y.min(other.y),
            self.z.min(other.z),
        )
    }

    /// The component-wise maximum.
    pub const fn max(self, other: Self) -> Self {
        vec3(
            self.x.max(other.x),
            self.y.max(other.y),
            self.z.max(other.z),
        )
    }

    /// The linear interpolation to another vector.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        self + (other - self) * t
    }

    /// The vector with a fourth component.
    pub const fn extend(self, w: f32) -> Vec4 {
        vec4(self.x, self.y, self.z, w)
    }

    /// The components as an array.
    pub const fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }
}

impl From<[f32; 3]> for Vec3 {
    fn from([x, y, z]: [f32; 3]) -> Self {
        vec3(x, y, z)
    }
}

// MARK: Vec4
/// A 4D vector.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec4 {
    /// The X component.
    pub x: f32,
    /// The Y component.
    pub y: f32,
    /// The Z component.
    pub z: f32,
    /// The W component.
    pub w: f32,
}

/// Creates a [`Vec4`].
pub const fn vec4(x: f32, y: f32, z: f32, w: f32) -> Vec4 {
    Vec4 { x, y, z, w }
}

impl Vec4 {
    /// The first three components.
    pub const fn truncate(self) -> Vec3 {
        vec3(self.x, self.y, self.z)
    }

    /// The dot product.
    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z + self.w * other.w
    }

    /// The components as an array.
    pub const fn to_array(self) -> [f32; 4] {
        [self.x, self.y, self.z, self.w]
    }
}

macro_rules! vector_ops {
    ($type:ident, $($field:ident),+) => {
        impl Add for $type {
            type Output = Self;
            fn add(self, other: Self) -> Self {
                Self { $($field: self.$field + other.$field),+ }
            }
        }
        impl Sub for $type {
            type Output = Self;
            fn sub(self, other: Self) -> Self {
                Self { $($field: self.$field - other.$field),+ }
            }
        }
        impl Mul<f32> for $type {
            type Output = Self;
            fn mul(self, scale: f32) -> Self {
                Self { $($field: self.$field * scale),+ }
            }
        }
        impl Div<f32> for $type {
            type Output = Self;
            fn div(self, scale: f32) -> Self {
                Self { $($field: self.$field / scale),+ }
            }
        }
        impl Neg for $type {
            type Output = Self;
            fn neg(self) -> Self {
                Self { $($field: -self.$field),+ }
            }
        }
        impl AddAssign for $type {
            fn add_assign(&mut self, other: Self) {
                *self = *self + other;
            }
        }
        impl SubAssign for $type {
            fn sub_assign(&mut self, other: Self) {
                *self = *self - other;
            }
        }
        impl MulAssign<f32> for $type {
            fn mul_assign(&mut self, scale: f32) {
                *self = *self * scale;
            }
        }
    };
}
vector_ops!(Vec2, x, y);
vector_ops!(Vec3, x, y, z);
vector_ops!(Vec4, x, y, z, w);

// MARK: Quat
/// A rotation as a unit quaternion.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    /// The X component of the axis part.
    pub x: f32,
    /// The Y component of the axis part.
    pub y: f32,
    /// The Z component of the axis part.
    pub z: f32,
    /// The angle part.
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    /// No rotation.
    pub const IDENTITY: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    /// A rotation around an axis by an angle in radians.
    pub fn from_axis_angle(axis: Vec3, angle: f32) -> Self {
        let axis = axis.normalize();
        let (sin, cos) = (angle * 0.5).sin_cos();
        Self {
            x: axis.x * sin,
            y: axis.y * sin,
            z: axis.z * sin,
            w: cos,
        }
    }

    /// A rotation around the X axis.
    pub fn from_rotation_x(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::X, angle)
    }

    /// A rotation around the Y axis.
    pub fn from_rotation_y(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::Y, angle)
    }

    /// A rotation around the Z axis.
    pub fn from_rotation_z(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::Z, angle)
    }

    /// A rotation from Euler angles in radians, applied in Y, X, Z order like yaw, pitch, roll.
    pub fn from_euler(x: f32, y: f32, z: f32) -> Self {
        Self::from_rotation_y(y) * Self::from_rotation_x(x) * Self::from_rotation_z(z)
    }

    /// The rotation that turns the -Z axis to a forward direction with the Y axis near up.
    pub fn look_rotation(forward: Vec3, up: Vec3) -> Self {
        let back = -forward.normalize();
        let mut right = up.cross(back).normalize();
        if right == Vec3::ZERO {
            right = Vec3::X;
        }
        let up = back.cross(right);
        let (m00, m11, m22) = (right.x, up.y, back.z);
        let trace = m00 + m11 + m22;
        let q = if trace > 0.0 {
            let s = (trace + 1.0).sqrt() * 2.0;
            Self {
                x: (up.z - back.y) / s,
                y: (back.x - right.z) / s,
                z: (right.y - up.x) / s,
                w: 0.25 * s,
            }
        } else if m00 > m11 && m00 > m22 {
            let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
            Self {
                x: 0.25 * s,
                y: (up.x + right.y) / s,
                z: (back.x + right.z) / s,
                w: (up.z - back.y) / s,
            }
        } else if m11 > m22 {
            let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
            Self {
                x: (up.x + right.y) / s,
                y: 0.25 * s,
                z: (back.y + up.z) / s,
                w: (back.x - right.z) / s,
            }
        } else {
            let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
            Self {
                x: (back.x + right.z) / s,
                y: (back.y + up.z) / s,
                z: 0.25 * s,
                w: (right.y - up.x) / s,
            }
        };
        q.normalize()
    }

    /// The rotation with a length of one.
    pub fn normalize(self) -> Self {
        let length = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if length == 0.0 {
            return Self::IDENTITY;
        }
        Self {
            x: self.x / length,
            y: self.y / length,
            z: self.z / length,
            w: self.w / length,
        }
    }

    /// The opposite rotation.
    pub const fn inverse(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
            w: self.w,
        }
    }
}

impl Mul for Quat {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self {
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
        }
    }
}

impl MulAssign for Quat {
    fn mul_assign(&mut self, other: Self) {
        *self = (*self * other).normalize();
    }
}

impl Mul<Vec3> for Quat {
    type Output = Vec3;
    fn mul(self, v: Vec3) -> Vec3 {
        let axis = vec3(self.x, self.y, self.z);
        let t = axis.cross(v) * 2.0;
        v + t * self.w + axis.cross(t)
    }
}

// MARK: Mat4
/// A 4x4 matrix of columns, the layout of a WGSL `mat4x4<f32>`.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Mat4 {
    /// The four columns.
    pub cols: [Vec4; 4],
}

impl Default for Mat4 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat4 {
    /// The matrix that changes nothing.
    pub const IDENTITY: Self = Self {
        cols: [
            vec4(1.0, 0.0, 0.0, 0.0),
            vec4(0.0, 1.0, 0.0, 0.0),
            vec4(0.0, 0.0, 1.0, 0.0),
            vec4(0.0, 0.0, 0.0, 1.0),
        ],
    };

    /// A translation.
    pub const fn from_translation(t: Vec3) -> Self {
        let mut m = Self::IDENTITY;
        m.cols[3] = vec4(t.x, t.y, t.z, 1.0);
        m
    }

    /// A scale.
    pub const fn from_scale(s: Vec3) -> Self {
        let mut m = Self::IDENTITY;
        m.cols[0].x = s.x;
        m.cols[1].y = s.y;
        m.cols[2].z = s.z;
        m
    }

    /// A rotation.
    pub fn from_quat(q: Quat) -> Self {
        Self::from_scale_rotation_translation(Vec3::ONE, q, Vec3::ZERO)
    }

    /// Scales, then rotates, then translates.
    pub fn from_scale_rotation_translation(scale: Vec3, q: Quat, t: Vec3) -> Self {
        let (x2, y2, z2) = (q.x + q.x, q.y + q.y, q.z + q.z);
        let (xx, xy, xz) = (q.x * x2, q.x * y2, q.x * z2);
        let (yy, yz, zz) = (q.y * y2, q.y * z2, q.z * z2);
        let (wx, wy, wz) = (q.w * x2, q.w * y2, q.w * z2);
        Self {
            cols: [
                vec4(1.0 - (yy + zz), xy + wz, xz - wy, 0.0) * scale.x,
                vec4(xy - wz, 1.0 - (xx + zz), yz + wx, 0.0) * scale.y,
                vec4(xz + wy, yz - wx, 1.0 - (xx + yy), 0.0) * scale.z,
                vec4(t.x, t.y, t.z, 1.0),
            ],
        }
    }

    /// A right-handed perspective projection with a vertical field of view in radians and clip
    /// depth from 0 to 1.
    pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Self {
        let f = 1.0 / (fov_y * 0.5).tan();
        let range = far / (near - far);
        Self {
            cols: [
                vec4(f / aspect, 0.0, 0.0, 0.0),
                vec4(0.0, f, 0.0, 0.0),
                vec4(0.0, 0.0, range, -1.0),
                vec4(0.0, 0.0, range * near, 0.0),
            ],
        }
    }

    /// A right-handed orthographic projection with clip depth from 0 to 1.
    pub fn orthographic(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Self {
        let (w, h, d) = (right - left, top - bottom, far - near);
        Self {
            cols: [
                vec4(2.0 / w, 0.0, 0.0, 0.0),
                vec4(0.0, 2.0 / h, 0.0, 0.0),
                vec4(0.0, 0.0, -1.0 / d, 0.0),
                vec4(-(right + left) / w, -(top + bottom) / h, -near / d, 1.0),
            ],
        }
    }

    /// The view matrix of an eye that looks at a target.
    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let f = (target - eye).normalize();
        let s = f.cross(up).normalize();
        let u = s.cross(f);
        Self {
            cols: [
                vec4(s.x, u.x, -f.x, 0.0),
                vec4(s.y, u.y, -f.y, 0.0),
                vec4(s.z, u.z, -f.z, 0.0),
                vec4(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
            ],
        }
    }

    /// The row with an index.
    pub const fn row(&self, index: usize) -> Vec4 {
        let c = &self.cols;
        match index {
            0 => vec4(c[0].x, c[1].x, c[2].x, c[3].x),
            1 => vec4(c[0].y, c[1].y, c[2].y, c[3].y),
            2 => vec4(c[0].z, c[1].z, c[2].z, c[3].z),
            _ => vec4(c[0].w, c[1].w, c[2].w, c[3].w),
        }
    }

    /// Transforms a point, with perspective division.
    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        let v = *self * p.extend(1.0);
        if v.w != 0.0 && v.w != 1.0 {
            v.truncate() / v.w
        } else {
            v.truncate()
        }
    }

    /// Transforms a direction, without the translation.
    pub fn transform_vector(&self, v: Vec3) -> Vec3 {
        (*self * v.extend(0.0)).truncate()
    }

    /// The translation part.
    pub const fn translation(&self) -> Vec3 {
        self.cols[3].truncate()
    }

    /// The inverse, or the identity when the matrix can't be inverted.
    pub fn inverse(&self) -> Self {
        let m: [f32; 16] = std::array::from_fn(|i| self.cols[i / 4].to_array()[i % 4]);
        let mut inv = [0.0; 16];
        inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15]
            + m[9] * m[7] * m[14]
            + m[13] * m[6] * m[11]
            - m[13] * m[7] * m[10];
        inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15]
            - m[8] * m[7] * m[14]
            - m[12] * m[6] * m[11]
            + m[12] * m[7] * m[10];
        inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15]
            + m[8] * m[7] * m[13]
            + m[12] * m[5] * m[11]
            - m[12] * m[7] * m[9];
        inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14]
            - m[8] * m[6] * m[13]
            - m[12] * m[5] * m[10]
            + m[12] * m[6] * m[9];
        inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15]
            - m[9] * m[3] * m[14]
            - m[13] * m[2] * m[11]
            + m[13] * m[3] * m[10];
        inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15]
            + m[8] * m[3] * m[14]
            + m[12] * m[2] * m[11]
            - m[12] * m[3] * m[10];
        inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15]
            - m[8] * m[3] * m[13]
            - m[12] * m[1] * m[11]
            + m[12] * m[3] * m[9];
        inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14]
            + m[8] * m[2] * m[13]
            + m[12] * m[1] * m[10]
            - m[12] * m[2] * m[9];
        inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15]
            + m[5] * m[3] * m[14]
            + m[13] * m[2] * m[7]
            - m[13] * m[3] * m[6];
        inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15]
            - m[4] * m[3] * m[14]
            - m[12] * m[2] * m[7]
            + m[12] * m[3] * m[6];
        inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15]
            + m[4] * m[3] * m[13]
            + m[12] * m[1] * m[7]
            - m[12] * m[3] * m[5];
        inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14]
            - m[4] * m[2] * m[13]
            - m[12] * m[1] * m[6]
            + m[12] * m[2] * m[5];
        inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11]
            - m[5] * m[3] * m[10]
            - m[9] * m[2] * m[7]
            + m[9] * m[3] * m[6];
        inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11]
            + m[4] * m[3] * m[10]
            + m[8] * m[2] * m[7]
            - m[8] * m[3] * m[6];
        inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11]
            - m[4] * m[3] * m[9]
            - m[8] * m[1] * m[7]
            + m[8] * m[3] * m[5];
        inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10]
            + m[4] * m[2] * m[9]
            + m[8] * m[1] * m[6]
            - m[8] * m[2] * m[5];
        let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
        if det == 0.0 {
            return Self::IDENTITY;
        }
        Self {
            cols: std::array::from_fn(|c| {
                vec4(inv[c * 4], inv[c * 4 + 1], inv[c * 4 + 2], inv[c * 4 + 3]) / det
            }),
        }
    }

    /// The matrix as 16 floats of columns, the bytes a shader reads.
    pub fn to_cols_array(&self) -> [f32; 16] {
        std::array::from_fn(|i| self.cols[i / 4].to_array()[i % 4])
    }
}

impl Mul for Mat4 {
    type Output = Self;
    fn mul(self, other: Self) -> Self {
        Self {
            cols: other.cols.map(|col| self * col),
        }
    }
}

impl Mul<Vec4> for Mat4 {
    type Output = Vec4;
    fn mul(self, v: Vec4) -> Vec4 {
        self.cols[0] * v.x + self.cols[1] * v.y + self.cols[2] * v.z + self.cols[3] * v.w
    }
}

// MARK: Shapes
/// An axis aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    /// The smallest corner.
    pub min: Vec3,
    /// The largest corner.
    pub max: Vec3,
}

impl Aabb {
    /// A box that contains nothing, the start of [`Aabb::extend`].
    pub const EMPTY: Self = Self {
        min: Vec3::splat(f32::INFINITY),
        max: Vec3::splat(f32::NEG_INFINITY),
    };

    /// The box grown to contain a point.
    pub const fn extend(self, p: Vec3) -> Self {
        Self {
            min: self.min.min(p),
            max: self.max.max(p),
        }
    }

    /// Whether the box contains nothing.
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x
    }

    /// The middle.
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// The box that contains both boxes.
    pub const fn union(&self, other: &Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// Whether the boxes overlap.
    pub fn intersects(&self, other: &Self) -> bool {
        self.min.x <= other.max.x
            && self.max.x >= other.min.x
            && self.min.y <= other.max.y
            && self.max.y >= other.min.y
            && self.min.z <= other.max.z
            && self.max.z >= other.min.z
    }

    /// The size on every axis.
    pub fn size(&self) -> Vec3 {
        self.max - self.min
    }

    /// The box that contains this box after a transform.
    pub fn transform(&self, m: &Mat4) -> Self {
        if self.is_empty() {
            return *self;
        }
        (0..8).fold(Self::EMPTY, |aabb, i| {
            let corner = vec3(
                if i & 1 == 0 { self.min.x } else { self.max.x },
                if i & 2 == 0 { self.min.y } else { self.max.y },
                if i & 4 == 0 { self.min.z } else { self.max.z },
            );
            aabb.extend(m.transform_point(corner))
        })
    }
}

/// A half line from an origin in a direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    /// Where the ray starts.
    pub origin: Vec3,
    /// The direction, with a length of one.
    pub direction: Vec3,
}

impl Ray {
    /// The point at a distance along the ray.
    pub fn at(&self, distance: f32) -> Vec3 {
        self.origin + self.direction * distance
    }

    /// The distance to where the ray enters a box, if it hits it.
    pub fn intersect_aabb(&self, aabb: &Aabb) -> Option<f32> {
        let mut near = f32::NEG_INFINITY;
        let mut far = f32::INFINITY;
        for (origin, direction, min, max) in [
            (self.origin.x, self.direction.x, aabb.min.x, aabb.max.x),
            (self.origin.y, self.direction.y, aabb.min.y, aabb.max.y),
            (self.origin.z, self.direction.z, aabb.min.z, aabb.max.z),
        ] {
            if direction == 0.0 {
                if origin < min || origin > max {
                    return None;
                }
                continue;
            }
            let (a, b) = ((min - origin) / direction, (max - origin) / direction);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        (near <= far && far >= 0.0).then_some(near.max(0.0))
    }

    /// The distance to where the ray hits a plane with a normal through a point.
    pub fn intersect_plane(&self, point: Vec3, normal: Vec3) -> Option<f32> {
        let denominator = normal.dot(self.direction);
        if denominator.abs() < 1e-6 {
            return None;
        }
        let distance = normal.dot(point - self.origin) / denominator;
        (distance >= 0.0).then_some(distance)
    }
}

/// The six planes of a camera's view volume.
#[derive(Clone, Copy, Debug)]
pub struct Frustum {
    planes: [Vec4; 6],
}

impl Frustum {
    /// The frustum of a view projection matrix.
    pub fn from_view_projection(m: &Mat4) -> Self {
        let (r0, r1, r2, r3) = (m.row(0), m.row(1), m.row(2), m.row(3));
        let planes = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2].map(|p| {
            let length = p.truncate().length();
            if length > 0.0 { p / length } else { p }
        });
        Self { planes }
    }

    /// Whether any part of a box can be inside the frustum.
    pub fn intersects_aabb(&self, aabb: &Aabb) -> bool {
        self.planes.iter().all(|plane| {
            let corner = vec3(
                if plane.x >= 0.0 {
                    aabb.max.x
                } else {
                    aabb.min.x
                },
                if plane.y >= 0.0 {
                    aabb.max.y
                } else {
                    aabb.min.y
                },
                if plane.z >= 0.0 {
                    aabb.max.z
                } else {
                    aabb.min.z
                },
            );
            plane.truncate().dot(corner) + plane.w >= 0.0
        })
    }
}

// MARK: Color
/// A gamma encoded sRGB color with straight alpha, like CSS colors.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash,
)]
pub struct Color {
    /// The red channel.
    pub r: u8,
    /// The green channel.
    pub g: u8,
    /// The blue channel.
    pub b: u8,
    /// The alpha channel.
    pub a: u8,
}

impl Color {
    /// Opaque white.
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    /// Opaque black.
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    /// Nothing.
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);

    /// An opaque color.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// A color with alpha.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// An opaque color from a `0xRRGGBB` number.
    pub const fn hex(rgb: u32) -> Self {
        Self::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    }

    /// The color with another alpha.
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// The channels as linear light from 0 to 1, with alpha as is.
    pub fn to_linear(self) -> [f32; 4] {
        let channel = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        [
            channel(self.r),
            channel(self.g),
            channel(self.b),
            f32::from(self.a) / 255.0,
        ]
    }

    /// The channels packed as RGBA bytes, the red byte first.
    pub const fn to_rgba8(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn quaternion_rotates_like_its_matrix() {
        let q = Quat::from_euler(0.3, 1.1, -0.4);
        let v = vec3(1.0, 2.0, 3.0);
        assert!(close(q * v, Mat4::from_quat(q).transform_point(v)));
        assert!(close(
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) * Vec3::X,
            -Vec3::Z
        ));
    }

    #[test]
    fn look_rotation_turns_forward_to_the_direction() {
        for direction in [
            vec3(1.0, 0.0, 0.0),
            vec3(0.3, -0.8, 0.5),
            vec3(0.0, 0.0, 1.0),
        ] {
            let q = Quat::look_rotation(direction, Vec3::Y);
            assert!(close(q * -Vec3::Z, direction.normalize()));
        }
    }

    #[test]
    fn inverse_undoes_a_transform() {
        let m = Mat4::from_scale_rotation_translation(
            vec3(2.0, 3.0, 0.5),
            Quat::from_euler(0.2, 0.7, 0.1),
            vec3(4.0, -1.0, 2.0),
        );
        let p = vec3(0.5, -2.0, 7.0);
        assert!(close(m.inverse().transform_point(m.transform_point(p)), p));
    }

    #[test]
    fn perspective_maps_near_and_far_to_zero_and_one() {
        let m = Mat4::perspective(1.0, 1.5, 0.1, 100.0);
        assert!((m.transform_point(vec3(0.0, 0.0, -0.1)).z).abs() < 1e-5);
        assert!((m.transform_point(vec3(0.0, 0.0, -100.0)).z - 1.0).abs() < 1e-4);
    }

    #[test]
    fn frustum_culls_boxes_behind_the_camera() {
        let view = Mat4::look_at(vec3(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
        let frustum =
            Frustum::from_view_projection(&(Mat4::perspective(1.0, 1.0, 0.1, 100.0) * view));
        let unit = |c: Vec3| Aabb {
            min: c - Vec3::splat(0.5),
            max: c + Vec3::splat(0.5),
        };
        assert!(frustum.intersects_aabb(&unit(Vec3::ZERO)));
        assert!(!frustum.intersects_aabb(&unit(vec3(0.0, 0.0, 10.0))));
    }

    #[test]
    fn ray_hits_box_and_plane() {
        let ray = Ray {
            origin: vec3(0.0, 5.0, 0.0),
            direction: -Vec3::Y,
        };
        let aabb = Aabb {
            min: Vec3::splat(-1.0),
            max: Vec3::splat(1.0),
        };
        assert_eq!(ray.intersect_aabb(&aabb), Some(4.0));
        assert_eq!(ray.intersect_plane(Vec3::ZERO, Vec3::Y), Some(5.0));
    }
}
