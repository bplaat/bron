/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ffi::c_void;
use std::mem::{self, size_of};
use std::process::exit;
use std::ptr::{null, null_mut};
#[cfg(feature = "progress_bar")]
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Once};

use windows_strings::{wide, wide_literal as w};

use super::headers::*;
use super::instance::SingleInstance;
use super::{
    common_controls, monitor_dpi, registry_value, set_process_dpi_aware, set_process_dpi_awareness,
};
use crate::mailbox::{Mailbox, Message};
use crate::{
    AppId, EventLoopBuilder, LogicalInsets, LogicalPoint, LogicalSize, NativeEvent as Event, Theme,
};

static APP_ID: Mutex<Option<AppId>> = Mutex::new(None);
#[cfg(feature = "progress_bar")]
pub(super) static TASKBAR_BUTTON_CREATED: AtomicU32 = AtomicU32::new(0);

/// Runs `f` with the app id of the event loop
pub(super) fn with_app_id<T>(f: impl FnOnce(Option<&AppId>) -> T) -> T {
    f(APP_ID
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .as_ref())
}

// MARK: EventLoop
pub(crate) struct PlatformEventLoop {
    theme: Theme,
    mailbox: Arc<Mailbox>,
    message_window: HWND,
    single_instance: Option<SingleInstance>,
    #[cfg(feature = "menu")]
    _accelerators: super::menu::Accelerators,
    // Release OLE last, after all UI resources.
    _ole: Ole,
}

impl PlatformEventLoop {
    pub(crate) fn new(builder: EventLoopBuilder) -> Self {
        // Configure the process before OLE or the event loop creates a window.
        static SETUP: Once = Once::new();
        // SAFETY: The control descriptor is valid for this call.
        SETUP.call_once(|| unsafe {
            enable_high_dpi_awareness();
            type InitCommonControlsEx =
                unsafe extern "system" fn(*const INITCOMMONCONTROLSEX) -> BOOL;
            let init = common_controls::proc(c"InitCommonControlsEx");
            assert!(!init.is_null(), "comctl32.dll did not load");
            let init = mem::transmute::<*const c_void, InitCommonControlsEx>(init);
            let controls = INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_STANDARD_CLASSES,
            };
            assert!(
                init(&controls) != FALSE,
                "InitCommonControlsEx failed: the application manifest must depend on version 6 \
                 of the common controls"
            );
        });
        let ole = Ole::new();
        unsafe {
            // Explorer creates the taskbar button asynchronously. Shell APIs must
            // not be used until the window receives this registered message.
            #[cfg(feature = "progress_bar")]
            TASKBAR_BUTTON_CREATED.store(
                RegisterWindowMessageW(w!("TaskbarButtonCreated").as_ptr()),
                Ordering::Relaxed,
            );

            let mailbox = Arc::new(Mailbox::new());
            let instance = GetModuleHandleW(null());
            let class = w!("bwindow-event-loop");
            let definition = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(message_window_proc),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            RegisterClassExW(&definition);
            let message_window = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                -3isize as HWND,
                null_mut(),
                instance,
                Arc::as_ptr(&mailbox).cast_mut().cast(),
            );
            assert!(
                !message_window.is_null(),
                "could not create event-loop message window"
            );
            let single_instance = if builder.single_instance {
                builder.app_id.as_ref().and_then(|app_id| {
                    match SingleInstance::register(
                        app_id,
                        PlatformEventLoopProxy {
                            mailbox: mailbox.clone(),
                            hwnd: message_window as usize,
                        },
                    ) {
                        Ok(Some(instance)) => Some(instance),
                        Ok(None) => exit(0),
                        Err(error) => {
                            eprintln!(
                                "Could not register or activate application instance: {error}"
                            );
                            exit(1);
                        }
                    }
                })
            } else {
                None
            };
            *APP_ID.lock().unwrap_or_else(|error| error.into_inner()) = builder.app_id;
            Self {
                theme: system_theme(),
                mailbox,
                message_window,
                _ole: ole,
                single_instance,
                #[cfg(feature = "menu")]
                _accelerators: super::menu::Accelerators::new(
                    message_window,
                    builder.menu.as_ref(),
                ),
            }
        }
    }
}

