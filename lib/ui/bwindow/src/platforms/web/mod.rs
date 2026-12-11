/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The web platform: every window is a canvas that fills the page.

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{AddEventListenerOptions, Event, EventTarget};

pub(crate) use crate::platforms::web::event_loop::{
    PlatformEventLoop, PlatformEventLoopProxy, PlatformMonitor, open_url,
};
pub(crate) use crate::platforms::web::frame::FrameSource;
pub(crate) use crate::platforms::web::window::{PlatformWindow, canvas};

mod event_loop;
mod frame;
mod input;
mod window;

/// The window of the page.
fn page() -> web_sys::Window {
    web_sys::window().expect("a browser window")
}

/// An event listener, removed when dropped.
struct Listener {
    target: EventTarget,
    kind: &'static str,
    callback: Closure<dyn FnMut(Event)>,
}

impl Listener {
    /// The listener can prevent the default action, such as scrolling the page.
    fn new<E: JsCast>(
        target: &EventTarget,
        kind: &'static str,
        mut callback: impl FnMut(E) + 'static,
    ) -> Self {
        let callback = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            callback(event.unchecked_into());
        });
        let options = AddEventListenerOptions::new();
        options.set_passive(false);
        let _ = target.add_event_listener_with_callback_and_add_event_listener_options(
            kind,
            callback.as_ref().unchecked_ref(),
            &options,
        );
        Self {
            target: target.clone(),
            kind,
            callback,
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self
            .target
            .remove_event_listener_with_callback(self.kind, self.callback.as_ref().unchecked_ref());
    }
}
