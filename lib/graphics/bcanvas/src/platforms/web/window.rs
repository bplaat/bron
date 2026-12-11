/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use bwindow::{NativeContentHandle, WindowAttachment, WindowEventSender};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::HtmlCanvasElement;

use super::context::PlatformCanvasContext;
use super::page;
use crate::CanvasRenderingContext2d;

// Draws the canvas of the window at the display frames it requests, the window delivers the
// interaction and paces the animation frames.
struct CanvasData {
    canvas: HtmlCanvasElement,
    sender: WindowEventSender,
    closed: Cell<bool>,
    painting: Cell<bool>,
    request: Cell<Option<i32>>,
    paint: Closure<dyn FnMut()>,
    frame: RefCell<Option<CanvasRenderingContext2d<'static>>>,
}

impl CanvasData {
    fn request_redraw(&self) {
        if self.closed.get() {
            return;
        }
        // Redraws requested while painting wait for the next display frame.
        if self.painting.get() {
            self.sender.request_animation_frame();
        } else if self.request.get().is_none() {
            let request = page()
                .request_animation_frame(self.paint.as_ref().unchecked_ref())
                .ok();
            self.request.set(request);
        }
    }

    /// Size the backing store to the layout of the canvas and let the window draw a frame.
    fn paint(&self) {
        self.request.set(None);
        if self.closed.get() || self.painting.replace(true) {
            return;
        }
        let scale = page().device_pixel_ratio() as f32;
        // The layout size of the window, as bwindow measures it.
        let rect = self.canvas.get_bounding_client_rect();
        let (width, height) = (rect.width() as f32, rect.height() as f32);
        let mut context = PlatformCanvasContext::new(
            &self.canvas,
            (width * scale).round() as u32,
            (height * scale).round() as u32,
            scale,
        );
        context.clear_rect(0.0, 0.0, width, height);
        *self.frame.borrow_mut() =
            Some(CanvasRenderingContext2d::new(context, width, height, scale));
        let drawn = self.sender.redraw(|| {
            self.frame.borrow_mut().take();
        });
        self.frame.borrow_mut().take();
        self.painting.set(false);
        if !drawn {
            self.request_redraw();
        }
    }

    fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        self.frame.borrow_mut().take();
        if let Some(request) = self.request.take() {
            let _ = page().cancel_animation_frame(request);
        }
    }
}

pub(crate) struct PlatformCanvas {
    data: Rc<CanvasData>,
    attachment: WindowAttachment,
}

impl PlatformCanvas {
    pub(crate) fn new(attachment: WindowAttachment) -> Self {
        let canvas = unsafe { attachment.content_handle() }
            .and_then(NativeContentHandle::web_canvas)
            .expect("an open web window");
        let data = Rc::new_cyclic(|data: &Weak<CanvasData>| {
            let data = data.clone();
            CanvasData {
                canvas,
                sender: attachment.event_sender(),
                closed: Cell::new(false),
                painting: Cell::new(false),
                request: Cell::new(None),
                paint: Closure::new(move || {
                    if let Some(data) = data.upgrade() {
                        data.paint();
                    }
                }),
                frame: RefCell::new(None),
            }
        });
        let redraw = Rc::downgrade(&data);
        attachment.on_redraw(move || {
            if let Some(data) = redraw.upgrade() {
                data.request_redraw();
            }
        });
        let close = Rc::downgrade(&data);
        attachment.on_close(move || {
            if let Some(data) = close.upgrade() {
                data.close();
            }
        });
        data.request_redraw();
        Self { data, attachment }
    }

    pub(crate) fn request_redraw(&self) {
        self.data.request_redraw();
    }

    pub(crate) fn request_animation_frame(&self) {
        self.attachment.request_animation_frame();
    }

    pub(crate) fn draw(
        &mut self,
        draw: impl for<'frame> FnOnce(&mut CanvasRenderingContext2d<'frame>),
    ) -> bool {
        if self.attachment.is_closed() {
            return false;
        }
        let frame = self.data.frame.borrow_mut().take();
        let Some(mut frame) = frame else { return false };
        draw(&mut frame);
        true
    }
}

impl Drop for PlatformCanvas {
    fn drop(&mut self) {
        self.attachment.disconnect();
        self.data.close();
    }
}
