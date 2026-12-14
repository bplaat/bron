/*
 * Copyright (c) 2022-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use objc2::runtime::AnyObject as Object;

pub(crate) const NS_APPLICATION_ACTIVATION_POLICY_REGULAR: isize = 0;
pub(crate) const NS_WINDOW_STYLE_MASK_TITLED: usize = 1;
pub(crate) const NS_WINDOW_STYLE_MASK_CLOSABLE: usize = 2;
pub(crate) const NS_WINDOW_STYLE_MASK_MINIATURIZABLE: usize = 4;
pub(crate) const NS_WINDOW_STYLE_MASK_RESIZABLE: usize = 8;
pub(crate) const NS_VIEW_WIDTH_SIZABLE: usize = 2;
pub(crate) const NS_VIEW_HEIGHT_SIZABLE: usize = 16;
pub(crate) const NS_BACKING_STORE_BUFFERED: usize = 2;

pub(crate) const NS_OPENGL_PFA_DOUBLE_BUFFER: u32 = 5;
pub(crate) const NS_OPENGL_PFA_COLOR_SIZE: u32 = 8;
pub(crate) const NS_OPENGL_PFA_ALPHA_SIZE: u32 = 11;
pub(crate) const NS_OPENGL_PFA_ACCELERATED: u32 = 73;
pub(crate) const NS_OPENGL_PFA_OPENGL_PROFILE: u32 = 99;
pub(crate) const NS_OPENGL_PROFILE_VERSION_4_1_CORE: u32 = 0x4100;
pub(crate) const NS_OPENGL_CONTEXT_PARAMETER_SWAP_INTERVAL: isize = 222;

#[link(name = "Cocoa", kind = "framework")]
unsafe extern "C" {
    pub(crate) static NSApp: *mut Object;
    pub(crate) static NSAppearanceNameDarkAqua: *const Object;
}
