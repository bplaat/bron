/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The canvas the glyph atlas draws its characters on: the system font through bcanvas, or the
//! pixel font on the consoles, which have no system font.

/// The size of a character at the pen.
#[derive(Clone, Copy)]
pub(crate) struct Metrics {
    /// The ink left of the pen.
    pub(crate) left: f32,
    /// The ink right of the pen.
    pub(crate) right: f32,
    /// The ink above the baseline.
    pub(crate) ascent: f32,
    /// The ink below the baseline.
    pub(crate) descent: f32,
    /// How far the pen moves on.
    pub(crate) advance: f32,
}

#[cfg(not(console))]
pub(crate) use system::FontCanvas;

#[cfg(console)]
pub(crate) use pixel::FontCanvas;

#[cfg(not(console))]
mod system {
    use super::Metrics;

    const FONT: &str = "sans-serif";

    pub(crate) struct FontCanvas(bcanvas::OffscreenCanvas);

    impl FontCanvas {
        pub(crate) fn new(size: u32) -> Self {
            Self(bcanvas::OffscreenCanvas::new(size, size))
        }

        pub(crate) fn ascent(&mut self, px: u32) -> f32 {
            let mut ascent = px as f32 * 0.8;
            self.0.draw(|ctx| {
                ctx.set_font(FONT, px as f32);
                ascent = ctx.measure_text("Mg").font_bounding_box_ascent;
            });
            ascent
        }

        pub(crate) fn measure(&mut self, c: char, px: u32) -> Option<Metrics> {
            let mut metrics = None;
            self.0.draw(|ctx| {
                ctx.set_font(FONT, px as f32);
                metrics = Some(ctx.measure_text(c.encode_utf8(&mut [0; 4])));
            });
            metrics.map(|metrics| Metrics {
                left: metrics.actual_bounding_box_left,
                right: metrics.actual_bounding_box_right.max(metrics.width),
                ascent: metrics
                    .actual_bounding_box_ascent
                    .max(metrics.font_bounding_box_ascent),
                descent: metrics
                    .actual_bounding_box_descent
                    .max(metrics.font_bounding_box_descent),
                advance: metrics.width,
            })
        }

        pub(crate) fn fill(&mut self, c: char, px: u32, pen_x: f32, baseline: f32) {
            self.0.draw(|ctx| {
                ctx.set_font(FONT, px as f32);
                ctx.set_fill_style(bcanvas::Color::rgb(255, 255, 255));
                ctx.set_text_baseline(bcanvas::TextBaseline::Alphabetic);
                ctx.fill_text(c.encode_utf8(&mut [0; 4]), pen_x, baseline);
            });
        }

        pub(crate) fn clear(&mut self) {
            self.0
                .draw(|ctx| ctx.clear_rect(0.0, 0.0, ctx.width(), ctx.height()));
        }

        pub(crate) fn pixels(&mut self) -> Vec<u8> {
            self.0.pixels(bcanvas::PixelFormat::Rgba).to_vec()
        }
    }
}

#[cfg(console)]
mod pixel {
    use super::Metrics;
    use crate::pixel_font::{self, HEIGHT, WIDTH};

    /// White pixel font glyphs on a transparent RGBA image.
    pub(crate) struct FontCanvas {
        size: u32,
        pixels: Vec<u8>,
    }

    // The size of a font pixel, the glyphs are 7 font pixels in a 9 pixel high line
    fn scale(px: u32) -> u32 {
        (px / (HEIGHT + 2)).max(1)
    }

    impl FontCanvas {
        pub(crate) fn new(size: u32) -> Self {
            Self {
                size,
                pixels: vec![0; (size * size * 4) as usize],
            }
        }

        pub(crate) fn ascent(&mut self, px: u32) -> f32 {
            ((HEIGHT + 1) * scale(px)) as f32
        }

        pub(crate) fn measure(&mut self, _c: char, px: u32) -> Option<Metrics> {
            let scale = scale(px) as f32;
            Some(Metrics {
                left: 0.0,
                right: WIDTH as f32 * scale,
                ascent: (HEIGHT + 1) as f32 * scale,
                descent: scale,
                advance: (WIDTH + 1) as f32 * scale,
            })
        }

        pub(crate) fn fill(&mut self, c: char, px: u32, pen_x: f32, baseline: f32) {
            let scale = scale(px);
            let (left, top) = (pen_x as u32, baseline as u32 - HEIGHT * scale);
            for (row, bits) in pixel_font::glyph(c).into_iter().enumerate() {
                for column in 0..WIDTH {
                    if bits >> (WIDTH - 1 - column) & 1 == 0 {
                        continue;
                    }
                    for y in 0..scale {
                        for x in 0..scale {
                            let (x, y) = (left + column * scale + x, top + row as u32 * scale + y);
                            if x < self.size && y < self.size {
                                let index = ((y * self.size + x) * 4) as usize;
                                self.pixels[index..index + 4].fill(255);
                            }
                        }
                    }
                }
            }
        }

        pub(crate) fn clear(&mut self) {
            self.pixels.fill(0);
        }

        pub(crate) fn pixels(&mut self) -> Vec<u8> {
            self.pixels.clone()
        }
    }
}
