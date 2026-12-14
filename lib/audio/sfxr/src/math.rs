/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Runtime math uses std when enabled and the C library otherwise.
#![allow(unsafe_code)]

#[cfg(not(feature = "std"))]
unsafe extern "C" {
    pub(crate) safe fn sinf(x: f32) -> f32;
}

#[cfg(feature = "std")]
pub(crate) fn sinf(x: f32) -> f32 {
    x.sin()
}

/// Raises to an integer power by repeated multiplication, like std for small exponents.
pub(crate) const fn powi(x: f32, n: u32) -> f32 {
    let mut value = 1.0;
    let mut i = 0;
    while i < n {
        value *= x;
        i += 1;
    }
    value
}
