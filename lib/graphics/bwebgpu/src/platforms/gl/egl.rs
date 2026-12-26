/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! EGL pbuffer, X11, Wayland and Android surfaces.
use std::cell::Cell;
use std::ffi::{c_char, c_void};
use std::ptr;

#[cfg(all(feature = "window", target_os = "android"))]
use bwindow::ffi::android_native_window;

use super::*;
#[cfg(all(feature = "window", not(target_os = "android")))]
use crate::platform::primary::gtk::{PlatformWindow, Window};

type Handle = *mut c_void;
#[cfg(not(target_os = "android"))]
type GetPlatformDisplay = unsafe extern "C" fn(u32, Handle, *const i32) -> Handle;

const BLUE_SIZE: i32 = 0x3022;
const GREEN_SIZE: i32 = 0x3023;
const RED_SIZE: i32 = 0x3024;
const SURFACE_TYPE: i32 = 0x3033;
const NONE: i32 = 0x3038;
const RENDERABLE_TYPE: i32 = 0x3040;
const HEIGHT: i32 = 0x3056;
const WIDTH: i32 = 0x3057;
const CONTEXT_MAJOR_VERSION: i32 = 0x3098;
const CONTEXT_MINOR_VERSION: i32 = 0x30fb;
const CONTEXT_OPENGL_PROFILE_MASK: i32 = 0x30fd;
const CONTEXT_OPENGL_CORE_PROFILE_BIT: i32 = 1;
const PBUFFER_BIT: i32 = 0x1;
const WINDOW_BIT: i32 = 0x4;
const OPENGL_BIT: i32 = 0x8;
const OPENGL_ES3_BIT: i32 = 0x40;
const OPENGL_API: u32 = 0x30a2;
const OPENGL_ES_API: u32 = 0x30a0;
#[cfg(all(feature = "window", not(target_os = "android")))]
const PLATFORM_WAYLAND: u32 = 0x31d8;
#[cfg(not(target_os = "android"))]
const PLATFORM_SURFACELESS_MESA: u32 = 0x31dd;
#[cfg_attr(
    target_os = "linux",
    link(name = "libEGL.so.1", modifiers = "+verbatim")
)]
#[cfg_attr(not(target_os = "linux"), link(name = "EGL"))]
unsafe extern "C" {
    fn eglGetDisplay(native: Handle) -> Handle;
    fn eglInitialize(display: Handle, major: *mut i32, minor: *mut i32) -> u32;
    fn eglBindAPI(api: u32) -> u32;
    fn eglChooseConfig(
        display: Handle,
        attrs: *const i32,
        config: &mut Handle,
        size: i32,
        count: &mut i32,
    ) -> u32;
    fn eglCreateContext(
        display: Handle,
        config: Handle,
        share: Handle,
        attrs: *const i32,
    ) -> Handle;
    fn eglCreatePbufferSurface(display: Handle, config: Handle, attrs: *const i32) -> Handle;
    #[cfg(feature = "window")]
    fn eglCreateWindowSurface(
        display: Handle,
        config: Handle,
        window: Handle,
        attrs: *const i32,
    ) -> Handle;
    fn eglMakeCurrent(display: Handle, draw: Handle, read: Handle, context: Handle) -> u32;
    fn eglGetCurrentContext() -> Handle;
    fn eglGetProcAddress(name: *const c_char) -> *const c_void;
    fn eglDestroySurface(display: Handle, surface: Handle) -> u32;
    fn eglDestroyContext(display: Handle, context: Handle) -> u32;
    #[cfg(feature = "window")]
    fn eglSwapBuffers(display: Handle, surface: Handle) -> u32;
    fn eglGetError() -> u32;
}
#[cfg(all(feature = "window", not(target_os = "android")))]
#[cfg_attr(
    target_os = "linux",
    link(name = "libwayland-egl.so.1", modifiers = "+verbatim")
)]
#[cfg_attr(not(target_os = "linux"), link(name = "wayland-egl"))]
unsafe extern "C" {
    fn wl_egl_window_create(surface: Handle, w: i32, h: i32) -> Handle;
    fn wl_egl_window_resize(window: Handle, w: i32, h: i32, dx: i32, dy: i32);
    fn wl_egl_window_destroy(window: Handle);
}
#[cfg(all(feature = "window", target_os = "android"))]
#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_getWidth(window: Handle) -> i32;
    fn ANativeWindow_getHeight(window: Handle) -> i32;
}
#[cfg(not(target_os = "android"))]
fn get_platform_display() -> Option<GetPlatformDisplay> {
    let function = unsafe { eglGetProcAddress(c"eglGetPlatformDisplayEXT".as_ptr()) };
    (!function.is_null())
        .then(|| unsafe { std::mem::transmute::<*const c_void, GetPlatformDisplay>(function) })
}
fn failure(action: &str) -> Error {
    Error(format!("EGL {action}: {:#x}", unsafe { eglGetError() }))
}
fn check(value: u32, action: &str) -> Result<()> {
    if value != 0 {
        Ok(())
    } else {
        Err(failure(action))
    }
}

