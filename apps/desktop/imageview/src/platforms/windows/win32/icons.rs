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
        let bitmap = (width > 0.0 && height > 0.0)
            .then(|| render_media(media.clone(), f64::from(self.size) / width.max(height)))
            .flatten();
        match bitmap {
            Some(bitmap) => self.add(bitmap.data(), (bitmap.width(), bitmap.height()), false),
            None => self.add(&[], (0, 0), false),
        }
    }

    pub(super) const fn handle(&self) -> *mut c_void {
        self.handle
    }

    // Adds an image of RGBA pixels centered in a square, as premultiplied BGRA like the alpha
    // blending of the list needs.
    fn add(&mut self, rgba: &[u8], (width, height): (u32, u32), faded: bool) {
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
                let Some(source) = rgba
                    .get((y * width as usize + x) * 4..)
                    .and_then(|pixel| pixel.get(..4))
                else {
                    continue;
                };
                let offset = ((top as usize + y) * size as usize + left as usize + x) * 4;
                target[offset..offset + 4].copy_from_slice(&premultiplied_bgra(source, faded));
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

// A premultiplied BGRA pixel of an RGBA one, or of a lighter gray at half its opacity, like the
// disabled toolbar icons of Windows.
fn premultiplied_bgra(rgba: &[u8], faded: bool) -> [u8; 4] {
    let [red, green, blue, alpha] = [rgba[0], rgba[1], rgba[2], rgba[3]].map(u32::from);
    let (color, alpha) = if faded {
        let gray = (red * 77 + green * 150 + blue * 29) >> 8;
        ([gray + (255 - gray) / 3; 3], alpha / 2)
    } else {
        ([blue, green, red], alpha)
    };
    let premultiply = |value: u32| ((value * alpha + 127) / 255) as u8;
    [
        premultiply(color[0]),
        premultiply(color[1]),
        premultiply(color[2]),
        alpha as u8,
    ]
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_premultiplied_and_fade_to_light_gray() {
        assert_eq!(
            premultiplied_bgra(&[255, 0, 0, 128], false),
            [0, 0, 128, 128]
        );
        assert_eq!(premultiplied_bgra(&[0, 0, 0, 255], true), [42, 42, 42, 127]);
        assert_eq!(premultiplied_bgra(&[9, 9, 9, 0], true), [0, 0, 0, 0]);
    }
}