// Enable PerMonitorV2 when available without requiring Windows 10 1703
// Each function fails with access denied when an application manifest or an earlier call already
// set the DPI awareness of the process, which then stays as it is
unsafe fn enable_high_dpi_awareness() {
    type SetProcessDpiAwarenessContext = unsafe extern "system" fn(isize) -> BOOL;

    let user32 = unsafe { GetModuleHandleW(w!("user32.dll").as_ptr()) };
    if !user32.is_null() {
        let proc = unsafe { GetProcAddress(user32, c"SetProcessDpiAwarenessContext".as_ptr()) };
        if !proc.is_null() {
            // SAFETY: proc points to SetProcessDpiAwarenessContext with this signature.
            let set_context: SetProcessDpiAwarenessContext = unsafe { mem::transmute(proc) };
            if unsafe { set_context(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } != FALSE
                || unsafe { GetLastError() } == ERROR_ACCESS_DENIED
            {
                return;
            }
        }
    }

    // Windows 8.1 supports PerMonitor; Windows 7 and 8 support system DPI awareness.
    unsafe {
        let result = set_process_dpi_awareness(PROCESS_PER_MONITOR_DPI_AWARE);
        if result < 0 && result != E_ACCESSDENIED {
            set_process_dpi_aware();
        }
    }
}

// MARK: Theme
pub(super) fn system_theme() -> Theme {
    let mut apps_use_light_theme = [0; 4];
    let found = registry_value(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("AppsUseLightTheme"),
        REG_DWORD,
        &mut apps_use_light_theme,
    );
    if found && u32::from_ne_bytes(apps_use_light_theme) == 0 {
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
        unsafe extern "system" fn monitor_enum_proc(
            hmonitor: HMONITOR,
            _hdc_monitor: HDC,
            _lprc_monitor: *const RECT,
            data: LPARAM,
        ) -> BOOL {
            // EnumDisplayMonitors invokes this callback synchronously.
            let monitors = unsafe { &mut *(data as *mut Vec<PlatformMonitor>) };
            monitors.push(PlatformMonitor::new(hmonitor));
            true.into()
        }
        let mut monitors = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                null_mut(),
                null_mut(),
                monitor_enum_proc,
                &mut monitors as *mut Vec<PlatformMonitor> as LPARAM,
            );
        }
        monitors
    }

    fn run(self, event_handler: impl FnMut(Event) + 'static) -> i32 {
        crate::dispatch::start(event_handler);

        // Start message loop
        unsafe {
            let mut msg = mem::zeroed();
            loop {
                let result = GetMessageW(&mut msg, null_mut(), 0, 0);
                assert!(result >= 0, "GetMessageW failed");
                if result == 0 {
                    return msg.wParam as i32;
                }
                #[cfg(feature = "menu")]
                if super::menu::translate(&mut msg) {
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn create_proxy(&self) -> PlatformEventLoopProxy {
        PlatformEventLoopProxy {
            mailbox: self.mailbox.clone(),
            hwnd: self.message_window as usize,
        }
    }
}

pub(crate) use crate::dispatch::send as send_event;

impl Drop for PlatformEventLoop {
    fn drop(&mut self) {
        // Stop accepting activations before closing their mailbox and HWND.
        self.single_instance.take();
        crate::dispatch::shutdown(&self.mailbox);
        unsafe { DestroyWindow(self.message_window) };
    }
}

// MARK: OLE
/// Keeps OLE and its STA initialized on the UI thread
struct Ole;

impl Ole {
    fn new() -> Self {
        // SAFETY: The reserved argument must be null.
        let hr = unsafe { OleInitialize(null_mut()) };
        assert!(hr >= 0, "OleInitialize failed ({hr:#010x})");
        Self
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: Balances the successful initialization, including S_FALSE, on the UI thread.
        unsafe { OleUninitialize() };
    }
}

// MARK: EventLoopProxy
const WM_WAKE: u32 = WM_USER + 1;

unsafe extern "system" fn message_window_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = unsafe { &*(l as *const CREATESTRUCTW) };
        unsafe { SetWindowLong(hwnd, GWL_USERDATA, create.lpCreateParams as isize) };
    }
    #[cfg(feature = "menu")]
    if msg == 0x0111 && w >> 16 == 1 {
        // Defer application callbacks until synchronous WebView2 input handling returns.
        unsafe { PostMessageW(hwnd, WM_USER + 2, w & 0xffff, 0) };
        return 0;
    }
    #[cfg(feature = "menu")]
    if msg == WM_USER + 2 {
        super::menu::activate(w);
        return 0;
    }
    if msg == WM_WAKE {
        let mailbox = unsafe { &*(GetWindowLong(hwnd, GWL_USERDATA) as *const Mailbox) };
        while let Some(message) = mailbox.pop() {
            match message {
                Message::User(value) => send_event(Event::UserEvent(value)),
                Message::Activate => super::window::activate(),
                Message::Exit => {
                    unsafe { PostQuitMessage(0) };
                    break;
                }
            }
        }
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

pub(crate) struct PlatformEventLoopProxy {
    mailbox: Arc<Mailbox>,
    hwnd: usize,
}

impl PlatformEventLoopProxy {
    pub(super) fn send(&self, message: Message) -> bool {
        self.mailbox.send(message, || unsafe {
            PostMessageW(self.hwnd as HWND, WM_WAKE, 0, 0) != FALSE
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
// Reads the monitor info on every call, a resolution or taskbar change updates it
pub(crate) struct PlatformMonitor {
    hmonitor: HMONITOR,
}

impl PlatformMonitor {
    pub(crate) const fn new(hmonitor: HMONITOR) -> Self {
        Self { hmonitor }
    }

    pub(crate) fn primary() -> Self {
        Self::new(unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) })
    }

    fn info(&self) -> MONITORINFOEXW {
        let mut info = MONITORINFOEXW {
            cbSize: size_of::<MONITORINFOEXW>() as u32,
            ..Default::default()
        };
        unsafe { GetMonitorInfoW(self.hmonitor, &mut info as *mut _ as *mut _) };
        info
    }

    pub(crate) fn rect(&self) -> RECT {
        self.info().rcMonitor
    }

    // The monitor without the taskbar and docked app bars
    pub(crate) fn work_rect(&self) -> RECT {
        self.info().rcWork
    }
}

impl crate::MonitorInterface for PlatformMonitor {
    fn name(&self) -> String {
        let device = self.info().szDevice;
        let len = device
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(device.len());
        String::from_utf16_lossy(&device[..len])
    }

    fn position(&self) -> LogicalPoint {
        let (rect, scale) = (self.rect(), self.scale_factor());
        LogicalPoint::new(rect.left as f32 / scale, rect.top as f32 / scale)
    }

    fn size(&self) -> LogicalSize {
        let (rect, scale) = (self.rect(), self.scale_factor());
        LogicalSize::new(
            (rect.right - rect.left) as f32 / scale,
            (rect.bottom - rect.top) as f32 / scale,
        )
    }

    fn scale_factor(&self) -> f32 {
        unsafe {
            let mut dpi_x = USER_DEFAULT_SCREEN_DPI;
            let mut dpi_y = USER_DEFAULT_SCREEN_DPI;
            let result = monitor_dpi(self.hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            if result == S_OK {
                dpi_x as f32 / USER_DEFAULT_SCREEN_DPI as f32
            } else {
                1.0
            }
        }
    }

    fn is_primary(&self) -> bool {
        let rect = self.rect();
        rect.left == 0 && rect.top == 0
    }

    fn safe_area(&self) -> LogicalInsets {
        let (info, scale) = (self.info(), self.scale_factor());
        let (monitor, work) = (info.rcMonitor, info.rcWork);
        LogicalInsets::new(
            (work.top - monitor.top) as f32 / scale,
            (monitor.right - work.right) as f32 / scale,
            (monitor.bottom - work.bottom) as f32 / scale,
            (work.left - monitor.left) as f32 / scale,
        )
    }
}

// MARK: Open URL
pub(crate) fn open_url(url: &str) {
    let url = wide(url);
    unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open").as_ptr(),
            url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
}
