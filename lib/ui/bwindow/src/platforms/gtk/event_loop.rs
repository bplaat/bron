/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::{Cell, RefCell};
use std::env;
use std::ffi::{CStr, CString, c_char, c_void};
use std::mem::MaybeUninit;
use std::process::exit;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};

use super::headers::*;
use crate::mailbox::{Mailbox, Message};
use crate::{
    AppId, EventLoopBuilder, LogicalInsets, LogicalPoint, LogicalSize, NativeEvent as Event, Theme,
};

// MARK: EventLoop
pub(crate) struct PlatformEventLoop {
    theme: Theme,
    wake: Arc<Wake>,
    application: *mut GtkApplication,
}

impl PlatformEventLoop {
    pub(crate) fn new(builder: EventLoopBuilder) -> Self {
        let app_id_name = builder.app_id.as_ref().map(|app_id| {
            CString::new(format!(
                "{}.{}.{}",
                app_id.qualifier, app_id.organization, app_id.application
            ))
            .expect("Can't convert app id to CString")
        });

        let gtk_id = builder.app_id.as_ref().map(application_id);
        let application = unsafe {
            if let Some(ref id) = app_id_name {
                g_set_prgname(id.as_ptr());
                let name = CString::new(
                    builder
                        .app_id
                        .as_ref()
                        .expect("application id")
                        .application
                        .as_str(),
                )
                .expect("application name contains NUL");
                g_set_application_name(name.as_ptr());
            }
            let application = gtk_application_new(
                gtk_id.as_ref().map_or(null(), |id| id.as_ptr()),
                G_APPLICATION_HANDLES_OPEN
                    | if builder.single_instance {
                        0
                    } else {
                        G_APPLICATION_NON_UNIQUE
                    },
            );
            assert!(!application.is_null(), "could not create GtkApplication");
            g_signal_connect_data(
                application.cast(),
                c"activate".as_ptr(),
                activate as *const c_void,
                null(),
                null(),
                G_CONNECT_DEFAULT,
            );
            g_signal_connect_data(
                application.cast(),
                c"open".as_ptr(),
                open_files as *const c_void,
                null(),
                null(),
                G_CONNECT_DEFAULT,
            );
            let mut error = null_mut();
            assert!(
                g_application_register(application.cast(), null_mut(), &mut error) != 0,
                "could not register GtkApplication"
            );
            if g_application_get_is_remote(application.cast()) != 0 {
                let status = run_application(application);
                g_object_unref(application.cast());
                exit(status);
            }
            if let Some(ref id) = app_id_name {
                gtk_window_set_default_icon_name(id.as_ptr());
            }
            #[cfg(feature = "menu")]
            let menu = builder.menu;
            #[cfg(not(feature = "menu"))]
            let menu = None;
            APPLICATION.set(application);
            // GTK quits an application without windows, so hold it until the first window,
            // which applications may create before running or after loading something.
            g_application_hold(application.cast());
            LAUNCH_HOLD.set(true);
            super::menu::register(application, menu);
            APP_ID.set(builder.app_id);
            application
        };
        Self {
            application,
            theme: system_theme(),
            wake: Arc::new(Wake {
                mailbox: Mailbox::new(),
                source: Mutex::new(None),
            }),
        }
    }
}

