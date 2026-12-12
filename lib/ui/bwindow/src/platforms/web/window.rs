/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{AddEventListenerOptions, Document, Event, HtmlCanvasElement};

use super::event_loop::theme;
use super::{Listener, input, page};
use crate::content::ContentHost;
use crate::{
    CursorIcon, LogicalInsets, LogicalPoint, LogicalSize, NativeContentHandle, NativeWindowHandle,
    PointerLockError, Theme, WindowBuilder, WindowEvent,
};

// JavaScript can't read the safe area of the page, outside the notch and rounded corners,
// so the canvas resolves its top, right, bottom and left insets into a custom property.
const CANVAS_STYLE: &str = "position:fixed;inset:0;width:100%;height:100%;display:block;\
    outline:none;touch-action:none;user-select:none;-webkit-user-select:none;\
    --safe-area:env(safe-area-inset-top) env(safe-area-inset-right) \
    env(safe-area-inset-bottom) env(safe-area-inset-left)";

fn document() -> Document {
    page().document().expect("a document")
}

thread_local! {
    // The canvas of the one window of the page, while it is open
    static CANVAS: RefCell<Option<HtmlCanvasElement>> = const { RefCell::new(None) };
}

fn create_canvas(document: &Document) -> HtmlCanvasElement {
    let canvas = document.create_element("canvas").expect("a canvas");
    let _ = canvas.set_attribute("style", CANVAS_STYLE);
    let _ = document.body().map(|body| body.append_child(&canvas));
    canvas.unchecked_into()
}

/// The canvas of the window, while it is open.
pub(crate) fn canvas() -> Option<HtmlCanvasElement> {
    CANVAS.with_borrow(Clone::clone)
}

