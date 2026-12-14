/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(missing_docs, reason = "Raw UIKit declarations")]

use objc2::{Encode, Encoding};

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct UIEdgeInsets {
    pub(crate) top: f64,
    pub(crate) left: f64,
    pub(crate) bottom: f64,
    pub(crate) right: f64,
}
unsafe impl Encode for UIEdgeInsets {
    const ENCODING: Encoding = Encoding::Struct(
        "UIEdgeInsets",
        &[f64::ENCODING, f64::ENCODING, f64::ENCODING, f64::ENCODING],
    );
}

pub(crate) const UI_GESTURE_RECOGNIZER_STATE_BEGAN: isize = 1;
pub(crate) const UI_GESTURE_RECOGNIZER_STATE_CHANGED: isize = 2;
