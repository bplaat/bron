/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The classic view of the `winxp` and `win7` targets, where WinUI does not load: Win32 common
//! controls that look native from Windows XP to Windows 11. A window fills the window with the
//! toolbar at its top, with icons at the size of the display scale, and the status bar
//! at its bottom, and between them the panels and a canvas that draws the visible part of the
//! media over a checkerboard with bcanvas, Direct2D or GDI+ on Windows XP. The canvas scrolls with
//! its scroll bars, the wheel and keys, magnifies with Control and the wheel around the pointer,
//! and pans when the media is dragged. While editing, the toolbar shows the edit buttons and a
//! small tool window below its button the controls of the open tool.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::Once;

use bcanvas::HwndCanvas;
use bwindow::{NativeViewHandle, NativeWindowHandle, Theme, Window, WindowAttachment, WindowId};
use imageview_core::{InfoSection, Media, WHEEL_ZOOM_RATE};
use windows_strings::{PCWSTR, w, wide};

use self::headers::*;
use self::panels::Panels;
#[cfg(feature = "edit")]
use self::tool::ToolPanel;
use self::toolbar::{ButtonState, FILTERS_MENU, Toolbar};
use super::{Panel, send};
use crate::AppEvent;
use crate::viewport::{Axis, LINE, Step, Viewport};

mod alert;
#[cfg(feature = "edit")]
mod edit;
mod headers;
mod icons;
mod panels;
#[cfg(feature = "edit")]
mod tool;
mod toolbar;

const CONTENT_CLASS: PCWSTR = w!("ImageViewClassic");
const CANVAS_CLASS: PCWSTR = w!("ImageViewCanvas");
const TOOLBAR_ID: usize = 1;
const STATUS_ID: usize = 2;
const SIDEBAR_ID: usize = 3;
const INFO_ID: usize = 4;
const ANIMATION_TIMER: usize = 1;
const BUTTONS_TIMER: usize = 2;
// How often the toolbar buttons follow the menu items of their actions, which the application
// changes after its events.
const BUTTONS_INTERVAL_MS: u32 = 150;
// How often a paused animation checks whether its window shows again.
const PAUSED_INTERVAL_MS: u32 = 250;
// Posted to the content to show the alert of the view outside of the event that asked for it.
const WM_SHOW_ALERT: u32 = WM_APP + 2;
// The widths of the status bar parts of the page, the magnification and the progress bar, in
// logical pixels, the size of the media takes the rest.
const STATUS_PARTS: [f64; 3] = [120.0, 70.0, 140.0];

/// Prepares the common controls and window classes of the classic view.
pub(super) fn init() {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES
                | ICC_BAR_CLASSES
                | ICC_UPDOWN_CLASS
                | ICC_PROGRESS_CLASS
                | ICC_COOL_CLASSES
                | ICC_STANDARD_CLASSES,
        };
        // SAFETY: The structure is valid for the call.
        let initialized = unsafe { InitCommonControlsEx(&controls) } != 0;
        assert!(initialized, "InitCommonControlsEx failed");
        register_class(CONTENT_CLASS, content_proc, COLOR_BTNFACE, 0);
        register_class(CANVAS_CLASS, canvas_proc, -1, CS_DBLCLKS);
        #[cfg(feature = "edit")]
        tool::register_class();
    });
}

/// Registers a window class with a window procedure and a system color for its background, or
/// none for -1.
pub(super) fn register_class(name: PCWSTR, proc: WNDPROC, color: i32, style: u32) {
    // SAFETY: The class structure is valid and its name is copied by the system.
    unsafe {
        let atom = RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style,
            lpfnWndProc: proc,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(null()),
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: if color < 0 {
                null_mut()
            } else {
                GetSysColorBrush(color)
            },
            lpszMenuName: null(),
            lpszClassName: name.as_ptr(),
            hIconSm: null_mut(),
        });
        assert!(atom != 0, "could not register a classic view class");
    }
}

/// Creates a child window of a class.
pub(super) fn create_child(
    parent: HWND,
    class: PCWSTR,
    text: &str,
    (ex_style, style): (u32, u32),
    id: usize,
) -> HWND {
    let text = wide(text);
    // SAFETY: The class is registered, the parent is alive and the text lives through the call.
    unsafe {
        CreateWindowExW(
            ex_style,
            class.as_ptr(),
            text.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            0,
            0,
            parent,
            id as *mut c_void,
            GetModuleHandleW(null()),
            null_mut(),
        )
    }
}

