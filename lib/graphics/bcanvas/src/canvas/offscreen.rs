/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::sync::{Arc, Mutex, PoisonError};

use super::CanvasRenderingContext2d;
use crate::platforms::PlatformOffscreenCanvas;
use crate::recording::{Backend, Ops, Recorder};
use crate::transform::Transform;

/// The byte order and alpha of the tightly packed sRGB pixels of an `OffscreenCanvas`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    /// RGBA8 with straight alpha, the pixels of an image bitmap.
    Rgba,
    /// BGRA8 with premultiplied alpha, the pixels of a `CanvasImage`.
    PremultipliedBgra,
    /// RGBA8 with premultiplied alpha.
    PremultipliedRgba,
}

impl PixelFormat {
    /// The premultiplied format this platform draws in, which `OffscreenCanvas::pixels`
    /// returns with the least work: BGRA on Windows, Linux, macOS and iOS, and RGBA on
    /// Android and the web.
    pub const NATIVE_PREMULTIPLIED: Self =
        if cfg!(any(target_os = "android", target_family = "wasm")) {
            Self::PremultipliedRgba
        } else {
            Self::PremultipliedBgra
        };

    pub(super) const fn is_premultiplied(self) -> bool {
        !matches!(self, Self::Rgba)
    }
}

/// A 2D canvas without a window, which paints tightly packed sRGB pixels or records its
/// drawing to replay with `draw_canvas`. It can be shared between threads.
pub struct OffscreenCanvas {
    pub(super) backend: OffscreenBackend,
    pub(super) width: u32,
    pub(super) height: u32,
    scale_factor: f32,
    pub(super) logical_size: (f32, f32),
}

pub(super) enum OffscreenBackend {
    // Locked, so drawing the canvas into another can read its pixels.
    Pixels(Mutex<PlatformOffscreenCanvas>),
    // The recorded drawing, with its pixels once they are read.
    Recording {
        ops: Ops,
        needs_layer: bool,
        raster: Mutex<Option<PlatformOffscreenCanvas>>,
    },
}

impl OffscreenCanvas {
    /// Create a transparent offscreen canvas with one logical pixel per output pixel.
    pub fn new(width: u32, height: u32) -> Self {
        Self::with_scale_factor(width, height, 1.0)
    }

    /// Create a canvas with logical dimensions and a native pixel scale.
    /// Bitmap dimensions are rounded up; drawing coordinates remain logical pixels.
    pub fn with_scale_factor(width: u32, height: u32, scale_factor: f32) -> Self {
        assert!(
            scale_factor.is_finite() && scale_factor > 0.0,
            "invalid canvas scale factor"
        );
        let logical_size = (width as f32, height as f32);
        let (width, height) = pixel_size(logical_size, scale_factor)
            .filter(|&(width, height)| width > 0 && height > 0)
            .expect("canvas dimensions must be nonzero and fit in i32");
        let platform = new_platform(width, height).expect("canvas dimensions are too large");
        Self {
            backend: OffscreenBackend::Pixels(Mutex::new(platform)),
            width,
            height,
            scale_factor,
            logical_size,
        }
    }

    /// Create a canvas that records its drawing instead of painting pixels. Drawing it with
    /// `draw_canvas` replays the drawing, so it stays sharp at any size. The logical
    /// dimensions may be fractional, zero or larger than a bitmap; its pixels are painted
    /// when first read and are empty when they do not fit a bitmap.
    pub fn new_recording(width: f32, height: f32) -> Self {
        assert!(
            width.is_finite() && height.is_finite() && width >= 0.0 && height >= 0.0,
            "invalid canvas dimensions"
        );
        let logical_size = (width, height);
        let (width, height) = pixel_size(logical_size, 1.0).unwrap_or((0, 0));
        Self {
            backend: OffscreenBackend::Recording {
                ops: Ops::default(),
                needs_layer: false,
                raster: Mutex::default(),
            },
            width,
            height,
            scale_factor: 1.0,
            logical_size,
        }
    }