pub(super) struct Current {
    display: Handle,
    context: Handle,
    pbuffer: Handle,
    surface: Cell<Handle>,
    #[cfg(feature = "window")]
    config: Handle,
    #[cfg(feature = "window")]
    extent: Cell<(i32, i32)>,
    #[cfg(all(feature = "window", target_os = "android"))]
    generation: Cell<u64>,
    #[cfg(all(feature = "window", not(target_os = "android")))]
    window: Option<Window>,
    #[cfg(all(feature = "window", not(target_os = "android")))]
    wayland: Handle,
}

impl Drop for Current {
    fn drop(&mut self) {
        unsafe {
            if eglGetCurrentContext() == self.context {
                eglMakeCurrent(
                    self.display,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                );
            }
            if self.surface.get() != self.pbuffer {
                eglDestroySurface(self.display, self.surface.get());
            }
            if !self.pbuffer.is_null() {
                eglDestroySurface(self.display, self.pbuffer);
            }
            eglDestroyContext(self.display, self.context);
            // Displays may be shared with GTK and other EGL contexts.
            #[cfg(all(feature = "window", not(target_os = "android")))]
            if !self.wayland.is_null() {
                wl_egl_window_destroy(self.wayland);
            }
        }
    }
}

impl Current {
    pub(super) fn headless() -> Result<Self> {
        #[cfg(not(target_os = "android"))]
        unsafe {
            // Mesa can render to a pbuffer without a display server.
            if let Some(get) = get_platform_display() {
                let display = get(PLATFORM_SURFACELESS_MESA, ptr::null_mut(), ptr::null());
                if !display.is_null()
                    && let Ok(current) = Self::create(display, false)
                {
                    return Ok(current);
                }
            }
        }
        Self::create(unsafe { eglGetDisplay(ptr::null_mut()) }, false)
    }
    fn create(display: Handle, window: bool) -> Result<Self> {
        let es = cfg!(target_os = "android");
        unsafe {
            check(
                eglInitialize(display, ptr::null_mut(), ptr::null_mut()),
                "initialize",
            )?;
            check(
                eglBindAPI(if es { OPENGL_ES_API } else { OPENGL_API }),
                "bind API",
            )?;
            // Wayland offers window-only configs. Android also needs a small
            // pbuffer while the activity has no native window.
            let pbuffer_needed = !window || es;
            let surface_type =
                if pbuffer_needed { PBUFFER_BIT } else { 0 } | if window { WINDOW_BIT } else { 0 };
            let attrs = [
                SURFACE_TYPE,
                surface_type,
                RENDERABLE_TYPE,
                if es { OPENGL_ES3_BIT } else { OPENGL_BIT },
                RED_SIZE,
                8,
                GREEN_SIZE,
                8,
                BLUE_SIZE,
                8,
                NONE,
            ];
            let mut config = ptr::null_mut();
            let mut count = 0;
            check(
                eglChooseConfig(display, attrs.as_ptr(), &mut config, 1, &mut count),
                "choose config",
            )?;
            if count == 0 {
                return Err(Error("No matching EGL configuration".into()));
            }
            let attrs: &[i32] = if es {
                &[CONTEXT_MAJOR_VERSION, 3, NONE]
            } else {
                &[
                    CONTEXT_MAJOR_VERSION,
                    3,
                    CONTEXT_MINOR_VERSION,
                    3,
                    CONTEXT_OPENGL_PROFILE_MASK,
                    CONTEXT_OPENGL_CORE_PROFILE_BIT,
                    NONE,
                ]
            };
            let context = eglCreateContext(display, config, ptr::null_mut(), attrs.as_ptr());
            if context.is_null() {
                return Err(failure("create context"));
            }
            let pbuffer = if pbuffer_needed {
                eglCreatePbufferSurface(display, config, [WIDTH, 1, HEIGHT, 1, NONE].as_ptr())
            } else {
                ptr::null_mut()
            };
            if pbuffer_needed && pbuffer.is_null() {
                let e = failure("create pbuffer");
                eglDestroyContext(display, context);
                return Err(e);
            }
            Ok(Self {
                display,
                context,
                pbuffer,
                surface: Cell::new(pbuffer),
                #[cfg(feature = "window")]
                config,
                #[cfg(feature = "window")]
                extent: Cell::default(),
                #[cfg(all(feature = "window", target_os = "android"))]
                generation: Cell::default(),
                #[cfg(all(feature = "window", not(target_os = "android")))]
                window: None,
                #[cfg(all(feature = "window", not(target_os = "android")))]
                wayland: ptr::null_mut(),
            })
        }
    }
    pub(super) fn make_current(&self) -> Result<()> {
        unsafe {
            if eglGetCurrentContext() != self.context {
                self.bind()?;
            }
        }
        Ok(())
    }
    fn bind(&self) -> Result<()> {
        let s = self.surface.get();
        check(
            unsafe { eglMakeCurrent(self.display, s, s, self.context) },
            "make current",
        )
    }
    pub(super) fn load(&self) -> Result<gl::Context> {
        self.make_current()?;
        unsafe { gl::Context::load(eglGetProcAddress) }
    }
}