/// The message font of the system for a display scale, bold when asked, deleted when dropped.
pub(super) struct Font(*mut c_void);

impl Font {
    pub(super) fn message(scale: f64, bold: bool) -> Self {
        // SAFETY: The structure has the size of Windows XP, which every version fills.
        let mut font = unsafe {
            let mut metrics: NONCLIENTMETRICSW = std::mem::zeroed();
            metrics.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
            SystemParametersInfoW(
                SPI_GETNONCLIENTMETRICS,
                metrics.cbSize,
                (&raw mut metrics).cast(),
                0,
            );
            metrics.lfMessageFont
        };
        // The metrics are for the scale of the system, a window of Windows 10 can have another.
        let system = f64::from(system_dpi()) / 96.0;
        font.lfHeight = (f64::from(font.lfHeight) * scale / system).round() as i32;
        if bold {
            font.lfWeight = FW_BOLD;
        }
        // SAFETY: The structure is valid for the call.
        Self(unsafe { CreateFontIndirectW(&font) })
    }

    pub(super) const fn handle(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: The font is owned and its windows are destroyed before it.
        unsafe { DeleteObject(self.0) };
    }
}

// The DPI of the system, which the system metrics are in.
fn system_dpi() -> u32 {
    // SAFETY: Without a window this is the DPI of the screen.
    unsafe { GetDpiForWindow(null_mut()) }.max(96)
}

thread_local! {
    // The room the toolbar, the status bar and the sunken edge of the canvas take around the
    // media, in logical pixels, as the last view measured it.
    static CHROME: Cell<(f32, f32)> = const { Cell::new((0.0, 0.0)) };
}

/// The room a classic view takes around the media in a window, in logical pixels.
pub(super) fn content_chrome() -> (f32, f32) {
    CHROME.get()
}

/// The size of the client area of a window in pixels.
pub(super) fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut rect = RECT::default();
    // SAFETY: Reading the client area of a window has no other preconditions.
    unsafe { GetClientRect(hwnd, &mut rect) };
    (rect.right, rect.bottom)
}

// The height of a window in pixels.
fn window_height(hwnd: HWND) -> i32 {
    let mut rect = RECT::default();
    // SAFETY: Reading the rectangle of a window has no other preconditions.
    unsafe { GetWindowRect(hwnd, &mut rect) };
    rect.bottom - rect.top
}

/// The state of a classic view, kept by its windows.
pub(super) struct State {
    window: HWND,
    content: HWND,
    canvas: HWND,
    toolbar: Toolbar,
    status: HWND,
    progress: HWND,
    panels: Panels,
    #[cfg_attr(
        not(feature = "edit"),
        allow(dead_code, reason = "the panels show their text in it while they live")
    )]
    font: Font,
    #[cfg(feature = "edit")]
    bold: Font,
    painter: RefCell<Option<HwndCanvas>>,
    viewport: RefCell<Viewport>,
    // Whether the first media is decoded, and whether an edit is applied in the background.
    loaded: Cell<bool>,
    busy: Cell<bool>,
    // Whether the shown media can be edited, and whether it is being edited.
    editable: Cell<bool>,
    editing: Cell<bool>,
    // Whether the media is held by a drag that pans it.
    dragging: Cell<bool>,
    // The shown page and how many there are.
    page: Cell<(usize, usize)>,
    // The alert to show for a window: its title, description and whether it asks to save.
    alert: RefCell<Option<(WindowId, String, String, bool)>>,
    #[cfg(feature = "edit")]
    tool: RefCell<Option<ToolPanel>>,
}

/// The classic media view of a window.
pub(crate) struct MediaView {
    state: Rc<State>,
    _attachment: WindowAttachment,
}