    /// Record a drawing whose input RGB channels are linear sRGB. Playback composites
    /// into an isolated linear RGBA8 surface at device resolution, then encodes to sRGB.
    pub fn record_linear_rgb(
        width: f32,
        height: f32,
        draw: impl for<'frame> FnOnce(&mut CanvasRenderingContext2d<'frame>),
    ) -> Self {
        let mut canvas = Self::new_recording(width, height);
        canvas.draw(draw);
        if let OffscreenBackend::Recording {
            ops, needs_layer, ..
        } = &mut canvas.backend
        {
            *ops = Arc::new(vec![crate::recording::Op::LinearRgb(
                std::mem::take(ops),
                [width, height],
            )]);
            *needs_layer = false;
        }
        canvas
    }

    /// Native pixels per logical pixel.
    pub const fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// Width in pixels.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Logical width, the width of its drawing coordinates.
    pub const fn logical_width(&self) -> f32 {
        self.logical_size.0
    }

    /// Logical height, the height of its drawing coordinates.
    pub const fn logical_height(&self) -> f32 {
        self.logical_size.1
    }

    /// Number of bytes between adjacent rows.
    pub const fn bytes_per_row(&self) -> u32 {
        self.width * 4
    }

    /// Draw into the canvas with the same API as a window canvas. A recording keeps the
    /// drawing of earlier calls.
    pub fn draw(&mut self, draw: impl for<'frame> FnOnce(&mut CanvasRenderingContext2d<'frame>)) {
        let (width, height) = self.logical_size;
        match &mut self.backend {
            OffscreenBackend::Pixels(platform) => {
                let platform = platform.get_mut().unwrap_or_else(PoisonError::into_inner);
                let mut context = CanvasRenderingContext2d::new(
                    platform.begin_draw(self.scale_factor),
                    width,
                    height,
                    self.scale_factor,
                );
                draw(&mut context);
                drop(context);
                platform.end_draw();
            }
            OffscreenBackend::Recording {
                ops,
                raster,
                needs_layer,
            } => {
                // Recordings that drew these ops keep them shared, the new ops replay them.
                let previous = match Arc::get_mut(ops) {
                    Some(unique) => std::mem::take(unique),
                    None => vec![crate::recording::Op::Replay(Box::new((
                        ops.clone(),
                        Transform::IDENTITY,
                    )))],
                };
                let backend = Backend::Recording(Recorder::new(previous));
                let mut context =
                    CanvasRenderingContext2d::with_backend(backend, width, height, 1.0);
                // Drawings keep their transform and clip to themselves.
                context.backend.save();
                draw(&mut context);
                context.close();
                context.backend.restore();
                if let Backend::Recording(recorder) = &mut context.backend {
                    *needs_layer |= recorder.needs_layer;
                    let mut recorded = std::mem::take(&mut recorder.ops);
                    recorded.shrink_to_fit();
                    match Arc::get_mut(ops) {
                        Some(unique) => *unique = recorded,
                        None => *ops = Arc::new(recorded),
                    }
                }
                *raster.get_mut().unwrap_or_else(PoisonError::into_inner) = None;
            }
        }
    }

    /// Return tightly packed sRGB pixels in `format`. A recording without pixels returns no
    /// pixels.
    pub fn pixels(&mut self, format: PixelFormat) -> &[u8] {
        match &mut self.backend {
            OffscreenBackend::Pixels(platform) => platform
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner)
                .pixels(format),
            OffscreenBackend::Recording { ops, raster, .. } => {
                let raster = raster.get_mut().unwrap_or_else(PoisonError::into_inner);
                if raster.is_none()
                    && let Some(mut platform) = new_platform(self.width, self.height)
                {
                    let mut backend = Backend::Platform(platform.begin_draw(self.scale_factor));
                    backend.replay(
                        ops,
                        Transform::IDENTITY,
                        self.scale_factor,
                        self.logical_size.into(),
                    );
                    drop(backend);
                    platform.end_draw();
                    *raster = Some(platform);
                }
                raster
                    .as_mut()
                    .map_or(&[], |platform| platform.pixels(format))
            }
        }
    }

    /// Copy the current pixels into an image bitmap for encoding or further processing.
    #[cfg(feature = "image")]
    pub fn to_bitmap(&mut self) -> Result<image::Bitmap, image::EncodeError> {
        image::Bitmap::new(
            self.width,
            self.height,
            self.pixels(PixelFormat::Rgba).to_vec(),
        )
    }
}

// The bitmap dimensions of logical dimensions, rounded up, when they fit in i32.
fn pixel_size((width, height): (f32, f32), scale_factor: f32) -> Option<(u32, u32)> {
    let width = (f64::from(width) * f64::from(scale_factor)).ceil();
    let height = (f64::from(height) * f64::from(scale_factor)).ceil();
    (width <= f64::from(i32::MAX) && height <= f64::from(i32::MAX))
        .then_some((width as u32, height as u32))
}

