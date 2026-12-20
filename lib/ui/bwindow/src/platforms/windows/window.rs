/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::Cell;
use std::env;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::rc::Rc;

use windows_strings::wide;

#[cfg(feature = "progress_bar")]
use super::event_loop::TASKBAR_BUTTON_CREATED;
use super::event_loop::{PlatformMonitor, send_event, system_theme, with_app_id};
#[cfg(feature = "file_drop")]
use super::file_drop::handle_file_drop;
use super::headers::*;
use super::interaction::{Interaction, release_pointer_lock};
#[cfg(feature = "progress_bar")]
use super::progress_bar::ProgressBar;
#[cfg(feature = "remember_window_state")]
use super::window_state::{restore_window_state, save_window_state};
use super::{adjust_window_rect_for_dpi, dwm_set_window_attribute, system_dpi, window_dpi};
#[cfg(feature = "progress_bar")]
use crate::WindowsProgressBarState;
use crate::{
    CloseRequest, CursorIcon, LogicalPoint, LogicalSize, PointerLockError, Theme, WindowBuilder,
    WindowEvent,
};

struct WindowData {
    host: Rc<crate::content::ContentHost>,
    hwnd: Cell<HWND>,
    dpi: Cell<u32>,
    min_size: Cell<Option<LogicalSize>>,
    background_color: Cell<Option<u32>>,
    theme: Cell<Option<Theme>>,
    interaction: Interaction,
    #[cfg(feature = "remember_window_state")]
    remember_window_state: bool,
    #[cfg(feature = "progress_bar")]
    progress_bar: std::cell::RefCell<ProgressBar>,
}

thread_local! {
    static WINDOW_COUNT: Cell<usize> = const { Cell::new(0) };
}

pub(crate) struct PlatformWindow {
    id: crate::WindowId,
    data: Rc<WindowData>,
}

fn logical_to_physical(value: f32, dpi: u32) -> i32 {
    (value * dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32).round() as i32
}

fn physical_to_logical(value: i32, dpi: u32) -> f32 {
    value as f32 * USER_DEFAULT_SCREEN_DPI as f32 / dpi.max(1) as f32
}

fn calculate_window_rect(
    builder: &WindowBuilder,
    monitor: &PlatformMonitor,
    style: u32,
    dpi: u32,
) -> (RECT, bool) {
    let monitor_rect = monitor.rect();
    let mut rect = if builder.should_fullscreen {
        RECT {
            left: 0,
            top: 0,
            right: monitor_rect.right - monitor_rect.left,
            bottom: monitor_rect.bottom - monitor_rect.top,
        }
    } else {
        RECT {
            left: 0,
            top: 0,
            right: logical_to_physical(builder.size.width, dpi),
            bottom: logical_to_physical(builder.size.height, dpi),
        }
    };
    // Grows the client rect around its origin by the title bar and borders
    // SAFETY: rect is valid and style is a supported window style.
    unsafe { adjust_window_rect_for_dpi(&mut rect, style, FALSE, 0, dpi) };

    // The client area origin
    let origin = if builder.should_fullscreen {
        Some((monitor_rect.left, monitor_rect.top))
    } else if builder.should_center {
        // The whole window centered in the area without the taskbar
        let work_rect = monitor.work_rect();
        Some((
            work_rect.left + (work_rect.right - work_rect.left - (rect.right - rect.left)) / 2
                - rect.left,
            work_rect.top + (work_rect.bottom - work_rect.top - (rect.bottom - rect.top)) / 2
                - rect.top,
        ))
    } else if let Some(position) = builder.position {
        Some((
            monitor_rect.left + logical_to_physical(position.x, dpi),
            monitor_rect.top + logical_to_physical(position.y, dpi),
        ))
    } else if builder.monitor.is_some() {
        Some((
            monitor_rect.left + logical_to_physical(64.0, dpi),
            monitor_rect.top + logical_to_physical(64.0, dpi),
        ))
    } else {
        None
    };
    if let Some((x, y)) = origin {
        rect.left += x;
        rect.top += y;
        rect.right += x;
        rect.bottom += y;
    }
    (rect, origin.is_some())
}

