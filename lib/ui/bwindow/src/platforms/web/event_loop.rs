/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::Arc;

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

use super::page;
use crate::mailbox::{Mailbox, Message};
use crate::{EventLoopBuilder, LogicalPoint, LogicalSize, NativeEvent as Event, Theme};

pub(super) fn theme() -> Theme {
    let dark = page()
        .match_media("(prefers-color-scheme: dark)")
        .ok()
        .flatten()
        .is_some_and(|query| query.matches());
    if dark { Theme::Dark } else { Theme::Light }
}

// MARK: EventLoop
pub(crate) struct PlatformEventLoop {
    mailbox: Arc<Mailbox>,
}

impl PlatformEventLoop {
    /// The page has no menu bar and runs one instance per tab, so the builder options do nothing.
    pub(crate) fn new(_builder: EventLoopBuilder) -> Self {
        // Standard error goes nowhere in the browser, so log panics to the console.
        std::panic::set_hook(Box::new(|info| {
            web_sys::console::error_1(&info.to_string().into());
        }));
        Self {
            mailbox: Arc::new(Mailbox::new()),
        }
    }
}

impl Drop for PlatformEventLoop {
    fn drop(&mut self) {
        crate::dispatch::shutdown(&self.mailbox);
    }
}

impl crate::EventLoopInterface for PlatformEventLoop {
    fn theme(&self) -> Theme {
        theme()
    }

    fn primary_monitor(&self) -> PlatformMonitor {
        PlatformMonitor
    }

    fn available_monitors(&self) -> Vec<PlatformMonitor> {
        vec![PlatformMonitor]
    }

    fn run(self, event_handler: impl FnMut(Event) + 'static) -> i32 {
        crate::dispatch::start(event_handler);
        // The browser runs the event loop and the page events call back into the dispatcher,
        // so leave the program without returning, the page ignores this exception.
        std::mem::forget(self);
        wasm_bindgen::throw_str(EVENT_LOOP_STARTED)
    }

    fn create_proxy(&self) -> PlatformEventLoopProxy {
        PlatformEventLoopProxy {
            mailbox: self.mailbox.clone(),
        }
    }
}

/// The message of the exception that leaves the program once the event loop runs.
const EVENT_LOOP_STARTED: &str = "bwindow: the browser runs the event loop";

// MARK: EventLoopProxy
pub(crate) struct PlatformEventLoopProxy {
    mailbox: Arc<Mailbox>,
}

impl PlatformEventLoopProxy {
    fn send(&self, message: Message) -> bool {
        let mailbox = self.mailbox.clone();
        self.mailbox.send(message, move || {
            let deliver = Closure::once_into_js(move || {
                while let Some(message) = mailbox.pop() {
                    match message {
                        Message::User(value) => crate::dispatch::send(Event::UserEvent(value)),
                        // A page cannot close itself, so stop delivering events.
                        Message::Exit => crate::dispatch::shutdown(&mailbox),
                    }
                }
            });
            page().queue_microtask(deliver.unchecked_ref());
            true
        })
    }
}

impl crate::EventLoopProxyInterface for PlatformEventLoopProxy {
    fn send_user_event(&self, data: Box<dyn std::any::Any + Send>) -> bool {
        self.send(Message::User(data))
    }

    fn exit(&self) -> bool {
        self.send(Message::Exit)
    }
}

// MARK: Monitor
pub(crate) struct PlatformMonitor;

impl crate::MonitorInterface for PlatformMonitor {
    fn name(&self) -> String {
        "Screen".to_string()
    }

    fn position(&self) -> LogicalPoint {
        LogicalPoint::new(0.0, 0.0)
    }

    fn size(&self) -> LogicalSize {
        page()
            .screen()
            .map_or(LogicalSize::new(0.0, 0.0), |screen| {
                LogicalSize::new(
                    screen.width().unwrap_or(0) as f32,
                    screen.height().unwrap_or(0) as f32,
                )
            })
    }

    fn scale_factor(&self) -> f32 {
        page().device_pixel_ratio() as f32
    }

    fn is_primary(&self) -> bool {
        true
    }
}

// MARK: Open URL
pub(crate) fn open_url(url: &str) {
    let _ = page().open_with_url_and_target(url, "_blank");
}