fn application_id(id: &AppId) -> CString {
    let id = format!("{}.{}.{}", id.qualifier, id.organization, id.application);
    let id = id
        .split('.')
        .map(|part| {
            if part.starts_with(|c: char| c.is_ascii_digit()) {
                format!("_{part}")
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(".");
    let id = CString::new(id).expect("application id contains NUL");
    assert!(
        unsafe { g_application_id_is_valid(id.as_ptr()) } != 0,
        "invalid GTK application id"
    );
    id
}

pub(super) fn application() -> *mut GtkApplication {
    APPLICATION.get()
}

// Registration has already run startup. GApplication performs initial activation/open
// delivery and owns the main loop, including single-instance D-Bus requests.
unsafe fn run_application(application: *mut GtkApplication) -> i32 {
    let args = env::args_os()
        .enumerate()
        // Application-specific options and their values are not file requests.
        .take_while(|(index, arg)| *index == 0 || !arg.as_encoded_bytes().starts_with(b"-"))
        .map(|(_, arg)| arg)
        .map(|arg| CString::new(arg.as_encoded_bytes()).expect("argument contains NUL"))
        .collect::<Vec<_>>();
    let mut argv = args
        .iter()
        .map(|arg| arg.as_ptr() as *mut c_char)
        .collect::<Vec<_>>();
    argv.push(null_mut());
    unsafe { g_application_run(application.cast(), args.len() as i32, argv.as_mut_ptr()) }
}

extern "C" fn activate(application: *mut GtkApplication, _: *mut c_void) {
    unsafe {
        let window = gtk_application_get_active_window(application);
        if !window.is_null() {
            gtk_window_present(window);
        }
    }
}

extern "C" fn open_files(
    application: *mut GtkApplication,
    files: *const *mut GFile,
    count: i32,
    _: *const c_char,
    _: *mut c_void,
) {
    let mut paths = Vec::new();
    for index in 0..count {
        unsafe {
            let path = g_file_get_path(*files.add(index as usize));
            if !path.is_null() {
                use std::os::unix::ffi::OsStrExt;
                paths.push(std::path::PathBuf::from(std::ffi::OsStr::from_bytes(
                    CStr::from_ptr(path).to_bytes(),
                )));
                g_free(path.cast());
            }
        }
    }
    if !paths.is_empty() {
        send_event(Event::OpenFiles(paths));
    }
    activate(application, null_mut());
}

// MARK: Theme
pub(super) fn system_theme() -> Theme {
    let settings = unsafe { gtk_settings_get_default() };
    let mut prefer_dark = 0i32;
    let mut theme_name: *mut c_char = null_mut();
    unsafe {
        g_object_get(
            settings as *mut GObject,
            c"gtk-application-prefer-dark-theme".as_ptr(),
            &mut prefer_dark,
            c"gtk-theme-name".as_ptr(),
            &mut theme_name,
            null::<c_void>(),
        );
    }
    let theme_name_is_dark = if theme_name.is_null() {
        false
    } else {
        let is_dark = unsafe { CStr::from_ptr(theme_name) }
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains("dark");
        unsafe { g_free(theme_name as *mut c_void) };
        is_dark
    };
    if prefer_dark != 0 || theme_name_is_dark {
        Theme::Dark
    } else {
        Theme::Light
    }
}

impl crate::EventLoopInterface for PlatformEventLoop {
    fn theme(&self) -> Theme {
        self.theme
    }

    fn primary_monitor(&self) -> PlatformMonitor {
        PlatformMonitor::primary()
    }

    fn available_monitors(&self) -> Vec<PlatformMonitor> {
        PlatformMonitor::all()
    }

    fn run(self, event_handler: impl FnMut(Event) + 'static) -> i32 {
        crate::dispatch::start(event_handler);

        if !EXIT_REQUESTED.get() {
            unsafe { run_application(self.application) }
        } else {
            0
        }
    }

    fn create_proxy(&self) -> PlatformEventLoopProxy {
        PlatformEventLoopProxy(self.wake.clone())
    }
}

pub(crate) use crate::dispatch::send as send_event;

thread_local! {
    static EXIT_REQUESTED: Cell<bool> = const { Cell::new(false) };
    static LAUNCH_HOLD: Cell<bool> = const { Cell::new(false) };
    static APPLICATION: Cell<*mut GtkApplication> = const { Cell::new(null_mut()) };
    static APP_ID: RefCell<Option<AppId>> = const { RefCell::new(None) };
}

/// Run `f` with the application id of the event loop
#[cfg(any(feature = "progress_bar", feature = "remember_window_state"))]
pub(super) fn with_app_id<T>(f: impl FnOnce(Option<&AppId>) -> T) -> T {
    APP_ID.with_borrow(|app_id| f(app_id.as_ref()))
}

/// Let the application quit when its windows close, once it has a window.
pub(super) fn release_launch_hold() {
    if LAUNCH_HOLD.replace(false) {
        unsafe { g_application_release(application().cast()) };
    }
}

pub(super) fn stop() {
    EXIT_REQUESTED.set(true);
    APPLICATION.with(|application| {
        let application = application.get();
        if !application.is_null() {
            unsafe { g_application_quit(application.cast()) };
        }
    });
}

struct Wake {
    mailbox: Mailbox,
    source: Mutex<Option<u32>>,
}

impl Drop for PlatformEventLoop {
    fn drop(&mut self) {
        crate::dispatch::shutdown(&self.wake.mailbox);
        APPLICATION.set(null_mut());
        if let Some(id) = self
            .wake
            .source
            .lock()
            .expect("event source poisoned")
            .take()
        {
            unsafe { g_source_remove(id) };
        }
        unsafe { g_object_unref(self.application.cast()) };
    }
}

// MARK: EventLoopProxy
pub(crate) struct PlatformEventLoopProxy(Arc<Wake>);

impl PlatformEventLoopProxy {
    fn send(&self, message: Message) -> bool {
        self.0.mailbox.send(message, || {
            let mut source = self.0.source.lock().expect("event source poisoned");
            if source.is_none() {
                let data = Arc::into_raw(self.0.clone()) as *mut c_void;
                let id = unsafe { g_idle_add_full(0, wake_callback, data, drop_wake) };
                if id == 0 {
                    drop_wake(data);
                    return false;
                }
                *source = Some(id);
            }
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

extern "C" fn wake_callback(data: *mut c_void) -> i32 {
    let wake = unsafe { &*data.cast::<Wake>() };
    *wake.source.lock().expect("event source poisoned") = None;
    while let Some(message) = wake.mailbox.pop() {
        match message {
            Message::User(value) => send_event(Event::UserEvent(value)),
            Message::Exit => {
                stop();
                break;
            }
        }
    }
    0
}

extern "C" fn drop_wake(data: *mut c_void) {
    unsafe { drop(Arc::from_raw(data.cast::<Wake>())) };
}

// MARK: Monitor
cfg_select! {
    gtk3_22 => {
        pub(crate) struct PlatformMonitor {
            pub(crate) monitor: *mut GdkMonitor,
        }

        impl PlatformMonitor {
            pub(crate) const fn new(monitor: *mut GdkMonitor) -> Self {
                Self { monitor }
            }
        }
    }
    _ => {
        pub(crate) struct PlatformMonitor {
            pub(crate) index: i32,
        }

        impl PlatformMonitor {
            pub(crate) const fn new(index: i32) -> Self {
                Self { index }
            }
        }
    }
}

impl PlatformMonitor {
    pub(super) fn all() -> Vec<Self> {
        cfg_select! {
            gtk3_22 => unsafe {
                let display = gdk_display_get_default();
                (0..gdk_display_get_n_monitors(display))
                    .map(|i| Self::new(gdk_display_get_monitor(display, i)))
                    .collect()
            },
            _ => unsafe {
                let screen = gdk_screen_get_default();
                (0..gdk_screen_get_n_monitors(screen))
                    .map(Self::new)
                    .collect()
            },
        }
    }

    pub(super) fn primary() -> Self {
        cfg_select! {
            gtk3_22 => unsafe {
                let display = gdk_display_get_default();
                let monitor = gdk_display_get_primary_monitor(display);
                // Null when no primary is set
                Self::new(if monitor.is_null() {
                    gdk_display_get_monitor(display, 0)
                } else {
                    monitor
                })
            },
            _ => unsafe {
                // -1 when no primary is set
                Self::new(gdk_screen_get_primary_monitor(gdk_screen_get_default()).max(0))
            },
        }
    }

    // Returns the screen rectangle for this monitor.
    pub(super) fn rect(&self) -> GdkRectangle {
        let mut rect = MaybeUninit::<GdkRectangle>::uninit();
        cfg_select! {
            gtk3_22 => unsafe { gdk_monitor_get_geometry(self.monitor, rect.as_mut_ptr()) },
            _ => unsafe {
                gdk_screen_get_monitor_geometry(
                    gdk_screen_get_default(),
                    self.index,
                    rect.as_mut_ptr(),
                )
            },
        }
        unsafe { rect.assume_init() }
    }

    // Returns the screen rectangle without panels and docks.
    pub(super) fn work_rect(&self) -> GdkRectangle {
        let mut rect = MaybeUninit::<GdkRectangle>::uninit();
        cfg_select! {
            gtk3_22 => unsafe { gdk_monitor_get_workarea(self.monitor, rect.as_mut_ptr()) },
            _ => unsafe {
                gdk_screen_get_monitor_workarea(
                    gdk_screen_get_default(),
                    self.index,
                    rect.as_mut_ptr(),
                )
            },
        }
        unsafe { rect.assume_init() }
    }
}

impl crate::MonitorInterface for PlatformMonitor {
    fn name(&self) -> String {
        cfg_select! {
            gtk3_22 => unsafe {
                // Virtual monitors have no model
                let model = gdk_monitor_get_model(self.monitor);
                if model.is_null() {
                    "Monitor".to_owned()
                } else {
                    CStr::from_ptr(model).to_string_lossy().into_owned()
                }
            },
            _ => unsafe {
                let ptr = gdk_screen_get_monitor_plug_name(gdk_screen_get_default(), self.index);
                if ptr.is_null() {
                    format!("Monitor {}", self.index)
                } else {
                    let name = CStr::from_ptr(ptr).to_string_lossy().into_owned();
                    g_free(ptr as *mut c_void);
                    name
                }
            },
        }
    }

    fn position(&self) -> LogicalPoint {
        let rect = self.rect();
        let primary_rect = PlatformMonitor::primary().rect();
        LogicalPoint::new(
            (rect.x - primary_rect.x) as f32,
            (rect.y - primary_rect.y) as f32,
        )
    }

    fn size(&self) -> LogicalSize {
        let rect = self.rect();
        LogicalSize::new(rect.width as f32, rect.height as f32)
    }

    fn scale_factor(&self) -> f32 {
        cfg_select! {
            gtk3_22 => unsafe { gdk_monitor_get_scale_factor(self.monitor) as f32 },
            _ => unsafe {
                gdk_screen_get_monitor_scale_factor(gdk_screen_get_default(), self.index) as f32
            },
        }
    }

    fn is_primary(&self) -> bool {
        cfg_select! {
            gtk3_22 => unsafe { gdk_monitor_is_primary(self.monitor) },
            _ => unsafe { gdk_screen_get_primary_monitor(gdk_screen_get_default()) == self.index },
        }
    }

    fn safe_area(&self) -> LogicalInsets {
        let (monitor, work) = (self.rect(), self.work_rect());
        LogicalInsets::new(
            (work.y - monitor.y) as f32,
            ((monitor.x + monitor.width) - (work.x + work.width)) as f32,
            ((monitor.y + monitor.height) - (work.y + work.height)) as f32,
            (work.x - monitor.x) as f32,
        )
    }
}

// MARK: Open URL
pub(crate) fn open_url(url: &str) {
    let Ok(uri) = CString::new(url) else {
        return;
    };
    cfg_select! {
        gtk3_22 => {
            _ = unsafe { gtk_show_uri_on_window(null_mut(), uri.as_ptr(), 0, null_mut()) };
        }
        _ => {
            _ = unsafe { gtk_show_uri(gdk_screen_get_default(), uri.as_ptr(), 0, null_mut()) };
        }
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn application_ids_escape_numeric_components_for_dbus() {
        for (application, expected) in [
            ("Reversi", "nl.bplaat.Reversi"),
            ("2048", "nl.bplaat._2048"),
        ] {
            let id = AppId {
                qualifier: "nl".into(),
                organization: "bplaat".into(),
                application: application.into(),
            };
            assert_eq!(application_id(&id).to_str().expect("ASCII id"), expected);
        }
    }
}