#[cfg(feature = "window")]
impl Current {
    #[cfg(target_os = "android")]
    pub(super) fn window(_: &bwindow::WindowAttachment) -> Result<Self> {
        Self::create(unsafe { eglGetDisplay(ptr::null_mut()) }, true)
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn window(attachment: &bwindow::WindowAttachment) -> Result<Self> {
        let window = Window::new(attachment)?;
        unsafe {
            let display = match window.native {
                PlatformWindow::Xlib { display, .. } => eglGetDisplay(display),
                PlatformWindow::Wayland { display, .. } => {
                    let get = get_platform_display()
                        .ok_or_else(|| Error("EGL Wayland display unavailable".into()))?;
                    get(PLATFORM_WAYLAND, display, ptr::null())
                }
            };
            let mut current = Self::create(display, true)?;
            let handle = match window.native {
                PlatformWindow::Xlib { window, .. } => window as Handle,
                PlatformWindow::Wayland { surface, .. } => {
                    current.wayland = wl_egl_window_create(surface, 1, 1);
                    current.wayland
                }
            };
            current.window = Some(window);
            current.attach(handle)?;
            Ok(current)
        }
    }
    fn attach(&self, window: Handle) -> Result<()> {
        if window.is_null() {
            return Err(Error("Missing EGL window".into()));
        }
        let surface =
            unsafe { eglCreateWindowSurface(self.display, self.config, window, ptr::null()) };
        if surface.is_null() {
            return Err(failure("create window surface"));
        }
        self.surface.set(surface);
        self.bind()
    }
    pub(super) fn size(&self) -> (u32, u32) {
        #[cfg(not(target_os = "android"))]
        {
            self.window.as_ref().expect("window").size()
        }
        #[cfg(target_os = "android")]
        {
            let (window, _) = android_native_window();
            if window.is_null() {
                return (0, 0);
            }
            unsafe {
                (
                    ANativeWindow_getWidth(window).max(0) as u32,
                    ANativeWindow_getHeight(window).max(0) as u32,
                )
            }
        }
    }
    pub(super) const fn extent(&self) -> (i32, i32) {
        self.extent.get()
    }
    pub(super) fn resize(&self, w: u32, h: u32) -> Result<()> {
        self.extent.set((w as i32, h as i32));
        #[cfg(not(target_os = "android"))]
        if !self.wayland.is_null() {
            self.window.as_ref().expect("window").set_buffer_size(w, h);
            unsafe {
                wl_egl_window_resize(self.wayland, w as i32, h as i32, 0, 0);
            }
        }
        #[cfg(target_os = "android")]
        {
            let (window, generation) = android_native_window();
            if self.generation.get() != generation || self.surface.get() == self.pbuffer {
                self.detach()?;
                if !window.is_null() {
                    self.attach(window)?;
                    self.generation.set(generation);
                }
            }
        }
        Ok(())
    }
    #[cfg(target_os = "android")]
    fn detach(&self) -> Result<()> {
        let old = self.surface.replace(self.pbuffer);
        if old != self.pbuffer {
            let result = self.bind();
            unsafe {
                eglDestroySurface(self.display, old);
            }
            result?;
        }
        Ok(())
    }
    pub(super) fn ready(&self) -> std::result::Result<(), CurrentSurfaceTexture> {
        #[cfg(not(target_os = "android"))]
        {
            let window = self.window.as_ref().expect("window");
            if window.is_lost() {
                return Err(CurrentSurfaceTexture::Lost);
            }
            if !window.is_ready() {
                return Err(CurrentSurfaceTexture::Occluded);
            }
        }
        #[cfg(target_os = "android")]
        {
            let (window, generation) = android_native_window();
            if window.is_null() {
                self.detach().map_err(|_| CurrentSurfaceTexture::Lost)?;
                return Err(CurrentSurfaceTexture::Occluded);
            }
            if generation != self.generation.get() || self.surface.get() == self.pbuffer {
                return Err(CurrentSurfaceTexture::Outdated);
            }
        }
        Ok(())
    }
    pub(super) fn swap(&self) -> Result<()> {
        check(
            unsafe { eglSwapBuffers(self.display, self.surface.get()) },
            "swap buffers",
        )
    }
}
