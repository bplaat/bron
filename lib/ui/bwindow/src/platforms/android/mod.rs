/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

pub(crate) use crate::platforms::android::activity::open_url;
pub(crate) use crate::platforms::android::event_loop::{
    PlatformEventLoop, PlatformEventLoopProxy, PlatformMonitor,
};
pub(crate) use crate::platforms::android::frame::FrameSource;
pub(crate) use crate::platforms::android::window::PlatformWindow;

mod activity;
mod event_loop;
mod frame;
pub(crate) mod headers;
pub(crate) mod input;
mod window;

pub(crate) mod ffi {
    pub use super::activity::android_with_env;
    pub use super::event_loop::{
        AndroidGamepadHandler, android_density, android_device_name, android_native_window,
        android_post, android_post_local, android_set_gamepad_handler, android_surface,
        android_window_size,
    };
    pub use super::window::{android_back_pressed, android_default_background};
}