impl MediaView {
    /// Fills the window with the toolbar, the canvas with the media zoomed to fit and the status
    /// bar.
    pub(crate) fn new(window: &Window, media: Option<Media>) -> Self {
        let loading = media.is_none();
        let attachment = window.attach_content().expect("window has no content yet");
        // SAFETY: The window is open while its attachment is.
        let Some(NativeWindowHandle::Win32(parent)) = (unsafe { attachment.window_handle() })
        else {
            panic!("expected a Win32 window");
        };
        let content = create_child(
            parent,
            CONTENT_CLASS,
            "",
            (WS_EX_CONTROLPARENT, WS_CLIPCHILDREN | WS_CLIPSIBLINGS),
            0,
        );
        assert!(!content.is_null(), "could not create the classic view");
        // SAFETY: The content is alive.
        let scale = f64::from(unsafe { GetDpiForWindow(content) }.max(96)) / 96.0;
        let font = Font::message(scale, false);
        let toolbar = Toolbar::new(content, TOOLBAR_ID, scale);
        let status = create_child(
            content,
            w!("msctls_statusbar32"),
            "",
            (0, WS_CLIPSIBLINGS | SBARS_SIZEGRIP),
            STATUS_ID,
        );
        let progress = create_child(status, w!("msctls_progress32"), "", (0, PBS_MARQUEE), 0);
        let canvas = create_child(
            content,
            CANVAS_CLASS,
            "",
            // Sunken into the window like the picture of the Windows Picture and Fax Viewer.
            (
                WS_EX_CLIENTEDGE,
                WS_CLIPSIBLINGS | WS_TABSTOP | WS_HSCROLL | WS_VSCROLL,
            ),
            0,
        );
        // SAFETY: The progress bar is alive, it hides until it is needed.
        unsafe {
            ShowWindow(progress, SW_HIDE);
            SendMessageW(progress, PBM_SETMARQUEE, 1, 30);
        }
        let state = Rc::new(State {
            window: parent,
            content,
            canvas,
            toolbar,
            status,
            progress,
            panels: Panels::new(
                window.id(),
                content,
                (SIDEBAR_ID, INFO_ID),
                font.handle(),
                scale,
            ),
            #[cfg(feature = "edit")]
            bold: Font::message(scale, true),
            font,
            // SAFETY: The canvas outlives the painter, which the view drops first.
            painter: RefCell::new(Some(unsafe { HwndCanvas::new(canvas) })),
            viewport: RefCell::new(Viewport::new(media.clone(), (1.0, 1.0))),
            loaded: Cell::new(!loading),
            busy: Cell::new(false),
            editable: Cell::new(media.is_some_and(|media| media.is_still())),
            editing: Cell::new(false),
            dragging: Cell::new(false),
            page: Cell::new((0, 1)),
            alert: RefCell::new(None),
            #[cfg(feature = "edit")]
            tool: RefCell::new(None),
        });
        // SAFETY: The windows forget the state before the view frees it.
        unsafe {
            SetWindowLong(content, GWLP_USERDATA, Rc::as_ptr(&state) as isize);
            SetWindowLong(canvas, GWLP_USERDATA, Rc::as_ptr(&state) as isize);
            attachment.set_native_view(NativeViewHandle::Win32(content));
            SetTimer(content, BUTTONS_TIMER, BUTTONS_INTERVAL_MS, null());
            SetFocus(canvas);
        }
        state.layout();
        CHROME.set(state.chrome());
        state.zoom(Viewport::zoom_to_fit);
        state.update_buttons();
        state.start_animation();
        Self {
            state,
            _attachment: attachment,
        }
    }

    /// Replaces the media, keeping the zoom or fitting it to the window.
    pub(crate) fn set_media(&mut self, media: Media, zoom_to_fit: bool) {
        let state = &self.state;
        state.editable.set(media.is_still());
        state.loaded.set(true);
        state.viewport.borrow_mut().set_media(media, zoom_to_fit);
        state.update_view();
        state.update_buttons();
        state.start_animation();
    }

    /// The shown media.
    pub(crate) fn media(&self) -> Media {
        self.state.viewport.borrow().media().clone()
    }

    /// Shows an alert once the event that asked for it is handled, like the dialogs of WinUI.
    pub(crate) fn show_alert(&mut self, id: WindowId, title: &str, description: &str, save: bool) {
        *self.state.alert.borrow_mut() = Some((id, title.into(), description.into(), save));
        // SAFETY: Posting to a destroyed window does nothing.
        unsafe { PostMessageW(self.state.content, WM_SHOW_ALERT, 0, 0) };
    }

    /// The alert is closed by the time its answer arrives, the canvas gets the keys again.
    pub(crate) fn close_alert(&mut self) {
        // SAFETY: The canvas is alive while the view is.
        unsafe { SetFocus(self.state.canvas) };
    }

