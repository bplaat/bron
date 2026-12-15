/*
 * Copyright (c) 2022-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ffi::c_void;

use objc2::runtime::AnyObject as Object;
use objc2::{Encode, Encoding};

pub(crate) const NS_APPLICATION_ACTIVATION_POLICY_REGULAR: isize = 0;
pub(crate) const NS_WINDOW_STYLE_MASK_TITLED: usize = 1;
pub(crate) const NS_WINDOW_STYLE_MASK_CLOSABLE: usize = 2;
pub(crate) const NS_WINDOW_STYLE_MASK_MINIATURIZABLE: usize = 4;
pub(crate) const NS_WINDOW_STYLE_MASK_RESIZABLE: usize = 8;
pub(crate) const CA_LAYER_WIDTH_SIZABLE: u32 = 2;
pub(crate) const CA_LAYER_HEIGHT_SIZABLE: u32 = 16;
pub(crate) const NS_BACKING_STORE_BUFFERED: usize = 2;

/// A Core Graphics color space, passed to Objective-C as its opaque struct pointer.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct CGColorSpaceRef(*mut c_void);
unsafe impl Encode for CGColorSpaceRef {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGColorSpace", &[]));
}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}

#[link(name = "Cocoa", kind = "framework")]
unsafe extern "C" {
    pub(crate) static NSApp: *mut Object;
    pub(crate) static NSAppearanceNameDarkAqua: *const Object;
}
