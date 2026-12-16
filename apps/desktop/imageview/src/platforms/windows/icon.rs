/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The icons the resource compiler embeds in the executable: the application icon as resource 1,
//! the file type icons from 100 and the toolbar icons of the classic view from 200.

use std::ptr::{null, null_mut};

use super::headers::*;

/// The premultiplied BGRA pixels of an icon resource at `size` pixels, which Windows scales from
/// the size of the icon nearest to it.
pub(crate) fn icon_pixels(id: u16, size: i32) -> Option<Vec<u8>> {
    // SAFETY: The icon and its bitmaps are freed after their pixels are copied.
    unsafe {
        let icon = LoadImageW(
            GetModuleHandleW(null()),
            std::ptr::without_provenance(usize::from(id)),
            IMAGE_ICON,
            size,
            size,
            0,
        );
        if icon.is_null() {
            return None;
        }
        let mut info = std::mem::zeroed::<ICONINFO>();
        let found = GetIconInfo(icon, &mut info) != 0;
        DestroyIcon(icon);
        if !found {
            return None;
        }
        let hdc = GetDC(null_mut());
        // The 32-bit BGRA rows of a bitmap of the icon, top-down.
        let bits = |bitmap| {
            let mut header = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut pixels = vec![0u8; (size * size * 4) as usize];
            let lines = GetDIBits(
                hdc,
                bitmap,
                0,
                size as u32,
                pixels.as_mut_ptr().cast(),
                &mut header,
                DIB_RGB_COLORS,
            );
            (lines == size).then_some(pixels)
        };
        let mut pixels = bits(info.hbmColor);
        // An icon without an alpha channel, or one Windows XP keeps at the color depth of a
        // display below 32 bits, is opaque where its mask is black.
        if let Some(pixels) = &mut pixels
            && pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0)
            && let Some(mask) = bits(info.hbmMask)
        {
            for (pixel, mask) in pixels
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(mask.as_chunks::<4>().0)
            {
                pixel[3] = if mask[0] == 0 { 255 } else { 0 };
            }
        }
        ReleaseDC(null_mut(), hdc);
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
        let mut pixels = pixels?;
        // The bitmap rows are BGRA with straight alpha.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            let alpha = u16::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
        Some(pixels)
    }
}
