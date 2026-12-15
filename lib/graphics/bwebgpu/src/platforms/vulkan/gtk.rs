/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Vulkan surfaces for bwindow GTK content widgets.

use std::cell::{Cell, RefCell};
use std::ffi::{c_ulong, c_void};
use std::ptr;
use std::rc::Rc;
use std::sync::OnceLock;

use super::surface::{SurfaceOwner, Swapchain};
use super::*;
use crate::platform::primary::headers::{
    gdk_wayland_display_get_wl_display, gdk_wayland_window_get_wl_surface, gdk_window_get_display,
    gdk_x11_display_get_xdisplay, gdk_x11_window_get_xid, gtk_widget_get_scale_factor,
    gtk_widget_get_window,
};

#[derive(Clone, Copy)]
pub(crate) enum PlatformWindow {
    Xlib {
        display: *mut c_void,
        window: c_ulong,
    },
    Wayland {
        display: *mut c_void,
        surface: *mut c_void,
    },
}

const WL_SURFACE_COMMIT: u32 = 6;
const WL_SURFACE_SET_BUFFER_SCALE: u32 = 8;

type GetVersion = unsafe extern "C" fn(*mut c_void) -> u32;
type Marshal = unsafe extern "C" fn(*mut c_void, u32, ...);

struct Wayland {
    get_version: GetVersion,
    marshal: Marshal,
}

/// libwayland-client is GDK's, so its functions are looked up in the process.
fn wayland() -> Option<&'static Wayland> {
    static WAYLAND: OnceLock<Option<Wayland>> = OnceLock::new();
    WAYLAND
        .get_or_init(|| unsafe {
            let process = dlopen(ptr::null(), 2);
            let get_version = dlsym(process, c"wl_proxy_get_version".as_ptr());
            let marshal = dlsym(process, c"wl_proxy_marshal".as_ptr());
            dlclose(process);
            (!get_version.is_null() && !marshal.is_null()).then(|| Wayland {
                get_version: std::mem::transmute::<*mut c_void, GetVersion>(get_version),
                marshal: std::mem::transmute::<*mut c_void, Marshal>(marshal),
            })
        })
        .as_ref()
}

/// Apply the pending state of a Wayland surface.
pub(super) fn commit_surface(surface: *mut c_void) {
    if let Some(wayland) = wayland() {
        unsafe { (wayland.marshal)(surface, WL_SURFACE_COMMIT) };
    }
}

pub(super) fn platform_window(handle: bwindow::NativeWindowHandle) -> Result<PlatformWindow> {
    let bwindow::NativeWindowHandle::Gtk(widget) = handle else {
        return Err(Error("Vulkan requires a GTK window".into()));
    };
    unsafe {
        let window = gtk_widget_get_window(widget);
        if window.is_null() {
            return Err(Error("GTK window is not realized".into()));
        }
        let display = gdk_window_get_display(window);
        if display.is_null() {
            return Err(Error("GTK window has no display".into()));
        }
        if vk::g_type_check_instance_is_a(display, vk::gdk_wayland_display_get_type()) != 0 {
            let display = gdk_wayland_display_get_wl_display(display);
            let surface = gdk_wayland_window_get_wl_surface(window);
            if display.is_null() || surface.is_null() {
                return Err(Error("GTK returned invalid Wayland handles".into()));
            }
            Ok(PlatformWindow::Wayland { display, surface })
        } else {
            let display = gdk_x11_display_get_xdisplay(display);
            let window = gdk_x11_window_get_xid(window);
            if display.is_null() || window == 0 {
                return Err(Error("GTK returned invalid X11 handles".into()));
            }
            Ok(PlatformWindow::Xlib { display, window })
        }
    }
}

pub(crate) struct Surface {
    pub(super) instance: Rc<Instance>,
    owner: Rc<SurfaceOwner>,
    pub(super) swap: RefCell<Option<Rc<Swapchain>>>,
    window: Rc<Window>,
}

impl std::ops::Deref for Surface {
    type Target = Window;
    fn deref(&self) -> &Window {
        &self.window
    }
}