    /// Magnifies by `factor`, keeping the middle of the visible area in place.
    pub(crate) fn zoom_by(&self, factor: f64) {
        self.state.zoom(|viewport| viewport.zoom_by(factor, None));
    }

    /// Shows the media at its natural size.
    pub(crate) fn actual_size(&self) {
        self.state.zoom(Viewport::actual_size);
    }

    /// Shows all of the media.
    pub(crate) fn zoom_to_fit(&self) {
        self.state.zoom(Viewport::zoom_to_fit);
    }

    /// Common controls keep the colors of the classic and visual styles in dark mode, so the
    /// checkerboard stays light with them.
    pub(crate) const fn theme_changed(&self, _theme: Theme) {}

    /// Lists the pages of a file with several in the sidebar with one selected, or hides it.
    pub(crate) fn set_pages(&self, pages: &[Media], page: usize) {
        let state = &self.state;
        let shown = state.panels.widths(state.scale());
        state.panels.set_pages(pages, page, state.scale());
        state.page.set((page, pages.len()));
        state.layout();
        // The media fits the space that is left when the sidebar comes or goes.
        if state.panels.widths(state.scale()) != shown {
            state.zoom(Viewport::zoom_to_fit);
        }
        state.update_buttons();
    }

    /// Selects the shown page in the sidebar.
    pub(crate) fn select_page(&self, page: usize) {
        let state = &self.state;
        state.panels.select(page);
        state.page.set((page, state.page.get().1));
        state.update_status();
    }

    /// Opens or closes the sidebar with the pages, when there is one.
    pub(crate) fn toggle_sidebar(&self) {
        self.state.panels.toggle(Panel::Pages);
        self.state.layout();
        self.state.update_buttons();
    }

    /// Opens or closes the list with the information about the image.
    pub(crate) fn toggle_info(&self) {
        self.state.panels.toggle(Panel::Info);
        self.state.layout();
        self.state.update_buttons();
    }

    /// Lists the information about the image.
    pub(crate) fn set_info(&self, sections: &[InfoSection]) {
        self.state.panels.set_sections(sections);
    }
}

impl Drop for MediaView {
    fn drop(&mut self) {
        #[cfg(feature = "edit")]
        self.close_tool();
        let state = &self.state;
        // The painter draws into the canvas, which goes with the content.
        state.painter.borrow_mut().take();
        // SAFETY: The windows forget the state before it is freed, destroying the content
        // destroys the controls inside it.
        unsafe {
            if IsWindow(state.content) != 0 {
                for hwnd in [state.content, state.canvas] {
                    SetWindowLong(hwnd, GWLP_USERDATA, 0);
                }
                DestroyWindow(state.content);
            }
        }
    }
}

impl State {
    pub(super) fn scale(&self) -> f64 {
        // SAFETY: The content is alive while the state is.
        f64::from(unsafe { GetDpiForWindow(self.content) }.max(96)) / 96.0
    }

    // Places the toolbar, status bar, panels, tool and canvas in the content.
    pub(super) fn layout(&self) {
        let (width, height) = client_size(self.content);
        let scale = self.scale();
        let top = self.toolbar.layout();
        // SAFETY: The status bar places itself at the bottom of the content.
        unsafe { SendMessageW(self.status, WM_SIZE, 0, 0) };
        let bottom = (height - window_height(self.status)).max(top);
        self.layout_status(width, scale);
        self.panels.layout((width, top, bottom), scale);
        let (left, right) = self.panels.widths(scale);
        // SAFETY: The canvas is alive, its size change follows below.
        unsafe {
            MoveWindow(
                self.canvas,
                left,
                top,
                (width - left - right).max(0),
                bottom - top,
                1,
            );
        }
    }

    // The room the toolbar, the status bar and the sunken edge of the canvas take around the
    // media, in logical pixels.
    fn chrome(&self) -> (f32, f32) {
        let mut edge = RECT::default();
        // SAFETY: The rectangle is valid for the call.
        unsafe { AdjustWindowRectEx(&mut edge, WS_CHILD, 0, WS_EX_CLIENTEDGE) };
        let (toolbar, status) = (self.toolbar.layout(), window_height(self.status));
        let scale = self.scale();
        let logical = |pixels: i32| (f64::from(pixels) / scale) as f32;
        (
            logical(edge.right - edge.left),
            logical(toolbar + status + edge.bottom - edge.top),
        )
    }

