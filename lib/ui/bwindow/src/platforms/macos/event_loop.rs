/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::Cell;
use std::path::PathBuf;
use std::ptr::null;
use std::rc::Rc;
use std::sync::Arc;

use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject as Object, Bool};
use objc2::{class, define_class, msg_send, sel};
use objc2_core_foundation::{CFRetained, CFString, CGPoint, CGRect};

use super::headers::*;
use super::menu::create_menu_bar;
use crate::mailbox::{Mailbox, Message};
use crate::{
    CloseRequest, EventLoopBuilder, LogicalInsets, LogicalPoint, LogicalSize, NativeEvent as Event,
    Theme, WindowEvent,
};

thread_local! {
    static EXIT_REQUESTED: Cell<bool> = const { Cell::new(false) };
    static LAUNCHED: Cell<bool> = const { Cell::new(false) };
}

/// Whether the application finished launching, after which new windows are shown right away.
pub(super) fn has_launched() -> bool {
    LAUNCHED.get()
}

// MARK: AppDelegate
struct AppDelegateIvars {
    mailbox: Arc<Mailbox>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = AppDelegateIvars]
    struct AppDelegate;

    impl AppDelegate {
        #[unsafe(method_id(init))]
        fn _init(this: Allocated<Self>) -> Option<Retained<Self>> {
            unsafe {
                msg_send![
                    super(this.set_ivars(AppDelegateIvars {
                        mailbox: Arc::new(Mailbox::new()),
                    })),
                    init
                ]
            }
        }

        #[unsafe(method(applicationDidFinishLaunching:))]
        fn _did_finish_launching(&self, notification: *mut Object) { self.did_finish_launching(notification); }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        const fn _should_terminate(&self, _: *mut Object) -> Bool { Bool::NO }

        #[unsafe(method(applicationShouldTerminate:))]
        fn _application_should_terminate(&self, _: *mut Object) -> u64 { self.application_should_terminate() }

        #[unsafe(method(application:openURLs:))]
        fn _open_urls(&self, _: *mut Object, urls: *mut Object) { self.open_urls(urls); }

        #[unsafe(method(drainUserEvents))]
        fn _drain_user_events(&self) {
            // Files opened at launch arrive before the launch finishes, so user events wait
            // for it and do not overtake them.
            if !has_launched() {
                return;
            }
            while let Some(message) = self.ivars().mailbox.pop() {
                match message {
                    Message::User(value) => send_event(Event::UserEvent(value)),
                    Message::Exit => { stop(); break; }
                }
            }
        }

        #[unsafe(method(openAboutDialog:))]
        fn _open_about_dialog(&self, _: *mut Object) { self.open_about_dialog(); }

        #[cfg(feature = "menu")]
        #[unsafe(method(menuItemSelected:))]
        fn _menu_item_selected(&self, sender: *mut Object) { self.menu_item_selected(sender); }

        // Custom items follow the enabled state and title of their action.
        #[cfg(feature = "menu")]
        #[unsafe(method(validateMenuItem:))]
        fn _validate_menu_item(&self, item: *mut Object) -> Bool { Self::validate_menu_item(item) }
    }
);

impl AppDelegate {
    fn application_should_terminate(&self) -> u64 {
        let windows: *mut Object = unsafe { msg_send![NSApp, windows] };
        let count: usize = unsafe { msg_send![windows, count] };
        let ids: Vec<_> = (0..count)
            .filter_map(|index| {
                let window: *mut Object = unsafe { msg_send![windows, objectAtIndex:index] };
                super::window::window_id(window)
            })
            .collect();
        if ids.is_empty() {
            stop();
        }
        let remaining = Rc::new(Cell::new(ids.len()));
        let prevented = Rc::new(Cell::new(false));
        for id in ids {
            let request = CloseRequest::new();
            let remaining = remaining.clone();
            let prevented = prevented.clone();
            crate::dispatch::send_then(
                Event::Window(id, WindowEvent::CloseRequested(request.clone())),
                move || {
                    prevented.set(prevented.get() || request.default_prevented());
                    remaining.set(remaining.get() - 1);
                    if remaining.get() == 0 && !prevented.get() {
                        stop();
                    }
                },
            );
        }
        0 // NSTerminateCancel: return from run instead of terminating the process.
    }

