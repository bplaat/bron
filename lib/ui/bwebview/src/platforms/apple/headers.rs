/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use objc2::runtime::AnyObject as Object;

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    pub(crate) static NSKeyValueChangeNewKey: *const Object;
}

#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

#[cfg(feature = "custom_protocol")]
unsafe extern "C" {
    pub(crate) static _dispatch_main_q: std::ffi::c_void;
    pub(crate) fn dispatch_async_f(
        queue: *const std::ffi::c_void,
        context: *mut std::ffi::c_void,
        work: extern "C" fn(*mut std::ffi::c_void),
    );
    pub(crate) fn pthread_main_np() -> std::ffi::c_int;
}

pub(crate) const NS_KEY_VALUE_OBSERVING_OPTION_NEW: u64 = 0x1;

#[cfg(target_os = "ios")]
pub(crate) const UI_VIEW_AUTORESIZING_FLEXIBLE_WIDTH: u64 = 1 << 1;
#[cfg(target_os = "ios")]
pub(crate) const UI_VIEW_AUTORESIZING_FLEXIBLE_HEIGHT: u64 = 1 << 4;

pub(crate) const WK_NAVIGATION_ACTION_POLICY_CANCEL: i64 = 0;
pub(crate) const WK_NAVIGATION_ACTION_POLICY_ALLOW: i64 = 1;

pub(crate) const WK_USER_SCRIPT_INJECTION_TIME_AT_DOCUMENT_START: i64 = 0;
pub(crate) const WK_USER_SCRIPT_INJECTION_TIME_AT_DOCUMENT_END: i64 = 1;