    // Divides the status bar into the size of the media, the page, the magnification and the
    // progress bar at its end.
    fn layout_status(&self, width: i32, scale: f64) {
        let mut edges = [0; 4];
        let mut right = width;
        for (index, part) in STATUS_PARTS.iter().enumerate().rev() {
            edges[index + 1] = right;
            right -= (part * scale).round() as i32;
        }
        edges[0] = right.max(0);
        edges[3] = -1;
        let mut rect = RECT::default();
        // SAFETY: The status bar copies the edges, the progress bar is its child.
        unsafe {
            SendMessageW(
                self.status,
                SB_SETPARTS,
                edges.len(),
                edges.as_ptr() as isize,
            );
            SendMessageW(self.status, SB_GETRECT, 3, (&raw mut rect) as isize);
            let inset = (2.0 * scale).round() as i32;
            MoveWindow(
                self.progress,
                rect.left + inset,
                rect.top + inset,
                (rect.right - rect.left - 2 * inset - (16.0 * scale) as i32).max(0),
                rect.bottom - rect.top - 2 * inset,
                1,
            );
        }
        self.update_status();
    }

    // Shows the size of the media, the page and the magnification in the status bar, and the
    // progress bar while the media loads or an edit is applied.
    pub(super) fn update_status(&self) {
        let viewport = self.viewport.borrow();
        let size = if self.loaded.get() {
            let (width, height) = viewport.media().size();
            format!(
                "{} \u{d7} {} pixels",
                width.round() as i64,
                height.round() as i64
            )
        } else {
            "Loading...".to_owned()
        };
        let (page, pages) = self.page.get();
        let page = if pages > 1 {
            format!("Page {} of {pages}", page + 1)
        } else {
            String::new()
        };
        let zoom = if self.loaded.get() {
            format!("{}%", (viewport.magnification() * 100.0).round())
        } else {
            String::new()
        };
        drop(viewport);
        for (part, text) in [size, page, zoom].iter().enumerate() {
            let text = wide(text);
            // SAFETY: The status bar copies the text.
            unsafe { SendMessageW(self.status, SB_SETTEXTW, part, text.as_ptr() as isize) };
        }
        let progress = self.busy.get() || !self.loaded.get();
        // SAFETY: The progress bar is alive.
        unsafe { ShowWindow(self.progress, if progress { SW_SHOW } else { SW_HIDE }) };
    }

    // Shows the buttons of the toolbar like the menu items of their actions, and those of the
    // panels and selection as they are. Only the active window follows the menu items, which
    // are those of its media.
    pub(super) fn update_buttons(&self) {
        let editing = self.editing.get();
        #[cfg(feature = "edit")]
        let shape =
            self.viewport
                .borrow()
                .selecting()
                .map_or("select.whole", |shape| match shape {
                    imageview_core::edit::Shape::Rectangle => "select.rectangle",
                    imageview_core::edit::Shape::Ellipse => "select.ellipse",
                });
        // SAFETY: Reading the active window of this thread has no preconditions.
        let active = unsafe { GetActiveWindow() } == self.window;
        let enabled = |action: &str| !active || bwindow::is_menu_item_enabled(action);
        self.toolbar.update(editing, |action| {
            let panel = match action {
                "view.sidebar" => Some(Panel::Pages),
                "view.info" => Some(Panel::Info),
                _ => None,
            };
            let (checked, available) =
                panel.map_or((false, true), |panel| self.panels.state(panel));
            #[cfg(feature = "edit")]
            let checked = checked || action == shape;
            ButtonState {
                shown: available,
                enabled: match action {
                    "edit.toggle" if !editing => self.editable.get() && enabled(action),
                    FILTERS_MENU => enabled("filter.grayscale"),
                    _ => enabled(action),
                },
                checked,
            }
        });
    }

    // Changes the magnification and shows it.
    fn zoom(&self, change: impl FnOnce(&mut Viewport)) {
        change(&mut self.viewport.borrow_mut());
        self.update_view();
    }

    // Follows a new size of the canvas.
    fn resized(&self) {
        let (width, height) = client_size(self.canvas);
        let scale = self.scale();
        self.viewport
            .borrow_mut()
            .resize((f64::from(width) / scale, f64::from(height) / scale));
        self.update_view();
    }

