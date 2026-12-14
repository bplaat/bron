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

pub(crate) const NS_APPLICATION_ACTIVATION_POLICY_REGULAR: isize = 0;
pub(crate) const NS_WINDOW_STYLE_MASK_TITLED: usize = 1;
pub(crate) const NS_WINDOW_STYLE_MASK_CLOSABLE: usize = 2;
pub(crate) const NS_WINDOW_STYLE_MASK_MINIATURIZABLE: usize = 4;
pub(crate) const NS_WINDOW_STYLE_MASK_RESIZABLE: usize = 8;
pub(crate) const NS_VIEW_WIDTH_SIZABLE: usize = 2;
pub(crate) const NS_VIEW_HEIGHT_SIZABLE: usize = 16;
pub(crate) const NS_BACKING_STORE_BUFFERED: usize = 2;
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

#[link(name = "MetalKit", kind = "framework")]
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