impl WindowData {
    fn client_rect(&self, size: LogicalSize) -> RECT {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: logical_to_physical(size.width, self.dpi.get()),
            bottom: logical_to_physical(size.height, self.dpi.get()),
        };
        unsafe {
            // Custom title bars can change the non-client area without changing WS_CAPTION.
            // Measure the live frame instead of assuming the default caption dimensions.
            let mut outer = RECT::default();
            let mut client = RECT::default();
            if GetWindowRect(self.hwnd.get(), &mut outer) != FALSE
                && GetClientRect(self.hwnd.get(), &mut client) != FALSE
            {
                rect.right += (outer.right - outer.left) - (client.right - client.left);
                rect.bottom += (outer.bottom - outer.top) - (client.bottom - client.top);
                return rect;
            }
            let style = GetWindowLong(self.hwnd.get(), GWL_STYLE) as u32;
            adjust_window_rect_for_dpi(&mut rect, style, FALSE, 0, self.dpi.get());
        }
        rect
    }
}

impl PlatformWindow {
    pub(super) fn hwnd(&self) -> HWND {
        self.data.hwnd.get()
    }

    pub(crate) const fn id(&self) -> crate::WindowId {
        self.id
    }

    pub(crate) fn new(builder: &WindowBuilder, host: Rc<crate::content::ContentHost>) -> Self {
        let initial_dpi = unsafe { system_dpi() };
        let window = PlatformWindow {
            id: builder.window_id,
            data: Rc::new(WindowData {
                host: host.clone(),
                hwnd: Cell::new(null_mut()),
                dpi: Cell::new(initial_dpi),
                min_size: Cell::new(builder.min_size),
                background_color: Cell::new(builder.background_color),
                theme: Cell::new(builder.theme),
                interaction: Interaction::default(),
                #[cfg(feature = "remember_window_state")]
                remember_window_state: builder.remember_window_state,
                #[cfg(feature = "progress_bar")]
                progress_bar: Default::default(),
            }),
        };

        // Check if window class is already registered
        let instance = unsafe { GetModuleHandleW(null()) };
        let class_name = with_app_id(|app_id| match app_id {
            Some(app_id) => format!(
                "bwindow-{}.{}.{}",
                app_id.qualifier, app_id.organization, app_id.application
            ),
            None => "bwindow".to_string(),
        });
        let class_name = wide(&class_name);
        unsafe {
            let mut wndclass = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                ..Default::default()
            };
            if GetClassInfoExW(instance, class_name.as_ptr(), &mut wndclass as *mut _) != TRUE {
                // Get executable icons
                let executable_path = wide(
                    &env::current_exe()
                        .expect("Can't get current exe path")
                        .display()
                        .to_string(),
                );
                let mut large_icon = HICON::default();
                let mut small_icon = HICON::default();
                ExtractIconExW(
                    executable_path.as_ptr(),
                    0,
                    &mut large_icon,
                    &mut small_icon,
                    1,
                );

                // Register window class
                let wndclass = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(window_proc),
                    hInstance: instance,
                    hIcon: large_icon,
                    hbrBackground: GetSysColorBrush(COLOR_WINDOW) as usize,
                    lpszClassName: class_name.as_ptr(),
                    hIconSm: small_icon,
                    ..Default::default()
                };
                RegisterClassExW(&wndclass);
            }
        }

        // Create window
        let (hwnd, restored_window_state) = unsafe {
            let style = if builder.should_fullscreen {
                WS_POPUP
            } else if builder.resizable {
                WS_OVERLAPPEDWINDOW
            } else {
                WS_OVERLAPPEDWINDOW & !WS_THICKFRAME & !WS_MAXIMIZEBOX
            };

            let primary_monitor;
            let monitor = match builder.monitor {
                Some(monitor) => monitor,
                None => {
                    primary_monitor = PlatformMonitor::primary();
                    &primary_monitor
                }
            };
            let (rect, position_set) = calculate_window_rect(builder, monitor, style, initial_dpi);

            let title = wide(&builder.title);
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                style,
                if position_set {
                    rect.left
                } else {
                    CW_USEDEFAULT
                },
                if position_set {
                    rect.top
                } else {
                    CW_USEDEFAULT
                },
                rect.right - rect.left,
                rect.bottom - rect.top,
                null_mut(),
                null_mut(),
                instance,
                Rc::as_ptr(&window.data) as LPARAM,
            );
            window.data.hwnd.set(hwnd);
            // The window stays hidden from the screen until the application filled it, see
            // WM_REVEAL.
            set_cloaked(hwnd, true);
            host.set_handle(crate::NativeWindowHandle::Win32(hwnd));
            // Renderers draw into the client area, which receives the interaction.
            host.set_content(crate::NativeContentHandle::Win32(hwnd));
            #[cfg(feature = "file_drop")]
            if builder.allow_file_drop {
                DragAcceptFiles(hwnd, TRUE);
            }
            set_titlebar_theme(hwnd, builder.theme.unwrap_or_else(system_theme));

            #[cfg(feature = "remember_window_state")]
            let restored_window_state = builder.remember_window_state && restore_window_state(hwnd);
            #[cfg(not(feature = "remember_window_state"))]
            let restored_window_state = false;
            let window_dpi = window_dpi(hwnd);
            let dpi = if window_dpi == 0 {
                initial_dpi
            } else {
                window_dpi
            };
            window.data.dpi.set(dpi);
            host.scale_factor_changed(dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32);
            if !restored_window_state && dpi != initial_dpi {
                let (rect, position_set) = calculate_window_rect(builder, monitor, style, dpi);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOZORDER | SWP_NOACTIVATE | if position_set { 0 } else { SWP_NOMOVE },
                );
            }
            (hwnd, restored_window_state)
        };

        unsafe {
            if !restored_window_state {
                ShowWindow(hwnd, SW_SHOWDEFAULT);
            }
            UpdateWindow(hwnd);
            PostMessageW(hwnd, WM_REVEAL, 0, 0);
        }

        window
    }
}