pub(crate) struct Window {
    pub(crate) native: PlatformWindow,
    content: Rc<widget::Widget>,
    pub(super) widget: *mut c_void,
    pub(super) redraw: Rc<Repaint>,
    pub(super) startup_clock: Option<vk::OwnedObject<c_void>>,
    // The Wayland surface, which shows buffers at their scale instead of GDK.
    wl_surface: Option<*mut c_void>,
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if let Some(clock) = &self.startup_clock {
                vk::g_signal_handlers_disconnect_matched(
                    clock.as_ptr(),
                    vk::G_SIGNAL_MATCH_DATA,
                    0,
                    0,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    Rc::as_ptr(&self.redraw) as *mut c_void,
                );
            }
            let window = gtk_widget_get_window(self.widget);
            if !window.is_null() {
                vk::gdk_window_set_invalidate_handler(window, None);
                vk::g_object_set_data(window, c"bplaat-bwebgpu-redraw".as_ptr(), ptr::null_mut());
            }
            vk::g_signal_handlers_disconnect_matched(
                self.widget.cast(),
                vk::G_SIGNAL_MATCH_DATA,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                Rc::as_ptr(&self.redraw) as *mut c_void,
            );
        }
    }
}

// Repaints of the Vulkan window wait for the next display frame of the bwindow window.
pub(super) struct Repaint {
    pub(super) sender: bwindow::WindowEventSender,
    ready: Cell<bool>,
}

extern "C" fn surface_after_paint(_: *mut c_void, data: *const Repaint) {
    let repaint = unsafe { &*data };
    if !repaint.ready.replace(true) {
        repaint.sender.request_animation_frame();
    }
}

extern "C" fn surface_invalidate(window: *mut c_void, region: *mut c_void) {
    unsafe {
        // This native window belongs to Vulkan. Preserve the repaint request,
        // but remove its Cairo damage so GDK cannot attach a competing buffer.
        let pointer =
            vk::g_object_get_data(window, c"bplaat-bwebgpu-redraw".as_ptr()).cast::<Repaint>();
        if !pointer.is_null() {
            (*pointer).sender.request_animation_frame();
        }
        vk::cairo_region_subtract(region, region);
    }
}

extern "C" fn surface_draw(_: *mut c_void, _: *mut c_void, data: *const Repaint) -> i32 {
    // GTK flushes its backing buffer after this signal, which can overwrite a
    // Vulkan presentation. Repaint on the next frame, after GTK finishes drawing.
    unsafe { (*data).sender.request_animation_frame() };
    1
}

impl Surface {
    pub(crate) fn new(
        attachment: &bwindow::WindowAttachment,
        factory: &mut Option<Factory>,
    ) -> Result<Self> {
        let content = Rc::new(Window::new(attachment)?);
        let window = content.native;
        unsafe {
            let platform = match window {
                PlatformWindow::Xlib { .. } => c"VK_KHR_xlib_surface",
                PlatformWindow::Wayland { .. } => c"VK_KHR_wayland_surface",
            };
            let instance = if let Some(instance) = factory {
                instance.clone()
            } else {
                let instance = Instance::new(Some(platform))?;
                *factory = Some(instance.clone());
                instance
            };
            let handle = instance.handle;
            let mut surface = 0;
            match window {
                PlatformWindow::Xlib { display, window } => {
                    let info = vk::XlibSurfaceCreateInfoKHR {
                        s_type: 1000004000,
                        dpy: display,
                        window,
                        ..Default::default()
                    };
                    check(call!(
                        instance,
                        CreateXlibSurfaceKHR,
                        handle,
                        &info,
                        ptr::null(),
                        &mut surface
                    ))?;
                }
                PlatformWindow::Wayland {
                    display,
                    surface: window,
                } => {
                    let info = vk::WaylandSurfaceCreateInfoKHR {
                        s_type: 1000006000,
                        display,
                        surface: window,
                        ..Default::default()
                    };
                    check(call!(
                        instance,
                        CreateWaylandSurfaceKHR,
                        handle,
                        &info,
                        ptr::null(),
                        &mut surface
                    ))?;
                }
            }
            Ok(Self {
                owner: Rc::new(SurfaceOwner {
                    instance: instance.clone(),
                    handle: surface,
                    _window: Some(content.clone()),
                }),
                instance,
                swap: RefCell::new(None),
                window: content,
            })
        }
    }

    /// The Vulkan surface keeps the native window alive.
    pub(super) fn owner(&self) -> Option<Rc<SurfaceOwner>> {
        Some(self.owner.clone())
    }
}