    fn did_finish_launching(&self, notification: *mut Object) {
        LAUNCHED.set(true);
        unsafe {
            let application: *mut Object = msg_send![notification, object];
            let _: Bool = msg_send![application, setActivationPolicy:NS_APPLICATION_ACTIVATION_POLICY_REGULAR];
            let _: () = msg_send![application, activateIgnoringOtherApps:Bool::YES];

            let windows: *mut Object = msg_send![application, windows];
            let windows_count: usize = msg_send![windows, count];
            for i in 0..windows_count {
                let window: *mut Object = msg_send![windows, objectAtIndex:i];
                if let Some(window_id) = super::window::window_id(window) {
                    let _: () = msg_send![window, makeKeyAndOrderFront:null::<Object>()];
                    send_event(Event::Window(window_id, WindowEvent::Create));
                }
            }
        }
        // Windows built by waiting user events are shown when they are built, after the ones
        // built before the launch, so none of them is shown twice.
        let _: () = unsafe { msg_send![self, drainUserEvents] };
    }

    fn open_urls(&self, urls: *mut Object) {
        let mut paths = Vec::new();
        unsafe {
            let count: usize = msg_send![urls, count];
            for index in 0..count {
                let url: *mut Object = msg_send![urls, objectAtIndex:index];
                let is_file_url: Bool = msg_send![url, isFileURL];
                if is_file_url == Bool::YES {
                    let path: CFRetained<CFString> = msg_send![url, path];
                    paths.push(PathBuf::from(path.to_string()));
                }
            }
        }
        if !paths.is_empty() {
            send_event(Event::OpenFiles(paths));
        }
    }

    fn open_about_dialog(&self) {
        let _: () = unsafe { msg_send![NSApp, orderFrontStandardAboutPanel:null::<Object>()] };
    }

    #[cfg(feature = "menu")]
    fn menu_item_selected(&self, sender: *mut Object) {
        let action: CFRetained<CFString> = unsafe { msg_send![sender, representedObject] };
        if let Some(event) = crate::menu::action_event(action.to_string()) {
            send_event(event);
        }
    }

    #[cfg(feature = "menu")]
    fn validate_menu_item(item: *mut Object) -> Bool {
        let selector: objc2::runtime::Sel = unsafe { msg_send![item, action] };
        if selector != sel!(menuItemSelected:) {
            return Bool::YES;
        }
        let action: CFRetained<CFString> = unsafe { msg_send![item, representedObject] };
        let action = action.to_string();
        if let Some(title) = crate::menu::menu_item_title(&action) {
            let _: () = unsafe { msg_send![item, setTitle:&*CFString::from_str(&title)] };
        }
        if crate::is_menu_item_enabled(&action) {
            Bool::YES
        } else {
            Bool::NO
        }
    }
}

// MARK: EventLoop
pub(crate) struct PlatformEventLoop {
    application: Retained<Object>,
    delegate: Retained<AppDelegate>,
    theme: Theme,
}

impl PlatformEventLoop {
    pub(crate) fn new(mut builder: EventLoopBuilder) -> Self {
        // Create AppDelegate instance (registers class lazily on first call)
        let app_delegate: Retained<AppDelegate> = unsafe { msg_send![AppDelegate::class(), new] };

        // Get application
        let application = unsafe {
            let application: Retained<Object> = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![&application, setDelegate:&*app_delegate];
            application
        };

        // Create menu
        unsafe {
            create_menu_bar(
                application.as_ptr(),
                app_delegate.as_ptr().cast::<Object>(),
                &mut builder,
            );
        }

        Self {
            application,
            delegate: app_delegate,
            theme: system_theme(),
        }
    }
}

