/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Each platform provides how to browse folders and remember recent files, and a `MediaView`:
//! a native scroll view filling a window that zooms and pans the media drawn with bcanvas,
//! following the system light or dark theme. The native controls send their actions to the
//! application through the shared proxy.

use std::cell::RefCell;

use bwindow::EventLoopProxy;

use crate::AppEvent;

cfg_select! {
    target_os = "macos" => {
        pub(crate) use self::macos::*;
        mod macos;
    }
    windows => {
        pub(crate) use self::shared::*;
        pub(crate) use self::windows::*;
        mod shared;
        mod windows;
    }
    _ => {
        pub(crate) use self::gtk::*;
        pub(crate) use self::shared::*;
        mod gtk;
        mod shared;
    }
}

thread_local! {
    static PROXY: RefCell<Option<EventLoopProxy<AppEvent>>> = const { RefCell::new(None) };
}

/// Keeps the proxy the native controls send events to the application with, or drops it.
fn set_proxy(proxy: Option<EventLoopProxy<AppEvent>>) {
    PROXY.set(proxy);
}

/// Sends an event to the application.
fn send(event: AppEvent) {
    PROXY.with_borrow(|proxy| {
        if let Some(proxy) = proxy {
            _ = proxy.send_user_event(event);
        }
    });
}