    // Shows the scroll bars of the visible area, then draws it again and shows the
    // magnification. The scroll bars that come or go resize the canvas, which follows it.
    pub(super) fn update_view(&self) {
        let scale = self.scale();
        let bars = Axis::BOTH.map(|axis| self.viewport.borrow().scroll_bar(axis));
        for (bar, scroll_bar) in [SB_HORZ, SB_VERT].into_iter().zip(bars) {
            let pixels = |length: f64| (length * scale).round() as i32;
            let info = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMin: 0,
                nMax: pixels(scroll_bar.length) - 1,
                nPage: pixels(scroll_bar.page).max(0) as u32,
                nPos: pixels(scroll_bar.position),
                nTrackPos: 0,
            };
            // SAFETY: The canvas is alive, a scroll bar without room to scroll hides.
            unsafe { SetScrollInfo(self.canvas, bar, &info, 1) };
        }
        self.redraw();
        self.update_status();
    }

    pub(super) fn redraw(&self) {
        // SAFETY: The canvas is alive while the state is.
        unsafe { InvalidateRect(self.canvas, null(), 0) };
    }

    // Shows the current animation frame and schedules the next one, while the window is shown.
    // A minimized or hidden window checks again later, and continues at the frame of the time
    // that passed.
    fn start_animation(&self) {
        if !self.loaded.get() {
            return;
        }
        // SAFETY: Querying the state of a window has no preconditions.
        let shown = unsafe { IsWindowVisible(self.window) != 0 && IsIconic(self.window) == 0 };
        let next = if shown {
            let (changed, next) = self.viewport.borrow_mut().advance_frame();
            if changed {
                self.redraw();
            }
            next.map(|next| next.as_millis().max(1) as u32)
        } else {
            Some(PAUSED_INTERVAL_MS)
        };
        // SAFETY: The content is alive and owns its timer.
        unsafe {
            match next {
                Some(next) => {
                    SetTimer(self.content, ANIMATION_TIMER, next, null());
                }
                None => {
                    KillTimer(self.content, ANIMATION_TIMER);
                }
            }
        }
    }

    // Shows the alert of the view as a task dialog, or a message box before Windows Vista, and
    // sends its answer: 1 to save, 2 not to save, 0 to cancel or close.
    fn show_alert(&self) {
        let Some((id, title, description, save)) = self.alert.borrow_mut().take() else {
            return;
        };
        let answer = alert::show(self.window, &title, &description, save);
        send(AppEvent::AlertClosed(id, answer));
    }

    // A position in the canvas in logical pixels, from the coordinates of a mouse message.
    fn pointer(&self, lparam: LPARAM) -> (f64, f64) {
        let scale = self.scale();
        (
            f64::from((lparam & 0xffff) as i16) / scale,
            f64::from(((lparam >> 16) & 0xffff) as i16) / scale,
        )
    }

    // Scrolls with a scroll bar message.
    fn scroll(&self, axis: Axis, request: u32) {
        let step = match request {
            SB_LINEUP => Step::LineBack,
            SB_LINEDOWN => Step::LineForward,
            SB_PAGEUP => Step::PageBack,
            SB_PAGEDOWN => Step::PageForward,
            SB_TOP => Step::Start,
            SB_BOTTOM => Step::End,
            SB_THUMBTRACK => {
                let mut info = SCROLLINFO {
                    cbSize: size_of::<SCROLLINFO>() as u32,
                    fMask: SIF_TRACKPOS,
                    ..Default::default()
                };
                let bar = if axis == Axis::Horizontal {
                    SB_HORZ
                } else {
                    SB_VERT
                };
                // SAFETY: The canvas is alive and the structure is writable.
                unsafe { GetScrollInfo(self.canvas, bar, &mut info) };
                let position = f64::from(info.nTrackPos) / self.scale();
                self.zoom(|viewport| viewport.scroll_axis(axis, position));
                return;
            }
            _ => return,
        };
        self.zoom(|viewport| viewport.step(axis, step));
    }

    // Magnifies around the pointer with Control and the wheel, or scrolls, horizontally with
    // Shift or a horizontal wheel.
    fn wheel(&self, wparam: WPARAM, lparam: LPARAM, horizontal: bool) {
        let lines = f64::from((wparam >> 16) as i16) / 120.0;
        if wparam & MK_CONTROL != 0 && !horizontal {
            let mut point = POINT {
                x: i32::from((lparam & 0xffff) as i16),
                y: i32::from(((lparam >> 16) & 0xffff) as i16),
            };
            // SAFETY: The canvas is alive and the point is writable.
            unsafe { ScreenToClient(self.canvas, &mut point) };
            let scale = self.scale();
            let anchor = (f64::from(point.x) / scale, f64::from(point.y) / scale);
            self.zoom(|viewport| viewport.zoom_by((lines * WHEEL_ZOOM_RATE).exp(), Some(anchor)));
        } else if horizontal {
            self.zoom(|viewport| viewport.scroll_by((lines * LINE, 0.0)));
        } else if wparam & MK_SHIFT != 0 {
            self.zoom(|viewport| viewport.scroll_by((-lines * LINE, 0.0)));
        } else {
            self.zoom(|viewport| viewport.scroll_by((0.0, -lines * LINE)));
        }
    }

    // Starts a drag that crops or selects, or else pans the media.
    fn button_down(&self, pointer: (f64, f64)) {
        // SAFETY: The canvas is alive.
        unsafe {
            SetFocus(self.canvas);
            SetCapture(self.canvas);
        }
        #[cfg(feature = "edit")]
        if self.mark(edit::Mark::Begin(pointer)) {
            return;
        }
        if self.viewport.borrow_mut().drag_begin(pointer) {
            self.dragging.set(true);
            self.show_cursor();
        }
    }

    fn button_move(&self, pointer: (f64, f64), shift: bool) {
        #[cfg(feature = "edit")]
        if self.mark(edit::Mark::Drag(pointer, shift)) {
            return;
        }
        #[cfg(not(feature = "edit"))]
        let _ = shift;
        if self.viewport.borrow_mut().drag_to(pointer) {
            self.update_view();
        }
    }

    fn button_up(&self) {
        // SAFETY: Releasing the capture of this thread has no preconditions.
        if unsafe { GetCapture() } == self.canvas {
            // SAFETY: As above, it sends the capture change that ends the drag.
            unsafe { ReleaseCapture() };
        }
        #[cfg(feature = "edit")]
        if self.mark(edit::Mark::End) {
            return;
        }
        if self.viewport.borrow_mut().drag_end() {
            self.dragging.set(false);
            self.show_cursor();
        }
    }

    // Shows a crosshair while cropping or selecting, a moving hand while panning, a hand over
    // media that can pan, or the arrow, with the busy arrow while an edit is applied.
    pub(super) fn show_cursor(&self) {
        let viewport = self.viewport.borrow();
        #[cfg(feature = "edit")]
        let marking = viewport.is_marking();
        #[cfg(not(feature = "edit"))]
        let marking = false;
        let cursor = if self.busy.get() || !self.loaded.get() {
            IDC_APPSTARTING
        } else if marking {
            IDC_CROSS
        } else if self.dragging.get() {
            IDC_SIZEALL
        } else if viewport.is_scrollable() {
            IDC_HAND
        } else {
            IDC_ARROW
        };
        // SAFETY: The system cursors live as long as the process.
        unsafe { SetCursor(LoadCursorW(null_mut(), cursor)) };
    }

    // Scrolls with the keys of a scroll bar, and applies or cancels the open tool with Enter
    // and Escape. Returns whether the key is handled.
    fn key(&self, key: usize) -> bool {
        let step = match key {
            VK_UP => Step::LineBack,
            VK_DOWN => Step::LineForward,
            VK_PRIOR => Step::PageBack,
            VK_NEXT => Step::PageForward,
            VK_HOME => Step::Start,
            VK_END => Step::End,
            #[cfg(feature = "edit")]
            VK_RETURN | VK_ESCAPE if self.tool.borrow().is_some() => {
                send(AppEvent::Action(if key == VK_RETURN {
                    "tool.apply"
                } else {
                    "tool.cancel"
                }));
                return true;
            }
            _ => return false,
        };
        self.zoom(|viewport| viewport.step(Axis::Vertical, step));
        true
    }

    // Draws the visible area of the media over a checkerboard, with the crop rectangle or
    // selection over it.
    fn paint(&self) {
        if let Some(painter) = self.painter.borrow_mut().as_mut() {
            let viewport = self.viewport.borrow();
            painter.paint(|context| viewport.paint_visible(context, false));
        }
    }
}

