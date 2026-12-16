/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ptr::null_mut;
use std::rc::Rc;

use windows_core::raw::ComPtr;

use super::context::{Context, DrawTarget, Resources};
use super::headers::*;
use crate::platforms::windows::dib::Dib;
use crate::platforms::windows::headers::*;

/// A software Direct2D render target bound to the device context of a bitmap, which cannot
/// lose its device, so drawing never fails.
pub(super) fn bitmap_target(
    resources: &Resources,
    dib: &Dib,
) -> Result<DrawTarget<ID2D1DCRenderTarget>, i32> {
    unsafe {
        let target = resources
            .factory
            .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                target_type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
        target.BindDC(
            dib.dc,
            &RECT {
                left: 0,
                top: 0,
                right: dib.width as i32,
                bottom: dib.height as i32,
            },
        )?;
        DrawTarget::new(target)
    }
}

/// A Direct2D render target for the client area of a window, kept sized to it. Direct2D 1.0
/// draws into a back buffer instead, which is copied to the window after each frame.
pub(crate) struct WindowTarget {
    resources: Rc<Resources>,
    target: Option<DrawTarget<ID2D1HwndRenderTarget>>,
    // Dropped before the bitmap it draws into.
    back: Option<(DrawTarget<ID2D1DCRenderTarget>, Dib)>,
    size: (u32, u32),
    dpi: u32,
    drawing: Option<ComPtr<ID2D1RenderTarget>>,
}

impl WindowTarget {
    pub(crate) fn new() -> Self {
        Self {
            resources: Resources::new(),
            target: None,
            back: None,
            size: (0, 0),
            dpi: 0,
            drawing: None,
        }
    }

    /// The back buffer of Direct2D 1.0 sized to the client area, which keeps the previous
    /// frame like a swap chain that is not cleared.
    fn back(&mut self, width: u32, height: u32) -> Option<&(DrawTarget<ID2D1DCRenderTarget>, Dib)> {
        if self
            .back
            .as_ref()
            .is_none_or(|(_, dib)| (dib.width, dib.height) != (width, height))
        {
            self.back = None;
            let dib = Dib::new(width, height)?;
            let target = bitmap_target(&self.resources, &dib).ok()?;
            self.back = Some((target, dib));
        }
        self.back.as_ref()
    }

    /// The cached render target resized to the client area, or a new one.
    fn get(
        &mut self,
        hwnd: HWND,
        width: u32,
        height: u32,
        dpi: f32,
    ) -> Option<DrawTarget<ID2D1HwndRenderTarget>> {
        let size = D2D_SIZE_U { width, height };
        if let Some(target) = &self.target {
            if self.size != (width, height) {
                unsafe { target.native.Resize(&size) }.ok()?;
                self.size = (width, height);
            }
            if self.dpi != dpi as u32 {
                unsafe { target.native.SetDpi(dpi, dpi) };
                self.dpi = dpi as u32;
            }
            return Some(target.clone());
        }
        let target = unsafe {
            self.resources
                .factory
                .CreateHwndRenderTarget(
                    &D2D1_RENDER_TARGET_PROPERTIES {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: dpi,
                        dpiY: dpi,
                        ..Default::default()
                    },
                    // The window paces the frames, so presenting never waits for the display.
                    &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                        hwnd,
                        pixelSize: size,
                        presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
                    },
                )
                .and_then(DrawTarget::new)
                .ok()?
        };
        self.size = (width, height);
        self.dpi = dpi as u32;
        self.target = Some(target.clone());
        Some(target)
    }

    /// Begin drawing the client area, or `None` when the render target is unavailable.
    pub(crate) fn begin(
        &mut self,
        hwnd: HWND,
        width: u32,
        height: u32,
        scale: f32,
    ) -> Option<Context> {
        let dpi = scale * 96.0;
        let resources = self.resources.clone();
        if resources.legacy {
            let (target, dib) = self.back(width, height)?;
            // SAFETY: ID2D1DCRenderTarget begins with ID2D1RenderTarget.
            let native = unsafe { target.native.upcast() };
            let context = unsafe {
                target.native.SetDpi(dpi, dpi);
                target.native.BeginDraw();
                // SAFETY: The back buffer outlives the context, which is dropped before `end`.
                Context::new(target, resources, dib.as_mut_ptr())
            };
            self.drawing = Some(native);
            return Some(context);
        }
        let target = self.get(hwnd, width, height, dpi)?;
        unsafe { target.native.BeginDraw() };
        // SAFETY: ID2D1HwndRenderTarget begins with ID2D1RenderTarget.
        let context = unsafe { Context::new(&target, resources, null_mut()) };
        self.drawing = Some(unsafe { target.native.upcast() });
        Some(context)
    }

    /// Present the frame after its context is dropped, false when the target was lost.
    pub(crate) fn end(&mut self, hwnd: HWND) -> bool {
        let Some(target) = self.drawing.take() else {
            return true;
        };
        let drawn = unsafe { target.EndDraw(null_mut(), null_mut()) }.is_ok();
        match &self.back {
            Some((_, dib)) if self.resources.legacy => drawn && dib.present(hwnd),
            _ => drawn,
        }
    }

    /// Forget a lost render target, the next frame creates a new one.
    pub(crate) fn lose(&mut self) {
        self.target = None;
        self.back = None;
        self.drawing = None;
        self.size = (0, 0);
        self.dpi = 0;
    }
}

/// A software Direct2D render target bound to the device context of a bitmap.
pub(crate) struct OffscreenTarget {
    target: DrawTarget<ID2D1DCRenderTarget>,
    resources: Rc<Resources>,
    pixels: *mut u8,
}

impl OffscreenTarget {
    /// The bitmap must outlive the target.
    pub(crate) fn new(dib: &Dib) -> Self {
        let resources = Resources::new();
        Self {
            target: bitmap_target(&resources, dib).expect("Direct2D bitmap target"),
            resources,
            pixels: dib.as_mut_ptr(),
        }
    }

    pub(crate) fn begin(&mut self, scale: f32) -> Context {
        unsafe {
            self.target.native.SetDpi(96.0 * scale, 96.0 * scale);
            self.target.native.BeginDraw();
        }
        // SAFETY: ID2D1DCRenderTarget begins with ID2D1RenderTarget.
        unsafe { Context::new(&self.target, self.resources.clone(), self.pixels) }
    }

    pub(crate) fn end(&mut self) {
        unsafe { self.target.native.EndDraw(null_mut(), null_mut()) }
            .expect("Draw offscreen canvas");
    }
}