impl Window {
    pub(crate) fn new(attachment: &bwindow::WindowAttachment) -> Result<Self> {
        unsafe {
            let sender = attachment.event_sender();
            let (
                Some(bwindow::NativeWindowHandle::Gtk(parent)),
                Some(bwindow::NativeContentHandle::Gtk(area)),
            ) = (attachment.window_handle(), attachment.content_handle())
            else {
                return Err(Error("Vulkan requires a GTK window".into()));
            };
            let content = widget::Widget::new(area, parent);
            let widget = content.handle.as_ptr();
            let window = platform_window(bwindow::NativeWindowHandle::Gtk(widget))?;
            let wl_surface = match window {
                PlatformWindow::Wayland { surface, .. } => Some(surface),
                PlatformWindow::Xlib { .. } => None,
            };
            if let Some(surface) = wl_surface {
                content.share_frames(gtk_widget_get_window(parent), surface);
            }
            let wayland = wl_surface.is_some();
            let redraw = Rc::new(Repaint {
                sender,
                ready: Cell::new(!wayland),
            });
            // GDK keeps a new Wayland subsurface synchronized until the parent
            // commits its first frame. Presenting repeatedly before that commit
            // can merge Vulkan FIFO timestamps and cause a fatal protocol error.
            let startup_clock = if wayland {
                vk::OwnedObject::retain(vk::gtk_widget_get_frame_clock(parent))
            } else {
                None
            };
            if let Some(clock) = &startup_clock {
                vk::g_signal_connect_data(
                    clock.as_ptr(),
                    c"after-paint".as_ptr(),
                    surface_after_paint as *const c_void,
                    Rc::as_ptr(&redraw).cast(),
                    ptr::null(),
                    // GDK must commit and desynchronize first.
                    vk::G_CONNECT_AFTER,
                );
            }
            let native_window = gtk_widget_get_window(widget);
            vk::g_object_set_data(
                native_window,
                c"bplaat-bwebgpu-redraw".as_ptr(),
                Rc::as_ptr(&redraw) as *mut c_void,
            );
            vk::gdk_window_set_invalidate_handler(native_window, Some(surface_invalidate));
            // Discard Cairo damage queued while GTK realized and mapped the widget.
            let pending = vk::gdk_window_get_update_area(native_window);
            if !pending.is_null() {
                vk::cairo_region_destroy(pending);
            }
            vk::g_signal_connect_data(
                widget.cast(),
                c"draw".as_ptr(),
                surface_draw as *const c_void,
                Rc::as_ptr(&redraw).cast(),
                ptr::null(),
                vk::G_CONNECT_DEFAULT,
            );
            Ok(Self {
                native: window,
                content,
                widget,
                redraw,
                startup_clock,
                wl_surface,
            })
        }
    }

    /// Show swapchain images of `width` by `height` pixels at the scale of the widget. GDK
    /// only sets the buffer scale of the Wayland surfaces it draws itself, so without it the
    /// compositor shows every pixel as a logical pixel. The scale applies with the next
    /// present, which is the first one with images of this size.
    pub(crate) fn set_buffer_size(&self, width: u32, height: u32) {
        let Some(surface) = self.wl_surface else {
            return;
        };
        let scale = unsafe { gtk_widget_get_scale_factor(self.widget) }.max(1);
        // Wayland requires buffer sizes that are a multiple of their scale.
        let scale = if width.is_multiple_of(scale as u32) && height.is_multiple_of(scale as u32) {
            scale
        } else {
            1
        };
        let Some(wayland) = wayland() else {
            return;
        };
        unsafe {
            // wl_surface.set_buffer_scale exists since version 3.
            if (wayland.get_version)(surface) >= 3 {
                (wayland.marshal)(surface, WL_SURFACE_SET_BUFFER_SCALE, scale);
            }
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        if self.is_lost() {
            return (0, 0);
        }
        let width = unsafe { vk::gtk_widget_get_allocated_width(self.widget) };
        let height = unsafe { vk::gtk_widget_get_allocated_height(self.widget) };
        let scale = unsafe { gtk_widget_get_scale_factor(self.widget) }.max(1);
        (
            width.max(0).saturating_mul(scale) as u32,
            height.max(0).saturating_mul(scale) as u32,
        )
    }

    pub(crate) fn is_lost(&self) -> bool {
        self.content.lost.get() || unsafe { gtk_widget_get_window(self.widget) }.is_null()
    }

    /// GDK keeps a new Wayland subsurface synchronized until the parent commits a frame.
    pub(crate) fn is_ready(&self) -> bool {
        self.redraw.ready.get()
    }
}