// A bitmap of nonzero dimensions whose bytes fit in u32.
pub(crate) fn new_platform(width: u32, height: u32) -> Option<PlatformOffscreenCanvas> {
    let length = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .filter(|_| width > 0 && height > 0)?;
    Some(PlatformOffscreenCanvas::new(
        width,
        height,
        usize::try_from(length).ok()?,
    ))
}

/// Convert straight-alpha sRGB RGBA8 pixels to the premultiplied BGRA8 pixels of a
/// `CanvasImage`, in one allocation.
pub fn premultiplied_bgra(rgba: &[u8]) -> Arc<[u8]> {
    let mut pixels: Arc<[u8]> = std::iter::repeat_n(0, rgba.len()).collect();
    let unique = Arc::get_mut(&mut pixels).expect("new pixels are unique");
    convert_pixels(
        rgba,
        unique,
        PixelFormat::Rgba,
        PixelFormat::PremultipliedBgra,
    );
    pixels
}

/// Encode the straight color channels of pixels in a format as premultiplied BGRA8. The alpha
/// conversions vectorize in their own passes, only the encoding looks up channel by channel.
pub(crate) fn encode_bgra(
    pixels: &[u8],
    format: PixelFormat,
    encode: impl Fn(u8) -> u8,
) -> Arc<[u8]> {
    let mut straight = vec![0; pixels.len()];
    convert_pixels(pixels, &mut straight, format, PixelFormat::Rgba);
    for pixel in straight.as_chunks_mut::<4>().0 {
        for channel in &mut pixel[..3] {
            *channel = encode(*channel);
        }
    }
    premultiplied_bgra(&straight)
}

/// The pixels of an offscreen canvas converted from its native storage, kept until it draws
/// again.
#[derive(Default)]
pub(crate) struct ConvertedPixels {
    pixels: Vec<u8>,
    format: Option<PixelFormat>,
}

impl ConvertedPixels {
    /// Forget the converted pixels, the canvas drew new ones.
    pub(crate) const fn clear(&mut self) {
        self.format = None;
    }

    /// Return `storage` of the `native` format in `format`, converting only when it differs.
    pub(crate) fn get<'a>(
        &'a mut self,
        storage: &'a [u8],
        native: PixelFormat,
        format: PixelFormat,
    ) -> &'a [u8] {
        if format == native {
            return storage;
        }
        if self.format != Some(format) {
            self.pixels.resize(storage.len(), 0);
            convert_pixels(storage, &mut self.pixels, native, format);
            self.format = Some(format);
        }
        &self.pixels
    }
}

// Converts pixels between formats with the choices made once, so every loop vectorizes.
fn convert_pixels(input: &[u8], output: &mut [u8], from: PixelFormat, to: PixelFormat) {
    let swap = (from == PixelFormat::PremultipliedBgra) != (to == PixelFormat::PremultipliedBgra);
    match (from.is_premultiplied(), to.is_premultiplied()) {
        (true, false) => convert_each(input, output, swap, unpremultiply),
        (false, true) => convert_each(input, output, swap, premultiply),
        _ => convert_each(input, output, swap, |component, _| component),
    }
}

// Writing to a separate output vectorizes where swapping channels in place does not.
fn convert_each(input: &[u8], output: &mut [u8], swap: bool, channel: impl Fn(u8, u8) -> u8) {
    let input = input.as_chunks::<4>().0;
    for (output, &[first, second, third, alpha]) in
        output.as_chunks_mut::<4>().0.iter_mut().zip(input)
    {
        let [first, third] = if swap { [third, first] } else { [first, third] };
        *output = [
            channel(first, alpha),
            channel(second, alpha),
            channel(third, alpha),
            alpha,
        ];
    }
}

fn premultiply(component: u8, alpha: u8) -> u8 {
    ((u16::from(component) * u16::from(alpha) + 127) / 255) as u8
}

// SIMD has no integer division, but these numerators stay below 2^17, so an f32 division
// truncates like an integer one. A zero alpha zeroes the numerator, and the cast saturates.
fn unpremultiply(component: u8, alpha: u8) -> u8 {
    let numerator = u16::from(component) * 255 * u16::from(alpha.min(1)) + u16::from(alpha / 2);
    (f32::from(numerator) / f32::from(alpha.max(1))) as u8
}
