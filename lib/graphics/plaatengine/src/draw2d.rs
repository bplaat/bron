/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The 2D layer over the scene: rectangles, images, lines and text in logical pixels with the
//! origin at the top left. Text is drawn from a glyph atlas that bcanvas fills with the system
//! font, so every script and emoji works and all text of a frame shares one texture. The consoles
//! draw the pixel font instead.

use std::collections::HashMap;

use crate::font::FontCanvas;
use crate::material::Texture;
use crate::math::{Color, Mat4, Vec2, vec2};
use crate::render::{MaterialState, Rect, TextureData, Vertex};
use crate::renderer::Renderer;

// The consoles have little memory and only the pixel font
#[cfg(not(console))]
const ATLAS_SIZE: u32 = 1024;
#[cfg(console)]
const ATLAS_SIZE: u32 = 256;
const GLYPH_PADDING: u32 = 2;

#[derive(Clone, Copy)]
struct Glyph {
    // The place in the atlas and the offset from the pen at the baseline, in pixels
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    left: f32,
    top: f32,
    advance: f32,
}

/// The glyphs drawn so far, in one texture.
struct GlyphAtlas {
    canvas: FontCanvas,
    glyphs: HashMap<(char, u32), Glyph>,
    ascents: HashMap<u32, f32>,
    shelf: (u32, u32, u32),
    texture: Option<Texture>,
    dirty: bool,
}

impl GlyphAtlas {
    fn new() -> Self {
        Self {
            canvas: FontCanvas::new(ATLAS_SIZE),
            glyphs: HashMap::new(),
            ascents: HashMap::new(),
            shelf: (0, 0, 0),
            texture: None,
            dirty: true,
        }
    }

    fn ascent(&mut self, px: u32) -> f32 {
        if let Some(ascent) = self.ascents.get(&px) {
            return *ascent;
        }
        let ascent = self.canvas.ascent(px);
        self.ascents.insert(px, ascent);
        ascent
    }

    fn glyph(&mut self, c: char, px: u32) -> Glyph {
        if let Some(glyph) = self.glyphs.get(&(c, px)) {
            return *glyph;
        }
        let Some(metrics) = self.canvas.measure(c, px) else {
            return Glyph {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                left: 0.0,
                top: 0.0,
                advance: px as f32 * 0.5,
            };
        };
        let left = metrics.left.max(0.0).ceil();
        let right = metrics.right.ceil();
        let ascent = metrics.ascent.ceil();
        let descent = metrics.descent.ceil();
        let width = (left + right) as u32 + GLYPH_PADDING * 2;
        let height = (ascent + descent) as u32 + GLYPH_PADDING * 2;

        // Find a place on a shelf, start over when the atlas is full
        let (mut x, mut y, mut shelf_height) = self.shelf;
        if x + width > ATLAS_SIZE {
            (x, y, shelf_height) = (0, y + shelf_height, 0);
        }
        if y + height > ATLAS_SIZE {
            self.glyphs.clear();
            self.canvas.clear();
            (x, y, shelf_height) = (0, 0, 0);
        }
        self.shelf = (x + width, y, shelf_height.max(height));

        let (pen_x, baseline) = (
            (x + GLYPH_PADDING) as f32 + left,
            (y + GLYPH_PADDING) as f32 + ascent,
        );
        self.canvas.fill(c, px, pen_x, baseline);
        self.dirty = true;
        let glyph = Glyph {
            x,
            y,
            width,
            height,
            left: left + GLYPH_PADDING as f32,
            top: ascent + GLYPH_PADDING as f32,
            advance: metrics.advance,
        };
        self.glyphs.insert((c, px), glyph);
        glyph
    }

    fn texture(&mut self) -> Texture {
        if self.dirty || self.texture.is_none() {
            let pixels = self.canvas.pixels();
            self.texture = Some(Texture::from_data(TextureData {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                pixels,
                repeat: false,
                smooth: true,
            }));
            self.dirty = false;
        }
        self.texture
            .clone()
            .unwrap_or_else(|| unreachable!("the atlas texture was just made"))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Color,
    Atlas,
    Image(usize),
}

/// A place in the 2D layer to insert a shape behind what was drawn after it, see
/// [`Draw2d::mark`].
#[derive(Clone, Copy, Debug)]
pub struct Mark(usize);

/// The 2D drawing of a frame.
pub struct Draw2d {
    quads: Vec<(Source, [Vertex; 6])>,
    images: Vec<Texture>,
    atlas: GlyphAtlas,
    scale: f32,
}

fn quad(rect: [f32; 4], uv: [f32; 4], color: Color) -> [Vertex; 6] {
    let [x, y, w, h] = rect;
    let [u0, v0, u1, v1] = uv;
    let corner = |px: f32, py: f32, u: f32, v: f32| Vertex {
        position: [px, py, 0.0],
        normal: [0.0, 0.0, 1.0],
        color,
        uv: [u, v],
    };
    let (a, b, c, d) = (
        corner(x, y, u0, v0),
        corner(x + w, y, u1, v0),
        corner(x + w, y + h, u1, v1),
        corner(x, y + h, u0, v1),
    );
    [a, d, c, a, c, b]
}

impl Draw2d {
    pub(crate) fn new() -> Self {
        Self {
            quads: Vec::new(),
            images: Vec::new(),
            atlas: GlyphAtlas::new(),
            scale: 1.0,
        }
    }

    pub(crate) fn begin(&mut self, scale: f32) {
        self.quads.clear();
        self.images.clear();
        self.scale = scale.max(0.5);
    }

