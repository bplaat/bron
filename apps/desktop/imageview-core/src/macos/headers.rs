/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Native AppKit, Foundation, and Core Graphics declarations.

#![allow(non_snake_case, non_upper_case_globals)]

use std::ffi::{c_char, c_void};

use objc2::runtime::AnyObject as Object;
use objc2_core_foundation::{CFRetained, CFString};

pub(crate) const QOS_CLASS_USER_INITIATED: isize = 0x19;

/// The autoresizing mask bit that keeps a view as wide as its superview.
pub const NS_VIEW_WIDTH_SIZABLE: u64 = 2;
/// The autoresizing mask bit that keeps a view as tall as its superview.
pub const NS_VIEW_HEIGHT_SIZABLE: u64 = 16;
pub(crate) const CA_LAYER_MIN_X_MARGIN: u32 = 1;
/// The autoresizing mask bit that keeps a layer as wide as its superlayer.
pub const CA_LAYER_WIDTH_SIZABLE: u32 = 2;
pub(crate) const CA_LAYER_MAX_X_MARGIN: u32 = 4;
/// The autoresizing mask bit that keeps a layer as tall as its superlayer.
pub const CA_LAYER_HEIGHT_SIZABLE: u32 = 16;

#[link(name = "Cocoa", kind = "framework")]
unsafe extern "C" {}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    pub(crate) static NSRunLoopCommonModes: *mut Object;

    pub(crate) fn NSExtensionMain(argc: i32, argv: *const *const c_char) -> i32;
}

#[link(name = "System")]
unsafe extern "C" {
    pub(crate) fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
    pub(crate) fn dispatch_async_f(
        queue: *mut c_void,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
    #[link_name = "_dispatch_main_q"]
    pub(crate) static mut DISPATCH_MAIN_QUEUE: u8;
}

/// Creates an autoreleased NSString from a runtime string.
pub fn ns_string(value: &str) -> *mut Object {
    CFRetained::autorelease_ptr(CFString::from_str(value)).cast()
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn CGContextSaveGState(context: *mut c_void);
    pub(crate) fn CGContextRestoreGState(context: *mut c_void);
    pub(crate) fn CGContextTranslateCTM(context: *mut c_void, x: f64, y: f64);
    pub(crate) fn CGContextScaleCTM(context: *mut c_void, x: f64, y: f64);
}