// The state of a window of the view, none once the view forgot it. A native call can dispatch
// another message that drops the view, so each message holds its own reference.
unsafe fn state(hwnd: HWND) -> Option<Rc<State>> {
    // SAFETY: The user data is the state of the view, which clears it before freeing it.
    let pointer = unsafe { GetWindowLong(hwnd, GWLP_USERDATA) } as *const State;
    if pointer.is_null() {
        return None;
    }
    // SAFETY: The non-null pointer is the Rc registered by a live view.
    unsafe {
        Rc::increment_strong_count(pointer);
        Some(Rc::from_raw(pointer))
    }
}

unsafe extern "system" fn content_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: The window is a content window of a view.
    if let Some(state) = unsafe { state(hwnd) } {
        match message {
            WM_DESTROY => {
                // SAFETY: No later message may borrow the view through this window.
                unsafe { SetWindowLong(hwnd, GWLP_USERDATA, 0) };
            }
            WM_SIZE => {
                state.layout();
                return 0;
            }
            // The canvas gets the keys.
            WM_SETFOCUS => {
                // SAFETY: The canvas is alive while the state is.
                unsafe { SetFocus(state.canvas) };
                return 0;
            }
            WM_COMMAND if lparam as HWND == state.toolbar.hwnd() => {
                if let Some(action) = state.toolbar.action(wparam & 0xffff) {
                    send(AppEvent::Action(action));
                }
                return 0;
            }
            WM_NOTIFY => {
                // SAFETY: Notifications start with their header.
                let header = unsafe { &*(lparam as *const NMHDR) };
                #[cfg(feature = "edit")]
                if header.code == TBN_DROPDOWN && header.hwndFrom == state.toolbar.hwnd() {
                    // SAFETY: A dropdown notification is a toolbar notification.
                    let notify = unsafe { &*(lparam as *const NMTOOLBARW) };
                    if let Some(action) = state.toolbar.dropdown(notify) {
                        send(AppEvent::Action(action));
                    }
                    return TBDDRET_DEFAULT;
                }
                state.panels.notify(header, lparam);
            }
            WM_TIMER if wparam == ANIMATION_TIMER => {
                state.start_animation();
                return 0;
            }
            WM_TIMER if wparam == BUTTONS_TIMER => {
                state.update_buttons();
                return 0;
            }
            WM_SHOW_ALERT => {
                state.show_alert();
                return 0;
            }
            _ => {}
        }
    }
    // SAFETY: Other messages get the default handling.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