impl Drop for PlatformEventLoop {
    fn drop(&mut self) {
        crate::dispatch::shutdown(&self.delegate.ivars().mailbox);
        // Menu targets and NSApplication.delegate are non-owning. Clear the application-owned
        // references before our retained delegate is dropped.
        let current: *mut Object = unsafe { msg_send![&self.application, delegate] };
        if current == self.delegate.as_ptr().cast::<Object>() {
            unsafe {
                let _: () =
                    msg_send![&self.application, setMainMenu:std::ptr::null_mut::<Object>()];
                let _: () =
                    msg_send![&self.application, setWindowsMenu:std::ptr::null_mut::<Object>()];
                let _: () =
                    msg_send![&self.application, setHelpMenu:std::ptr::null_mut::<Object>()];
                let _: () =
                    msg_send![&self.application, setServicesMenu:std::ptr::null_mut::<Object>()];
                let _: () =
                    msg_send![&self.application, setDelegate:std::ptr::null_mut::<Object>()];
            }
        }
    }
}

// MARK: Theme
fn system_theme() -> Theme {
    unsafe {
        let application: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        let appearance: *mut Object = msg_send![application, effectiveAppearance];
        let name: CFRetained<CFString> = msg_send![appearance, name];
        if name.to_string().contains("Dark") {
            Theme::Dark
        } else {
            Theme::Light
        }
    }
}

impl crate::EventLoopInterface for PlatformEventLoop {
    fn theme(&self) -> Theme {
        self.theme
    }

    fn primary_monitor(&self) -> PlatformMonitor {
        PlatformMonitor::new(primary_screen())
    }

    fn available_monitors(&self) -> Vec<PlatformMonitor> {
        let mut monitors = Vec::new();
        unsafe {
            let screens: *mut Object = msg_send![class!(NSScreen), screens];
            let count: usize = msg_send![screens, count];
            for i in 0..count {
                let screen: *mut Object = msg_send![screens, objectAtIndex:i];
                monitors.push(PlatformMonitor::new(screen));
            }
        }
        monitors
    }

    fn run(self, event_handler: impl FnMut(Event) + 'static) -> i32 {
        crate::dispatch::start(event_handler);
        autoreleasepool(|_| unsafe {
            if !EXIT_REQUESTED.get() {
                let _: () = msg_send![&self.application, run];
            }
        });
        0
    }

    fn create_proxy(&self) -> PlatformEventLoopProxy {
        PlatformEventLoopProxy::new(self.delegate.clone())
    }
}

pub(crate) use crate::dispatch::send as send_event;

pub(super) fn allow_termination_if_last_window(closing_window: *mut Object) {
    let app_delegate: *mut Object = unsafe { msg_send![NSApp, delegate] };
    if app_delegate.is_null() {
        return;
    }
    let app_delegate_class = AppDelegate::class().cast::<AnyClass>();
    let is_ours: Bool = unsafe { msg_send![app_delegate, isKindOfClass:app_delegate_class] };
    if is_ours == Bool::NO {
        return;
    }
    let windows: *mut Object = unsafe { msg_send![NSApp, windows] };
    let count: usize = unsafe { msg_send![windows, count] };
    let has_other_window = (0..count).any(|index| unsafe {
        let window: *mut Object = msg_send![windows, objectAtIndex:index];
        window != closing_window && super::window::window_id(window).is_some()
    });
    if !has_other_window {
        stop();
    }
}

pub(super) fn stop() {
    EXIT_REQUESTED.set(true);
    let _: () = unsafe { msg_send![NSApp, stop:null::<Object>()] };
    // Wake AppKit's event fetch so stop also works from a main-run-loop callback.
    let event: *mut Object = unsafe {
        msg_send![class!(NSEvent), otherEventWithType:15usize,
            location:CGPoint::new(0.0, 0.0), modifierFlags:0usize,
            timestamp:0.0f64, windowNumber:0isize, context:null::<Object>(),
            subtype:0i16, data1:0isize, data2:0isize]
    };
    let _: () = unsafe { msg_send![NSApp, postEvent:event, atStart:Bool::YES] };
}

// MARK: EventLoopProxy
pub(crate) struct PlatformEventLoopProxy {
    delegate: Retained<AppDelegate>,
    mailbox: Arc<Mailbox>,
}

// SAFETY: Proxies only enqueue messages and schedule a selector on the main thread.
unsafe impl Send for PlatformEventLoopProxy {}
// SAFETY: The mailbox is synchronized; no delegate ivars are accessed through proxies.
unsafe impl Sync for PlatformEventLoopProxy {}

