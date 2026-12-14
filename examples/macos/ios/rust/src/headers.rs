/*
 * Copyright (c) 2022-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ffi::c_char;

use objc2::extern_class;
use objc2_core_foundation::CFString;

pub(crate) const UI_USER_INTERFACE_STYLE_DARK: i64 = 2;

pub(crate) const NSTEXT_ALIGNMENT_CENTER: i64 = 1;

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn NSLog(format: *mut CFString, ...);
}

#[link(name = "UIKit", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn UIApplicationMain(
        argc: i32,
        argv: *mut *mut c_char,
        principalClassName: *mut CFString,
        delegateClassName: *mut CFString,
    ) -> i32;
}

extern_class!(
    #[unsafe(super(NSObject))]
    pub(crate) struct UIResponder;
);
extern_class!(
    #[unsafe(super(UIResponder))]
    pub(crate) struct UIViewController;
);
