/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The display frames of a window, from `requestAnimationFrame`.

use std::cell::Cell;
use std::rc::{Rc, Weak};

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

use super::page;
use crate::NativeWindowHandle;
use crate::content::ContentHost;

pub(crate) struct FrameSource(Rc<Frames>);

struct Frames {
    request: Cell<Option<i32>>,
    callback: Closure<dyn FnMut()>,
}

impl FrameSource {
    pub(crate) fn new(handle: NativeWindowHandle, host: Weak<ContentHost>) -> Option<Self> {
        let NativeWindowHandle::Web(_) = handle else {
            return None;
        };
        Some(Self(Rc::new_cyclic(|frames: &Weak<Frames>| {
            let frames = frames.clone();
            Frames {
                request: Cell::new(None),
                callback: Closure::new(move || {
                    if let Some(frames) = frames.upgrade() {
                        frames.request.set(None);
                    }
                    if let Some(host) = host.upgrade() {
                        host.animation_frame();
                    }
                }),
            }
        })))
    }

    pub(crate) fn request(&self) {
        if self.0.request.get().is_none() {
            let request = page()
                .request_animation_frame(self.0.callback.as_ref().unchecked_ref())
                .ok();
            self.0.request.set(request);
        }
    }
}

impl Drop for FrameSource {
    fn drop(&mut self) {
        if let Some(request) = self.0.request.take() {
            let _ = page().cancel_animation_frame(request);
        }
    }
}