impl PlatformEventLoopProxy {
    fn new(delegate: Retained<AppDelegate>) -> Self {
        let mailbox = delegate.ivars().mailbox.clone();
        Self { delegate, mailbox }
    }

    fn send(&self, message: Message) -> bool {
        self.mailbox.send(message, || {
            let _: () = unsafe {
                msg_send![&self.delegate, performSelectorOnMainThread:sel!(drainUserEvents),
                    withObject:null::<Object>(), waitUntilDone:Bool::NO]
            };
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
/// The screen with the menu bar, its top left corner is the origin of all positions.
fn primary_screen() -> *mut Object {
    unsafe {
        let screens: *mut Object = msg_send![class!(NSScreen), screens];
        let screen: *mut Object = msg_send![screens, firstObject];
        if screen.is_null() {
            msg_send![class!(NSScreen), mainScreen]
        } else {
            screen
        }
    }
}

/// The top left corner of a rect in Cocoa screen coordinates, which start at the bottom left
/// of the primary screen.
pub(super) fn top_left(rect: CGRect) -> LogicalPoint {
    LogicalPoint::new(
        rect.origin.x as f32,
        (primary_screen_height() - rect.origin.y - rect.size.height) as f32,
    )
}

/// The Cocoa y coordinate of the top of a rect at a logical y position.
pub(super) fn cocoa_top(y: f32) -> f64 {
    primary_screen_height() - f64::from(y)
}

fn primary_screen_height() -> f64 {
    let screen = primary_screen();
    if screen.is_null() {
        return 0.0;
    }
    let frame: CGRect = unsafe { msg_send![screen, frame] };
    frame.size.height
}

pub(crate) struct PlatformMonitor {
    pub(crate) screen: Retained<Object>,
}

impl PlatformMonitor {
    pub(crate) fn new(screen: *mut Object) -> Self {
        Self {
            // SAFETY: NSScreen APIs returned a live object which is retained for this handle.
            screen: unsafe { Retained::retain(screen) }.expect("NSScreen returned null"),
        }
    }
}

impl crate::MonitorInterface for PlatformMonitor {
    fn name(&self) -> String {
        let name: CFRetained<CFString> = unsafe { msg_send![&self.screen, localizedName] };
        name.to_string()
    }

    fn position(&self) -> LogicalPoint {
        top_left(unsafe { msg_send![&self.screen, frame] })
    }

    fn size(&self) -> LogicalSize {
        let frame: CGRect = unsafe { msg_send![&self.screen, frame] };
        LogicalSize::new(frame.size.width as f32, frame.size.height as f32)
    }

    fn scale_factor(&self) -> f32 {
        let backing_scale_factor: f64 = unsafe { msg_send![&self.screen, backingScaleFactor] };
        backing_scale_factor as f32
    }

    fn is_primary(&self) -> bool {
        self.screen.as_ptr() == primary_screen()
    }

    fn safe_area(&self) -> LogicalInsets {
        let frame: CGRect = unsafe { msg_send![&self.screen, frame] };
        let visible: CGRect = unsafe { msg_send![&self.screen, visibleFrame] };
        // Cocoa screen coordinates start at the bottom left
        LogicalInsets::new(
            (frame.origin.y + frame.size.height - visible.origin.y - visible.size.height) as f32,
            (frame.origin.x + frame.size.width - visible.origin.x - visible.size.width) as f32,
            (visible.origin.y - frame.origin.y) as f32,
            (visible.origin.x - frame.origin.x) as f32,
        )
    }
}

// MARK: Open URL
pub(crate) fn open_url(url: &str) {
    let url: *mut Object =
        unsafe { msg_send![class!(NSURL), URLWithString:&*CFString::from_str(url)] };
    if !url.is_null() {
        let workspace: *mut Object = unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
        let _: Bool = unsafe { msg_send![workspace, openURL:url] };
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use objc2_core_foundation::CGSize;

    use super::*;

    #[test]
    fn top_left_positions_round_trip_through_cocoa_coordinates() {
        let size = CGSize::new(50.0, 100.0);
        let rect = CGRect::new(CGPoint::new(10.0, cocoa_top(20.0) - size.height), size);
        let point = top_left(rect);
        assert_eq!((point.x, point.y), (10.0, 20.0));
    }
}
