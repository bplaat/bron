/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Image lists of 32-bit icons with alpha, which common controls draw from Windows XP on: the
//! toolbar icons at the size of the display scale from the resources of the executable, with
//! faded gray copies for disabled buttons, and the thumbnails of the pages.

use std::ffi::c_void;
use std::ptr::null_mut;

use bcanvas::PixelFormat;
use imageview_core::{Media, render_media};

use super::super::icon::icon_pixels;
use super::headers::*;
use super::toolbar::Icon;

/// The size of a toolbar icon in logical pixels, its ICO files have it for several display scales.
pub(super) const ICON_SIZE: f64 = 24.0;

/// An image list of square images, destroyed when dropped.
pub(super) struct ImageList {
    handle: *mut c_void,
    size: u32,
}

impl ImageList {
    /// An empty image list of images of a size in pixels.
    pub(super) fn new(size: u32) -> Self {
        // SAFETY: Creating an image list has no preconditions.
        let handle = unsafe { ImageList_Create(size as i32, size as i32, ILC_COLOR32, 16, 16) };
        Self { handle, size }
    }

    /// The toolbar icons at the size of a display scale, faded gray when disabled.
    pub(super) fn icons(icons: &[Icon], scale: f64, disabled: bool) -> Self {
        let size = (ICON_SIZE * scale).round() as u32;
        let mut list = Self::new(size);
        for &icon in icons {
            // An icon that fails to load keeps the place of its button.
            let pixels = icon_pixels(icon as u16, size as i32).unwrap_or_default();
            list.add(&pixels, (size, size), disabled);
        }
        list
    }

    /// A thumbnail of media fitted in the square of the list, small images enlarged.
    pub(super) fn add_thumbnail(&mut self, media: &Media) {
        let (width, height) = media.size();
        let canvas = (width > 0.0 && height > 0.0)
            .then(|| render_media(media.clone(), f64::from(self.size) / width.max(height)))
            .flatten();
        match canvas {
            Some(mut canvas) => {
                let size = (canvas.width(), canvas.height());
                self.add(canvas.pixels(PixelFormat::PremultipliedBgra), size, false);
            }
            None => self.add(&[], (0, 0), false),
        }
    }

    pub(super) const fn handle(&self) -> *mut c_void {
        self.handle
    }

    // Adds an image of premultiplied BGRA pixels, which the alpha blending of the list needs,
    // centered in a square.
    fn add(&mut self, bgra: &[u8], (width, height): (u32, u32), faded: bool) {
        let size = self.size;
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            // Top-down rows.
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits = null_mut();
        // SAFETY: The header describes a 32-bit top-down bitmap, the section is freed below.
        let bitmap = unsafe {
            CreateDIBSection(
                null_mut(),
                &header,
                DIB_RGB_COLORS,
                &mut bits,
                null_mut(),
                0,
            )
        };
        if bitmap.is_null() {
            return;
        }
        if bits.is_null() {
            // SAFETY: The bitmap was created above and is not handed out.
            unsafe { DeleteObject(bitmap) };
            return;
        }
        let length = size as usize * size as usize * 4;
        // SAFETY: The section holds `length` bytes, which start zeroed.
        let target = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), length) };
        let (width, height) = (width.min(size), height.min(size));
        let (left, top) = ((size - width) / 2, (size - height) / 2);
        for y in 0..height as usize {
            for x in 0..width as usize {
                let Some(&source) = bgra
                    .get((y * width as usize + x) * 4..)
                    .and_then(|pixel| pixel.first_chunk::<4>())
                else {
                    continue;
                };
                let offset = ((top as usize + y) * size as usize + left as usize + x) * 4;
                target[offset..offset + 4].copy_from_slice(&if faded {
                    fade(source)
                } else {
                    source
                });
            }
        }
        // SAFETY: The list copies the bitmap, which is deleted after.
        unsafe {
            ImageList_Add(self.handle, bitmap, null_mut());
            DeleteObject(bitmap);
        }
    }
}

impl Drop for ImageList {
    fn drop(&mut self) {
        // SAFETY: The list is owned and no longer used by its controls.
        unsafe { ImageList_Destroy(self.handle) };
    }
}

// A premultiplied BGRA pixel as a lighter gray at half its opacity, like the disabled toolbar
// icons of Windows.
fn fade([blue, green, red, alpha]: [u8; 4]) -> [u8; 4] {
    let [blue, green, red, alpha] = [blue, green, red, alpha].map(u32::from);
    if alpha == 0 {
        return [0; 4];
    }
    // The gray of the straight color, whose weights sum to 256.
    let gray = (((red * 77 + green * 150 + blue * 29) * 255 / alpha) >> 8).min(255);
    let alpha = alpha / 2;
    let light = ((gray + (255 - gray) / 3) * alpha + 127) / 255;
    [light as u8, light as u8, light as u8, alpha as u8]
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_fade_to_light_gray() {
        assert_eq!(fade([0, 0, 0, 255]), [42, 42, 42, 127]);
        assert_eq!(fade([255, 255, 255, 255]), [127, 127, 127, 127]);
        assert_eq!(fade([0, 0, 0, 0]), [0, 0, 0, 0]);
    }
}
