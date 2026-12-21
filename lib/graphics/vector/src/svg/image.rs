/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bcanvas::{CanvasImage, premultiplied_bgra};

/// The images of an `image` element.
#[derive(Clone)]
pub(super) struct EmbeddedImage {
    pub(super) image: CanvasImage,
    /// White with the luminance of the image as its alpha, for luminance masks.
    pub(super) luminance: Option<CanvasImage>,
}

/// Decodes a bitmap embedded as a base64 data URL, in any format of the image crate whatever
/// its media type says. External files are never read.
pub(super) fn decode(href: &str) -> Option<image::Image> {
    let (header, data) = href.trim().split_once(',')?;
    let (scheme, header) = header.split_at_checked(5)?;
    if !scheme.eq_ignore_ascii_case("data:") || !header.trim_end().ends_with(";base64") {
        return None;
    }
    // Editors wrap long lines, also with character references.
    let mut data = data.replace("&#10;", "").replace("&#xA;", "");
    data.retain(|character| !character.is_ascii_whitespace());
    let data = STANDARD.decode(data).ok()?;
    image::decode(&data).ok()
}

/// The canvas image of the first frame.
pub(super) fn canvas_image(image: &image::Image) -> CanvasImage {
    CanvasImage::from_premultiplied_bgra(
        image.width(),
        image.height(),
        premultiplied_bgra(image.pixels()),
    )
}

/// The coverage of the first frame in a luminance mask.
pub(super) fn luminance_image(image: &image::Image) -> CanvasImage {
    let pixels = image
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[red, green, blue, alpha]| {
            let luminance =
                f32::from(red) * 0.2126 + f32::from(green) * 0.7152 + f32::from(blue) * 0.0722;
            let coverage = (luminance * f32::from(alpha) / 255.0).round() as u8;
            [255, 255, 255, coverage]
        })
        .collect::<Vec<_>>();
    CanvasImage::from_premultiplied_bgra(image.width(), image.height(), premultiplied_bgra(&pixels))
}