impl crate::WindowInterface for PlatformWindow {
    fn close(&mut self) {
        #[cfg(feature = "remember_window_state")]
        if self.data.remember_window_state {
            save_window_state(self.hwnd());
        }
        unsafe { DestroyWindow(self.hwnd()) };
    }

    fn set_title(&mut self, title: impl AsRef<str>) {
        let title = wide(title.as_ref());
        unsafe { SetWindowTextW(self.hwnd(), title.as_ptr()) };
    }

    fn position(&self) -> LogicalPoint {
        let mut rect = RECT::default();
        unsafe { GetWindowRect(self.hwnd(), &mut rect) };
        LogicalPoint::new(
            physical_to_logical(rect.left, self.data.dpi.get()),
            physical_to_logical(rect.top, self.data.dpi.get()),
        )
    }

    fn size(&self) -> LogicalSize {
        let mut rect = RECT::default();
        unsafe { GetClientRect(self.hwnd(), &mut rect) };
        LogicalSize::new(
            physical_to_logical(rect.right - rect.left, self.data.dpi.get()),
            physical_to_logical(rect.bottom - rect.top, self.data.dpi.get()),
        )
    }

    fn set_position(&mut self, point: LogicalPoint) {
        unsafe {
            SetWindowPos(
                self.hwnd(),
                null_mut(),
                logical_to_physical(point.x, self.data.dpi.get()),
                logical_to_physical(point.y, self.data.dpi.get()),
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }

    fn center(&mut self) {
        let mut rect = RECT::default();
        unsafe { GetWindowRect(self.hwnd(), &mut rect) };
        let monitor = PlatformMonitor::new(unsafe {
            MonitorFromWindow(self.hwnd(), MONITOR_DEFAULTTONEAREST)
        });
        let work_rect = monitor.work_rect();
        unsafe {
            SetWindowPos(
                self.hwnd(),
                null_mut(),
                work_rect.left + (work_rect.right - work_rect.left - (rect.right - rect.left)) / 2,
                work_rect.top + (work_rect.bottom - work_rect.top - (rect.bottom - rect.top)) / 2,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }

    fn set_size(&mut self, size: LogicalSize) {
        let rect = self.data.client_rect(size);
        unsafe {
            SetWindowPos(
                self.hwnd(),
                null_mut(),
                0,
                0,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOREPOSITION | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE,
            )
        };
    }

    fn set_min_size(&mut self, min_size: LogicalSize) {
        self.data.min_size.set(Some(min_size));
    }

    fn set_resizable(&mut self, resizable: bool) {
        unsafe {
            let style = GetWindowLong(self.hwnd(), GWL_STYLE) as u32;
            // Fullscreen popups have no frame to change
            if style & WS_POPUP != 0 {
                return;
            }
            let flags = WS_THICKFRAME | WS_MAXIMIZEBOX;
            SetWindowLong(
                self.hwnd(),
                GWL_STYLE,
                if resizable {
                    style | flags
                } else {
                    style & !flags
                } as isize,
            );
            // The frame is cached until it is recalculated
            SetWindowPos(
                self.hwnd(),
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    fn set_theme(&mut self, theme: Theme) {
        self.data.theme.set(Some(theme));
        let host = self.data.host.clone();
        unsafe { set_titlebar_theme(self.hwnd(), theme) };
        host.theme_changed(theme);
    }

    fn set_background_color(&mut self, color: u32) {
        self.data.background_color.set(Some(color));
        unsafe { InvalidateRect(self.hwnd(), null_mut(), TRUE) };
    }

    fn set_cursor(&mut self, cursor: CursorIcon) {
        self.data.interaction.set_cursor(self.hwnd(), cursor);
    }

    fn request_pointer_lock(&mut self) -> Result<(), PointerLockError> {
        self.data.interaction.lock_pointer(self.hwnd())
    }

    fn exit_pointer_lock(&mut self) {
        release_pointer_lock();
    }

    #[cfg(feature = "progress_bar")]
    fn windows_set_progress_bar(&mut self, progress: Option<f32>, state: WindowsProgressBarState) {
        self.data
            .progress_bar
            .borrow_mut()
            .set(self.hwnd(), progress, state);
    }
}

/// Posted to a new window once it is shown. Applications attach content and native views right
/// after creating a window, before the event loop handles this message, so the first frame
/// shows the filled window instead of an empty background and later layout changes.
const WM_REVEAL: u32 = WM_USER + 17;

fn set_cloaked(hwnd: HWND, cloaked: bool) {
    let cloaked: BOOL = cloaked.into();
    unsafe {
        dwm_set_window_attribute(
            hwnd,
            DWMWA_CLOAK,
            &cloaked as *const _ as *const _,
            size_of::<BOOL>() as u32,
        );
    }
}

unsafe fn set_titlebar_theme(hwnd: HWND, theme: Theme) {
    let enabled: BOOL = (theme == Theme::Dark).into();
    // Windows 10 1809 to 1909 only know the attribute by its older value.
    for attribute in [
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1,
    ] {
        let result = unsafe {
            dwm_set_window_attribute(
                hwnd,
                attribute,
                &enabled as *const _ as *const _,
                size_of::<BOOL>() as u32,
            )
        };
        if result >= 0 {
            break;
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let data = unsafe {
        let ptr = if msg == WM_NCCREATE {
            let create = &*(l_param as *const CREATESTRUCTW);
            let ptr = create.lpCreateParams.cast::<WindowData>();
            // The HWND holds its own reference until WM_NCDESTROY.
            Rc::increment_strong_count(ptr);
            SetWindowLong(hwnd, GWL_USERDATA, ptr as isize);
            ptr
        } else {
            GetWindowLong(hwnd, GWL_USERDATA) as *mut WindowData
        };
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, w_param, l_param);
        }
        if msg == WM_NCDESTROY {
            SetWindowLong(hwnd, GWL_USERDATA, 0);
        } else {
            // A nested message can destroy the window before this callback returns.
            Rc::increment_strong_count(ptr);
        }
        Rc::from_raw(ptr)
    };
    if let Some(result) = unsafe {
        data.interaction
            .handle(hwnd, &data.host, data.dpi.get(), msg, w_param, l_param)
    } {
        return result;
    }
    match msg {
        WM_REVEAL => {
            // Paint the window and its child windows before showing them.
            unsafe { RedrawWindow(hwnd, null(), null_mut(), RDW_UPDATENOW | RDW_ALLCHILDREN) };
            set_cloaked(hwnd, false);
            0
        }
        // A minimized window holds its frame, so animations pause until it is restored.
        super::frame::WM_ANIMATION_FRAME => {
            if unsafe { IsIconic(hwnd) } == FALSE {
                data.host.animation_frame();
            }
            0
        }
        WM_PAINT => {
            // Validate the update region first, so content that requests another frame
            // during its paint pass gets exactly one more WM_PAINT and never a loop.
            let mut paint = PAINTSTRUCT::default();
            unsafe { BeginPaint(hwnd, &mut paint) };
            unsafe { EndPaint(hwnd, &paint) };
            let host = &data.host;
            if !host.paint() {
                host.event_sender().send(WindowEvent::RedrawRequested);
            }
            0
        }
        // WM_SETTINGCHANGE and WM_THEMECHANGED, including the application's color mode.
        0x001A | 0x031A => {
            let theme = data.theme.get().unwrap_or_else(system_theme);
            let host = &data.host;
            unsafe { set_titlebar_theme(hwnd, theme) };
            host.theme_changed(theme);
            if msg == 0x001A && w_param == SPI_SETWORKAREA {
                host.event_sender().send(WindowEvent::MonitorChanged);
            }
            0
        }
        // WM_DISPLAYCHANGE
        0x007E => {
            data.host.event_sender().send(WindowEvent::MonitorChanged);
            0
        }
        #[cfg(feature = "progress_bar")]
        message if message == TASKBAR_BUTTON_CREATED.load(std::sync::atomic::Ordering::Relaxed) => {
            data.progress_bar.borrow_mut().button_created(hwnd);
            0
        }
        // Keyboard input goes to the native view filling the window, or to content that
        // takes focus itself.
        WM_SETFOCUS if let Some(view) = data.host.native_view() => {
            unsafe { SetFocus(view) };
            0
        }
        WM_SETFOCUS if data.host.focus() => 0,
        WM_CREATE => {
            WINDOW_COUNT.with(|count| count.set(count.get() + 1));
            send_event(crate::Event::Window(data.host.id(), WindowEvent::Create));
            0
        }
        // Content painting the client area draws the background itself, erasing would flicker.
        WM_ERASEBKGND if data.host.has_paint() => 1,
        WM_ERASEBKGND => {
            if let Some(color) = data.background_color.get() {
                let hdc = w_param as HDC;
                let mut client_rect = RECT::default();
                unsafe { GetClientRect(hwnd, &mut client_rect) };
                let brush = unsafe {
                    CreateSolidBrush(
                        ((color & 0xFF) << 16) | (color & 0xFF00) | ((color >> 16) & 0xFF),
                    )
                };
                unsafe { FillRect(hdc, &client_rect, brush) };
                unsafe { DeleteObject(brush) };
                1
            } else {
                0
            }
        }
        // The message has the client area origin, the event reports the window origin like
        // position() and set_position()
        WM_MOVE => {
            data.host.moved();
            let mut rect = RECT::default();
            unsafe { GetWindowRect(hwnd, &mut rect) };
            send_event(crate::Event::Window(
                data.host.id(),
                WindowEvent::Move(LogicalPoint::new(
                    physical_to_logical(rect.left, data.dpi.get()),
                    physical_to_logical(rect.top, data.dpi.get()),
                )),
            ));
            0
        }
        // Minimizing keeps the content size, nothing is visible to draw.
        WM_SIZE if w_param == SIZE_MINIMIZED => 0,
        WM_SIZE => {
            let width = (l_param as u16) as i32;
            let height = ((l_param >> 16) as u16) as i32;
            let host = &data.host;
            let id = host.id();
            let dpi = data.dpi.get();
            // Native content resizing may reenter application code and drop the window.
            host.resize(width as u32, height as u32);
            if host.is_closed() {
                return 0;
            }
            send_event(crate::Event::Window(
                id,
                WindowEvent::Resize(LogicalSize::new(
                    physical_to_logical(width, dpi),
                    physical_to_logical(height, dpi),
                )),
            ));
            // Deliver the frame held while the window was minimized.
            host.animation_frame();
            0
        }
        WM_DPICHANGED => {
            data.dpi.set((w_param >> 16) as u32);
            let host = &data.host;
            let scale = data.dpi.get() as f32 / USER_DEFAULT_SCREEN_DPI as f32;
            // The new scale goes out before the resize, so content never sees the new size
            // with the old scale.
            host.scale_factor_changed(scale);
            if host.is_closed() {
                return 0;
            }
            send_event(crate::Event::Window(
                host.id(),
                WindowEvent::ScaleFactorChanged(scale),
            ));
            let window_rect = unsafe { &*(l_param as *const RECT) };
            unsafe {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    window_rect.left,
                    window_rect.top,
                    window_rect.right - window_rect.left,
                    window_rect.bottom - window_rect.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            host.request_redraw();
            0
        }
        WM_GETMINMAXINFO => {
            if let Some(min_size) = data.min_size.get() {
                let rect = data.client_rect(min_size);
                unsafe {
                    let minmax_info: *mut MINMAXINFO = l_param as *mut MINMAXINFO;
                    (*minmax_info).ptMinTrackSize.x = rect.right - rect.left;
                    (*minmax_info).ptMinTrackSize.y = rect.bottom - rect.top;
                }
            }
            0
        }
        #[cfg(feature = "file_drop")]
        WM_DROPFILES => {
            unsafe { handle_file_drop(data.host.id(), w_param as HDROP) };
            0
        }
        WM_CLOSE => {
            let request = CloseRequest::new();
            let id = data.host.id();
            crate::dispatch::send_then(
                crate::Event::Window(id, WindowEvent::CloseRequested(request.clone())),
                move || {
                    if request.default_prevented() || data.host.is_closed() {
                        return;
                    }
                    #[cfg(feature = "remember_window_state")]
                    if data.remember_window_state {
                        save_window_state(hwnd);
                    }
                    data.host.close();
                    unsafe { DestroyWindow(hwnd) };
                },
            );
            0
        }
        WM_DESTROY => {
            data.host.close();
            WINDOW_COUNT.with(|count| {
                count.set(count.get() - 1);
                if count.get() == 0 {
                    unsafe { PostQuitMessage(0) };
                }
            });
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) },
    }
}

/// Fill the client area of the window with its child window and focus it.
pub(crate) unsafe fn embed_native_view(
    window: crate::NativeWindowHandle,
    _content: Option<crate::NativeContentHandle>,
    view: crate::NativeViewHandle,
) {
    let (crate::NativeWindowHandle::Win32(window), crate::NativeViewHandle::Win32(view)) =
        (window, view)
    else {
        panic!("invalid native view handle");
    };
    let mut rect = RECT::default();
    unsafe { GetClientRect(window, &mut rect) };
    resize_native_view(view, rect.right as u32, rect.bottom as u32);
    unsafe { ShowWindow(view, SW_SHOW) };
    if unsafe { GetActiveWindow() } == window {
        unsafe { SetFocus(view) };
    }
}

/// Size the native view to the client area of its window.
pub(crate) fn resize_native_view(view: HWND, width: u32, height: u32) {
    unsafe {
        SetWindowPos(
            view,
            null_mut(),
            0,
            0,
            width as i32,
            height as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
}

pub(crate) fn config_dir() -> PathBuf {
    let project_dirs = with_app_id(|app_id| match app_id {
        Some(app_id) => directories::ProjectDirs::from(
            &app_id.qualifier,
            &app_id.organization,
            &app_id.application,
        ),
        None => directories::ProjectDirs::from_path(PathBuf::from(
            env::current_exe()
                .expect("Can't get current process name")
                .file_stem()
                .expect("Can't get current process name"),
        )),
    })
    .expect("Can't get dirs");
    project_dirs.config_dir()
}

// Whether a window is one of this application, by the window procedure of its class: the
// procedure of the window itself changes when an application or a framework like WinUI subclasses
// it. GCLP_WNDPROC is -24.
pub(super) fn is_app_window(window: HWND) -> bool {
    !window.is_null() && unsafe { GetClassLong(window, -24) } == window_proc as *const () as usize
}

// Activation runs on the UI thread after initialization, even when another process
// launched while the first window was still being built.
pub(super) fn activate() {
    unsafe extern "system" fn activate_window(window: HWND, _: LPARAM) -> BOOL {
        if is_app_window(window) && unsafe { IsWindowVisible(window) } != FALSE {
            if unsafe { IsIconic(window) } != FALSE {
                unsafe { ShowWindow(window, SW_RESTORE) };
            }
            unsafe { SetForegroundWindow(window) };
            FALSE
        } else {
            TRUE
        }
    }
    unsafe { EnumThreadWindows(GetCurrentThreadId(), activate_window, 0) };
}

// MARK: Tests
#[cfg(test)]
mod dpi_tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[test]
    fn set_size_uses_the_live_frame_for_custom_title_bars() {
        use crate::WindowInterface;

        unsafe extern "system" fn custom_frame(
            hwnd: HWND,
            msg: u32,
            w: WPARAM,
            l: LPARAM,
        ) -> LRESULT {
            if msg == 0x0083 {
                // WM_NCCALCSIZE: extend the client area into the standard caption and frame.
                return 0;
            }
            // SAFETY: Forward this window's other messages to its original procedure.
            unsafe { window_proc(hwnd, msg, w, l) }
        }

        let builder = WindowBuilder::new().title("Custom title bar size test");
        let host = crate::content::ContentHost::new(builder.window_id, None, false);
        let mut window = PlatformWindow::new(&builder, host);
        let hwnd = window.hwnd();
        // SAFETY: The replacement procedure lives for the duration of the test. FRAMECHANGED
        // asks Windows to recalculate the client area with that procedure.
        let previous = unsafe {
            let previous = SetWindowLong(hwnd, -4, custom_frame as *const () as isize);
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            previous
        };
        window.set_size(LogicalSize::new(640.0, 480.0));
        let size = window.size();
        // SAFETY: Restore the original procedure before destroying the window.
        unsafe { SetWindowLong(hwnd, -4, previous) };
        window.close();
        crate::dispatch::shutdown(&crate::mailbox::Mailbox::new());
        assert!((size.width - 640.0).abs() < 1.0);
        assert!((size.height - 480.0).abs() < 1.0);
    }

    #[test]
    fn subclassed_windows_are_still_app_windows() {
        use crate::WindowInterface;

        let builder = WindowBuilder::new().title("Subclass identification test");
        let host = crate::content::ContentHost::new(builder.window_id, None, false);
        let mut window = PlatformWindow::new(&builder, host);
        let hwnd = window.hwnd();
        assert!(is_app_window(hwnd));
        // WinUI replaces the instance procedure when it attaches to the window.
        let previous = unsafe { SetWindowLong(hwnd, -4, DefWindowProcW as *const () as isize) };
        let recognized = is_app_window(hwnd);
        unsafe { SetWindowLong(hwnd, -4, previous) };
        window.close();
        assert!(
            recognized,
            "subclassing must not disable application shortcuts"
        );
        assert!(!is_app_window(null_mut()));
    }

    #[test]
    fn redraw_requests_coalesce_until_paint_and_allow_input_first() {
        use crate::WindowInterface;

        let builder = WindowBuilder::new().title("Redraw scheduling test");
        let host = crate::content::ContentHost::new(builder.window_id, None, false);
        let mut window = PlatformWindow::new(&builder, host.clone());
        let events = Rc::new(RefCell::new(Vec::new()));
        let output = events.clone();
        crate::dispatch::start(move |event| match event {
            crate::Event::Window(_, WindowEvent::RedrawRequested) => {
                output.borrow_mut().push("paint");
            }
            crate::Event::Window(_, WindowEvent::KeyDown(_)) => {
                output.borrow_mut().push("key");
            }
            _ => {}
        });
        events.borrow_mut().clear();

        host.request_redraw();
        host.request_redraw();
        assert!(events.borrow().is_empty(), "redraw must wait for WM_PAINT");
        // Input delivered before the pending paint must reach the application first.
        unsafe { window_proc(window.hwnd(), 0x0100, 0x41, 0x001e0001) };
        unsafe { UpdateWindow(window.hwnd()) };
        assert_eq!(*events.borrow(), ["key", "paint"]);
        unsafe { UpdateWindow(window.hwnd()) };
        assert_eq!(events.borrow().len(), 2, "redraws must coalesce");

        window.close();
        crate::dispatch::shutdown(&crate::mailbox::Mailbox::new());
    }

    #[test]
    fn dpi_conversion_preserves_fractional_logical_coordinates() {
        assert!((physical_to_logical(101, 144) - 67.333_336).abs() < 0.000_01);
        assert_eq!(physical_to_logical(-3, 192), -1.5);
        assert_eq!(logical_to_physical(1.5, 192), 3);
        assert_eq!(logical_to_physical(-1.5, 192), -3);
        assert_eq!(logical_to_physical(1.5, 144), 2);
    }
}
