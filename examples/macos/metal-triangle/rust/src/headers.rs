/*
 * Copyright (c) 2022-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ffi::c_void;

use objc2::runtime::AnyObject as Object;
use objc2::{Encode, Encoding};
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct MTLClearColor {
    pub(crate) red: f64,
    pub(crate) green: f64,
    pub(crate) blue: f64,
    pub(crate) alpha: f64,
}

impl MTLClearColor {
    pub(crate) const fn new(red: f64, green: f64, blue: f64, alpha: f64) -> Self {
        Self {
            red,
            green,
            blue,
            alpha,
        }
    }
}

unsafe impl Encode for MTLClearColor {
    const ENCODING: Encoding = Encoding::Struct(
        "?",
        &[f64::ENCODING, f64::ENCODING, f64::ENCODING, f64::ENCODING],
    );
}

/// A Core Graphics color space, passed to Objective-C as its opaque struct pointer.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct CGColorSpaceRef(*mut c_void);
unsafe impl Encode for CGColorSpaceRef {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGColorSpace", &[]));
}

pub(crate) const NS_APPLICATION_ACTIVATION_POLICY_REGULAR: isize = 0;
pub(crate) const NS_WINDOW_STYLE_MASK_TITLED: usize = 1;
pub(crate) const NS_WINDOW_STYLE_MASK_CLOSABLE: usize = 2;
pub(crate) const NS_WINDOW_STYLE_MASK_MINIATURIZABLE: usize = 4;
pub(crate) const NS_WINDOW_STYLE_MASK_RESIZABLE: usize = 8;
pub(crate) const CA_LAYER_WIDTH_SIZABLE: u32 = 2;
pub(crate) const CA_LAYER_HEIGHT_SIZABLE: u32 = 16;
pub(crate) const NS_BACKING_STORE_BUFFERED: usize = 2;
pub(crate) const MTL_LOAD_ACTION_CLEAR: usize = 2;
pub(crate) const MTL_STORE_ACTION_STORE: usize = 1;
pub(crate) const MTL_PIXEL_FORMAT_BGRA8_UNORM: usize = 80;
pub(crate) const MTL_PRIMITIVE_TYPE_TRIANGLE: usize = 3;

#[link(name = "Cocoa", kind = "framework")]
unsafe extern "C" {
    pub(crate) static NSApp: *mut Object;
    pub(crate) static NSAppearanceNameDarkAqua: *const Object;
}

#[link(name = "Metal", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn MTLCreateSystemDefaultDevice() -> *mut Object;
}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}

#[link(name = "System")]
unsafe extern "C" {
    pub(crate) fn dispatch_data_create(
        buffer: *const c_void,
        size: usize,
        queue: *mut c_void,
        destructor: *mut c_void,
    ) -> *mut Object;
}