fn css_color(color: u32) -> String {
    format!("#{:06x}", color & 0xff_ffff)
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Metrics {
    width: f32,
    height: f32,
    scale: f32,
    // Top, right, bottom and left
    safe_area: [f32; 4],
}

impl Metrics {
    const fn safe_area(&self) -> LogicalInsets {
        let [top, right, bottom, left] = self.safe_area;
        LogicalInsets::new(top, right, bottom, left)
    }

    /// The size of the backing store of the canvas.
    fn physical_size(&self) -> (u32, u32) {
        (
            (self.width * self.scale).round() as u32,
            (self.height * self.scale).round() as u32,
        )
    }
}

pub(super) struct WindowState {
    pub(super) host: Rc<ContentHost>,
    pub(super) canvas: HtmlCanvasElement,
    metrics: Cell<Metrics>,
    focused: Cell<bool>,
    theme: Cell<Option<Theme>>,
    listeners: RefCell<Vec<Listener>>,
}

impl WindowState {
    pub(super) fn send(&self, event: WindowEvent) {
        self.host.event_sender().send(event);
    }

    fn metrics(&self) -> Metrics {
        let rect = self.canvas.get_bounding_client_rect();
        let safe_area = page()
            .get_computed_style(&self.canvas)
            .ok()
            .flatten()
            .and_then(|style| style.get_property_value("--safe-area").ok())
            .unwrap_or_default();
        let mut insets = safe_area
            .split_whitespace()
            .map(|inset| inset.trim_end_matches("px").parse().unwrap_or(0.0));
        Metrics {
            width: rect.width() as f32,
            height: rect.height() as f32,
            scale: page().device_pixel_ratio() as f32,
            safe_area: std::array::from_fn(|_| insets.next().unwrap_or(0.0)),
        }
    }

    /// Update the layout after the page resized or moved to a display with another scale.
    fn layout_changed(&self) {
        let metrics = self.metrics();
        let previous = self.metrics.replace(metrics);
        if previous == metrics {
            return;
        }
        let scale_changed = self.host.scale_factor_changed(metrics.scale);
        let (width, height) = metrics.physical_size();
        self.host.resize(width, height);
        if scale_changed {
            self.send(WindowEvent::ScaleFactorChanged(metrics.scale));
        }
        if (previous.width, previous.height) != (metrics.width, metrics.height) || scale_changed {
            self.send(WindowEvent::Resize(LogicalSize::new(
                metrics.width,
                metrics.height,
            )));
        }
        if previous.safe_area != metrics.safe_area {
            self.send(WindowEvent::SafeAreaChanged(metrics.safe_area()));
        }
        self.host.request_redraw();
    }

    fn focus_changed(&self, focused: bool) {
        if self.focused.replace(focused) != focused {
            self.send(if focused {
                WindowEvent::Focus
            } else {
                WindowEvent::Blur
            });
        }
    }

    pub(super) fn listen<E: JsCast>(
        self: &Rc<Self>,
        target: &web_sys::EventTarget,
        kind: &'static str,
        callback: impl Fn(&Self, E) + 'static,
    ) {
        let window = Rc::downgrade(self);
        self.listeners
            .borrow_mut()
            .push(Listener::new(target, kind, move |event: E| {
                if let Some(window) = Weak::upgrade(&window) {
                    callback(&window, event);
                }
            }));
    }

    fn connect(self: &Rc<Self>) {
        let page = page();
        self.listen(&page, "resize", |window, _: Event| window.layout_changed());
        self.listen(&page, "focus", |window, _: Event| {
            window.focus_changed(true)
        });
        self.listen(&page, "blur", |window, _: Event| {
            window.focus_changed(false)
        });
        let document = document();
        self.listen(&document, "visibilitychange", |window, _: Event| {
            let document = self::document();
            window.focus_changed(!document.hidden() && document.has_focus().unwrap_or(false));
        });
        // The browser grants the lock later, or releases it on its own like with Escape.
        self.listen(&document, "pointerlockchange", |window, _: Event| {
            let locked = self::document()
                .pointer_lock_element()
                .is_some_and(|element| element.is_same_node(Some(&window.canvas)));
            window.host.set_pointer_locked(locked);
        });
        self.listen(&document, "pointerlockerror", |window, _: Event| {
            window.host.set_pointer_locked(false);
        });
        if let Ok(Some(query)) = page.match_media("(prefers-color-scheme: dark)") {
            self.listen(&query, "change", |window, _: Event| {
                if window.theme.get().is_none() {
                    window.host.theme_changed(theme());
                }
            });
        }
        self.watch_scale();
        input::connect(self, &page);
    }

    /// Follow the scale of the display, which changes without a resize when the page moves to
    /// another display, by matching the current resolution once.
    fn watch_scale(self: &Rc<Self>) {
        let page = page();
        let resolution = format!("(resolution: {}dppx)", page.device_pixel_ratio());
        let Ok(Some(query)) = page.match_media(&resolution) else {
            return;
        };
        let window = Rc::downgrade(self);
        let changed = Closure::once_into_js(move || {
            // A closed window has left the page.
            if let Some(window) = window
                .upgrade()
                .filter(|window| window.canvas.is_connected())
            {
                window.layout_changed();
                window.watch_scale();
            }
        });
        let options = AddEventListenerOptions::new();
        options.set_once(true);
        let _ = query.add_event_listener_with_callback_and_add_event_listener_options(
            "change",
            changed.unchecked_ref(),
            &options,
        );
    }
}

// MARK: PlatformWindow
pub(crate) struct PlatformWindow {
    window_id: crate::WindowId,
    state: Rc<WindowState>,
}

impl PlatformWindow {
    pub(crate) const fn id(&self) -> crate::WindowId {
        self.window_id
    }

    /// The window fills the page, so size, position and resizing options are ignored.
    pub(crate) fn new(builder: &WindowBuilder, host: Rc<ContentHost>) -> Self {
        assert!(canvas().is_none(), "the web supports only one open window");
        let document = document();
        let canvas = create_canvas(&document);
        CANVAS.set(Some(canvas.clone()));
        host.set_handle(NativeWindowHandle::Web);
        host.set_content(NativeContentHandle::Web);
        let state = Rc::new(WindowState {
            host,
            canvas,
            metrics: Cell::new(Metrics::default()),
            focused: Cell::new(document.has_focus().unwrap_or(true)),
            theme: Cell::new(builder.theme),
            listeners: RefCell::new(Vec::new()),
        });
        let metrics = state.metrics();
        state.metrics.set(metrics);
        state.host.scale_factor_changed(metrics.scale);
        let (width, height) = metrics.physical_size();
        state.host.resize(width, height);
        state.connect();
        let mut window = Self {
            window_id: builder.window_id,
            state,
        };
        crate::WindowInterface::set_title(&mut window, &builder.title);
        if let Some(color) = builder.background_color {
            crate::WindowInterface::set_background_color(&mut window, color);
        }
        window.state.send(WindowEvent::Create);
        window
    }
}

impl crate::WindowInterface for PlatformWindow {
    fn close(&mut self) {
        self.state.listeners.take();
        self.state.canvas.remove();
        CANVAS.take();
    }

    fn set_title(&mut self, title: impl AsRef<str>) {
        document().set_title(title.as_ref());
    }

    fn position(&self) -> LogicalPoint {
        LogicalPoint::new(0.0, 0.0)
    }

    fn size(&self) -> LogicalSize {
        let metrics = self.state.metrics.get();
        LogicalSize::new(metrics.width, metrics.height)
    }

    fn safe_area(&self) -> LogicalInsets {
        self.state.metrics.get().safe_area()
    }

    fn set_position(&mut self, _point: LogicalPoint) {}

    fn set_size(&mut self, _size: LogicalSize) {}

    fn set_min_size(&mut self, _min_size: LogicalSize) {}

    fn set_resizable(&mut self, _resizable: bool) {}

    fn set_theme(&mut self, theme: Theme) {
        self.state.theme.set(Some(theme));
        self.state.host.theme_changed(theme);
    }

    /// The page shows the color around the canvas and the browser in its toolbar.
    fn set_background_color(&mut self, color: u32) {
        let document = document();
        let color = css_color(color);
        if let Some(root) = document.document_element() {
            let _ = root.set_attribute("style", &format!("background-color:{color}"));
        }
        let meta = document
            .query_selector("meta[name=theme-color]")
            .ok()
            .flatten()
            .or_else(|| {
                let meta = document.create_element("meta").ok()?;
                let _ = meta.set_attribute("name", "theme-color");
                let _ = document.head()?.append_child(&meta);
                Some(meta)
            });
        if let Some(meta) = meta {
            let _ = meta.set_attribute("content", &color);
        }
    }

    fn set_cursor(&mut self, cursor: CursorIcon) {
        let cursor = match cursor {
            CursorIcon::Default => "default",
            CursorIcon::Pointer => "pointer",
            CursorIcon::Progress => "progress",
        };
        let _ = self.state.canvas.style().set_property("cursor", cursor);
    }

    /// The browser only locks the pointer during a user gesture like a click, a refused
    /// request releases the lock again with `PointerLockChange`.
    fn request_pointer_lock(&mut self) -> Result<(), PointerLockError> {
        self.state.canvas.request_pointer_lock();
        Ok(())
    }

    fn exit_pointer_lock(&mut self) {
        document().exit_pointer_lock();
    }
}