unsafe extern "system" fn canvas_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: The window is a canvas of a view.
    if let Some(state) = unsafe { state(hwnd) } {
        match message {
            WM_DESTROY => {
                // SAFETY: No later message may borrow the view through this window.
                unsafe { SetWindowLong(hwnd, GWLP_USERDATA, 0) };
            }
            WM_PAINT => {
                state.paint();
                return 0;
            }
            WM_ERASEBKGND => return 1,
            WM_SIZE => {
                state.resized();
                return 0;
            }
            WM_HSCROLL => {
                state.scroll(Axis::Horizontal, (wparam & 0xffff) as u32);
                return 0;
            }
            WM_VSCROLL => {
                state.scroll(Axis::Vertical, (wparam & 0xffff) as u32);
                return 0;
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                state.wheel(wparam, lparam, message == WM_MOUSEHWHEEL);
                return 0;
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                state.button_down(state.pointer(lparam));
                return 0;
            }
            // A move without the button ends a drag whose release went elsewhere, so the
            // pointer never pans the media by itself.
            WM_MOUSEMOVE if wparam & MK_LBUTTON == 0 => {
                state.button_up();
                return 0;
            }
            WM_MOUSEMOVE => {
                state.button_move(state.pointer(lparam), wparam & MK_SHIFT != 0);
                return 0;
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                state.button_up();
                return 0;
            }
            WM_SETCURSOR if lparam & 0xffff == HTCLIENT => {
                state.show_cursor();
                return 1;
            }
            WM_KEYDOWN if state.key(wparam) => return 0,
            WM_GETDLGCODE => return DLGC_WANTARROWS,
            _ => {}
        }
    }
    // SAFETY: Other messages get the default handling.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}
