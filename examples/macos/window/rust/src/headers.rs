/*
 * Copyright (c) 2022-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use objc2::runtime::AnyObject as Object;

pub(crate) const NS_APPLICATION_ACTIVATION_POLICY_REGULAR: i64 = 0;

pub(crate) const NS_WINDOW_STYLE_MASK_TITLED: u64 = 1;
pub(crate) const NS_WINDOW_STYLE_MASK_CLOSABLE: u64 = 2;
pub(crate) const NS_WINDOW_STYLE_MASK_MINIATURIZABLE: u64 = 4;
pub(crate) const NS_WINDOW_STYLE_MASK_RESIZABLE: u64 = 8;

pub(crate) const NS_BACKING_STORE_BUFFERED: u64 = 2;

pub(crate) const NS_VIEW_MIN_X_MARGIN: u64 = 1;
pub(crate) const NS_VIEW_MAX_X_MARGIN: u64 = 4;
pub(crate) const NS_VIEW_MIN_Y_MARGIN: u64 = 8;
pub(crate) const NS_VIEW_MAX_Y_MARGIN: u64 = 32;

#[link(name = "Cocoa", kind = "framework")]
unsafe extern "C" {
    pub(crate) static NSApp: *mut Object;
    pub(crate) static NSAppearanceNameDarkAqua: *const Object;
}