    /// Fills a rectangle.
    pub fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, color: Color) {
        if color.a > 0 {
            self.quads
                .push((Source::Color, quad([x, y, width, height], [0.0; 4], color)));
        }
    }

    /// Draws the outline of a rectangle.
    pub fn stroke_rect(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        line: f32,
        color: Color,
    ) {
        self.rect(x, y, width, line, color);
        self.rect(x, y + height - line, width, line, color);
        self.rect(x, y + line, line, height - line * 2.0, color);
        self.rect(x + width - line, y + line, line, height - line * 2.0, color);
    }

    /// Draws a line with a width.
    pub fn line(&mut self, from: Vec2, to: Vec2, width: f32, color: Color) {
        let direction = to - from;
        let length = direction.length();
        if length == 0.0 || color.a == 0 {
            return;
        }
        let normal = vec2(-direction.y, direction.x) / length * (width * 0.5);
        let corner = |p: Vec2| Vertex {
            position: [p.x, p.y, 0.0],
            normal: [0.0, 0.0, 1.0],
            color,
            uv: [0.0, 0.0],
        };
        let (a, b, c, d) = (
            corner(from + normal),
            corner(to + normal),
            corner(to - normal),
            corner(from - normal),
        );
        self.quads.push((Source::Color, [a, d, c, a, c, b]));
    }

    /// Draws a texture stretched over a rectangle, tinted with a color.
    pub fn image(
        &mut self,
        texture: &Texture,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        tint: Color,
    ) {
        let index = match self.images.iter().position(|image| image == texture) {
            Some(index) => index,
            None => {
                self.images.push(texture.clone());
                self.images.len() - 1
            }
        };
        self.quads.push((
            Source::Image(index),
            quad([x, y, width, height], [0.0, 0.0, 1.0, 1.0], tint),
        ));
    }

    /// The width of a line of text in logical pixels.
    pub fn text_width(&mut self, text: &str, size: f32) -> f32 {
        let px = (size * self.scale).round().max(1.0) as u32;
        text.chars()
            .map(|c| self.atlas.glyph(c, px).advance)
            .sum::<f32>()
            / self.scale
    }

    /// Draws a line of text with its top left corner at a point, returns its width.
    pub fn text(&mut self, text: &str, x: f32, y: f32, size: f32, color: Color) -> f32 {
        let scale = self.scale;
        let px = (size * scale).round().max(1.0) as u32;
        let baseline = (y * scale + self.atlas.ascent(px)).round();
        let mut pen = x * scale;
        let atlas = ATLAS_SIZE as f32;
        for c in text.chars() {
            let glyph = self.atlas.glyph(c, px);
            if glyph.width > 0 && !c.is_whitespace() {
                let left = (pen - glyph.left).round();
                let top = baseline - glyph.top;
                self.quads.push((
                    Source::Atlas,
                    quad(
                        [
                            left / scale,
                            top / scale,
                            glyph.width as f32 / scale,
                            glyph.height as f32 / scale,
                        ],
                        [
                            glyph.x as f32 / atlas,
                            glyph.y as f32 / atlas,
                            (glyph.x + glyph.width) as f32 / atlas,
                            (glyph.y + glyph.height) as f32 / atlas,
                        ],
                        color,
                    ),
                ));
            }
            pen += glyph.advance;
        }
        pen / scale - x
    }

    /// A place to insert a shape later behind everything drawn after it, for backgrounds whose
    /// size is only known after their content.
    pub const fn mark(&self) -> Mark {
        Mark(self.quads.len())
    }

    /// Fills a rectangle behind everything drawn after a mark.
    pub fn rect_at(&mut self, mark: Mark, x: f32, y: f32, width: f32, height: f32, color: Color) {
        if color.a > 0 {
            self.quads.insert(
                mark.0.min(self.quads.len()),
                (Source::Color, quad([x, y, width, height], [0.0; 4], color)),
            );
        }
    }

    /// Draws the frame's 2D layer over everything, for a surface of a logical size.
    pub(crate) fn flush(&mut self, renderer: &mut Renderer, size: Vec2) {
        if self.quads.is_empty() {
            return;
        }
        let (width, height) = renderer_size(renderer);
        renderer.backend_viewport(Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        });
        renderer.backend_camera(
            &Mat4::IDENTITY,
            &Mat4::orthographic(0.0, size.x, size.y, 0.0, -1.0, 1.0),
        );
        let atlas = self
            .quads
            .iter()
            .any(|(source, _)| *source == Source::Atlas)
            .then(|| self.atlas.texture());
        let quads = std::mem::take(&mut self.quads);
        let mut start = 0;
        while start < quads.len() {
            let source = quads[start].0;
            let end = quads[start..]
                .iter()
                .position(|(s, _)| *s != source)
                .map_or(quads.len(), |n| start + n);
            let texture = match source {
                Source::Color => None,
                Source::Atlas => atlas.as_ref(),
                Source::Image(index) => self.images.get(index),
            };
            renderer.material(&MaterialState::screen(), texture);
            let vertices: Vec<Vertex> = quads[start..end].iter().flat_map(|(_, q)| *q).collect();
            renderer.draw_immediate(&vertices);
            start = end;
        }
        self.quads = quads;
        self.quads.clear();
    }
}

fn renderer_size(renderer: &Renderer) -> (f32, f32) {
    let (width, height) = renderer.size();
    (width as f32, height as f32)
}
