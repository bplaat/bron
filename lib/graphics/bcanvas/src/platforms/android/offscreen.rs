/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::rc::Rc;

use jni::sys::{jint, jvalue};

use super::context::{
    Clear, GlobalObject, Jni, OBJECT, PlatformCanvasContext, PlatformImage, Resources, call_void,
    with_env,
};
use crate::path::Transform;
use crate::{ConvertedPixels, PixelFormat};

/// Draws with an android.graphics.Canvas into its own premultiplied RGBA bitmap.
pub(crate) struct PlatformOffscreenCanvas {
    bitmap: GlobalObject,
    canvas: GlobalObject,
    resources: Rc<Resources>,
    storage: Vec<u8>,
    // Whether the bitmap drew pixels that `storage` does not have yet.
    dirty: bool,
    converted: ConvertedPixels,
}

// SAFETY: Global JNI references are valid on every thread, which attaches to the VM for each
// call. The shared resources only leave the canvas in the contexts of `draw`, which borrows it
// mutably, so every reference moves with the canvas.
unsafe impl Send for PlatformOffscreenCanvas {}

impl PlatformOffscreenCanvas {
    /// The format of the pixels the canvas draws into. ARGB_8888 bitmaps have premultiplied RGBA
    /// pixels.
    pub(crate) const FORMAT: PixelFormat = PixelFormat::PremultipliedRgba;

    pub(crate) fn new(width: u32, height: u32, length: usize) -> Self {
        let (bitmap, canvas, resources) = with_env(|env| {
            let jni = Jni::get(env)?;
            let bitmap = unsafe {
                env.call_static_method_unchecked(
                    &jni.bitmap_class,
                    jni.create_bitmap,
                    OBJECT,
                    &[
                        jvalue { i: width as jint },
                        jvalue { i: height as jint },
                        jvalue {
                            l: jni.argb_8888.as_raw(),
                        },
                    ],
                )
            }?
            .l()?;
            let canvas = unsafe {
                env.new_object_unchecked(
                    &jni.canvas_class,
                    jni.canvas_new,
                    &[jvalue { l: bitmap.as_raw() }],
                )
            }?;
            Ok((
                env.new_global_ref(&bitmap)?,
                env.new_global_ref(&canvas)?,
                Resources::new(env)?,
            ))
        });
        Self {
            bitmap,
            canvas,
            resources,
            storage: vec![0; length],
            dirty: false,
            converted: ConvertedPixels::default(),
        }
    }

    pub(crate) fn begin_draw(&mut self, scale: f32) -> PlatformCanvasContext {
        self.dirty = true;
        self.converted.clear();
        with_env(|env| {
            PlatformCanvasContext::new(
                env,
                &self.canvas,
                self.resources.clone(),
                Transform([scale, 0.0, 0.0, scale, 0.0, 0.0]),
                Clear::Transparent,
            )
        })
    }

    #[allow(
        clippy::missing_const_for_fn,
        reason = "keeps the shared offscreen API non-const"
    )]
    pub(crate) fn end_draw(&mut self) {}

    /// An image of the pixels to draw into another canvas. A hardware canvas draws its bitmaps
    /// when its frame ends, so the image is an immutable copy of the bitmap.
    pub(crate) fn image(&mut self, width: u32, height: u32) -> PlatformImage {
        let copy = with_env(|env| {
            let jni = Jni::get(env)?;
            let copy = unsafe {
                env.call_method_unchecked(
                    &self.bitmap,
                    jni.copy_bitmap,
                    OBJECT,
                    &[
                        jvalue {
                            l: jni.argb_8888.as_raw(),
                        },
                        jvalue { z: false },
                    ],
                )
            }?
            .l()?;
            env.new_global_ref(&copy)
        });
        PlatformImage::of_bitmap(width, height, copy)
    }

    pub(crate) fn pixels(&mut self, format: PixelFormat) -> &[u8] {
        if std::mem::take(&mut self.dirty) {
            let (storage, bitmap) = (&mut self.storage, &self.bitmap);
            with_env(|env| {
                let jni = Jni::get(env)?;
                let buffer =
                    unsafe { env.new_direct_byte_buffer(storage.as_mut_ptr(), storage.len()) }?;
                unsafe {
                    call_void(
                        env,
                        bitmap,
                        jni.copy_pixels_to_buffer,
                        &[jvalue { l: buffer.as_raw() }],
                    )
                }
            });
        }
        self.converted.get(&self.storage, Self::FORMAT, format)
    }
}
