/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#[cfg(feature = "objc2")]
use objc2::{Encode, Encoding};

/// A Core Graphics floating-point coordinate.
#[cfg(target_pointer_width = "64")]
pub type CGFloat = f64;

/// A Core Graphics floating-point coordinate.
#[cfg(target_pointer_width = "32")]
pub type CGFloat = f32;

/// A point in Core Graphics coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct CGPoint {
    /// Horizontal coordinate.
    pub x: CGFloat,
    /// Vertical coordinate.
    pub y: CGFloat,
}
impl CGPoint {
    /// A point at the origin.
    pub const ZERO: Self = Self::new(0.0, 0.0);
    /// Constructs the value from its components.
    pub const fn new(x: CGFloat, y: CGFloat) -> Self {
        Self { x, y }
    }
}
// SAFETY: The C layout and field types match the Objective-C struct encoding.
#[cfg(feature = "objc2")]
unsafe impl Encode for CGPoint {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[CGFloat::ENCODING, CGFloat::ENCODING]);
}

/// A size in Core Graphics coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct CGSize {
    /// Horizontal extent.
    pub width: CGFloat,
    /// Vertical extent.
    pub height: CGFloat,
}
impl CGSize {
    /// A size with zero width and height.
    pub const ZERO: Self = Self::new(0.0, 0.0);

    /// Returns the absolute width and height.
    #[cfg(feature = "std")]
    pub const fn abs(self) -> Self {
        Self::new(self.width.abs(), self.height.abs())
    }
    /// Constructs the value from its components.
    pub const fn new(width: CGFloat, height: CGFloat) -> Self {
        Self { width, height }
    }
}
// SAFETY: The C layout and field types match the Objective-C struct encoding.
#[cfg(feature = "objc2")]
unsafe impl Encode for CGSize {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[CGFloat::ENCODING, CGFloat::ENCODING]);
}

/// A rectangle in Core Graphics coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct CGRect {
    /// Origin of the rectangle.
    pub origin: CGPoint,
    /// Extent of the rectangle.
    pub size: CGSize,
}
impl CGRect {
    /// An empty rectangle at the origin.
    pub const ZERO: Self = Self::new(CGPoint::ZERO, CGSize::ZERO);

    /// Returns a rectangle with nonnegative dimensions at the same origin.
    #[cfg(feature = "std")]
    pub const fn standardize(self) -> Self {
        Self::new(self.origin, self.size.abs())
    }

    /// Returns the origin.
    pub const fn min(self) -> CGPoint {
        self.origin
    }

    /// Returns the center point.
    pub const fn mid(self) -> CGPoint {
        CGPoint::new(
            self.origin.x + self.size.width * 0.5,
            self.origin.y + self.size.height * 0.5,
        )
    }

    /// Returns the opposite corner.
    pub const fn max(self) -> CGPoint {
        CGPoint::new(
            self.origin.x + self.size.width,
            self.origin.y + self.size.height,
        )
    }

    /// Returns whether either extent fails to be positive.
    pub fn is_empty(self) -> bool {
        !(self.size.width > 0.0 && self.size.height > 0.0)
    }

    /// Constructs the value from its components.
    pub const fn new(origin: CGPoint, size: CGSize) -> Self {
        Self { origin, size }
    }
}
// SAFETY: The C layout and field types match the Objective-C struct encoding.
#[cfg(feature = "objc2")]
unsafe impl Encode for CGRect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[CGPoint::ENCODING, CGSize::ENCODING]);
}
