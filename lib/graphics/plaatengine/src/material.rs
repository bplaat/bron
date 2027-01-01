/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Textures and the fixed material model: unlit or lit by the lights, a color, a texture, an
//! alpha mode, fog and the texture repeat.

use std::rc::Rc;

use crate::geometry::next_id;
use crate::math::{Color, Vec2, vec2};
use crate::render::{Blend, MaterialState, TextureData};
use crate::shader::CustomShader;

pub(crate) struct TextureAsset {
    pub(crate) id: usize,
    pub(crate) data: TextureData,
}

/// A shared image, the renderer uploads it to the GPU the first time it is drawn.
#[derive(Clone)]
pub struct Texture(pub(crate) Rc<TextureAsset>);

impl std::fmt::Debug for Texture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Texture")
            .field("width", &self.0.data.width)
            .field("height", &self.0.data.height)
            .finish()
    }
}

impl Texture {
    /// A repeating, smoothed texture of tightly packed RGBA8 pixels with straight alpha.
    pub fn from_rgba(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        assert_eq!(
            pixels.len(),
            (width * height * 4) as usize,
            "RGBA8 pixel count"
        );
        Self::from_data(TextureData {
            width,
            height,
            pixels,
            repeat: true,
            smooth: true,
        })
    }

    pub(crate) fn from_data(data: TextureData) -> Self {
        Self(Rc::new(TextureAsset {
            id: next_id(),
            data,
        }))
    }

    /// Decodes a PNG or JPEG image.
    pub fn decode(bytes: &[u8]) -> Result<Self, image::DecodeError> {
        let image = image::decode(bytes)?;
        Ok(Self::from_rgba(
            image.width(),
            image.height(),
            image.pixels().to_vec(),
        ))
    }

    /// The texture with sharp pixels instead of smoothed ones, for pixel art.
    pub fn pixelated(self) -> Self {
        let mut data = self.0.data.clone();
        data.smooth = false;
        Self::from_data(data)
    }

    /// The texture clamped at its edges instead of repeating.
    pub fn clamped(self) -> Self {
        let mut data = self.0.data.clone();
        data.repeat = false;
        Self::from_data(data)
    }

    /// The width in pixels.
    pub fn width(&self) -> u32 {
        self.0.data.width
    }

    /// The height in pixels.
    pub fn height(&self) -> u32 {
        self.0.data.height
    }
}

/// How a material uses the alpha of its color and texture.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlphaMode {
    /// Alpha is ignored.
    #[default]
    Opaque,
    /// Texels with less than half alpha are left out, for leaves and fences.
    Cutout,
    /// It mixes with what is behind it, drawn after the opaque meshes from back to front.
    Blend,
    /// It adds its light, for glows.
    Additive,
}

/// How a mesh looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Whether the lights light it.
    pub lit: bool,
    /// The color the vertex colors and texture are multiplied with.
    pub color: Color,
    /// The texture, if any.
    pub texture: Option<Texture>,
    /// How the alpha is used.
    pub alpha: AlphaMode,
    /// Whether the fog covers it.
    pub fog: bool,
    /// Whether both sides of the triangles are drawn.
    pub double_sided: bool,
    /// How often the texture repeats.
    pub repeat: Vec2,
    /// How far the texture is moved, in texture widths.
    pub offset: Vec2,
    /// The custom shader that draws it on webgpu, the other backends draw the fields above.
    pub shader: Option<CustomShader>,
}

impl PartialEq for Texture {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Default for Material {
    fn default() -> Self {
        Self::lambert()
    }
}

impl Material {
    /// A material that the lights light, like three.js' `MeshLambertMaterial`.
    pub const fn lambert() -> Self {
        Self {
            lit: true,
            color: Color::WHITE,
            texture: None,
            alpha: AlphaMode::Opaque,
            fog: true,
            double_sided: false,
            repeat: vec2(1.0, 1.0),
            offset: Vec2::ZERO,
            shader: None,
        }
    }

    /// A material that shows its color as is, like three.js' `MeshBasicMaterial`.
    pub const fn unlit() -> Self {
        let mut material = Self::lambert();
        material.lit = false;
        material
    }

    /// The material with a color.
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// The material with a texture.
    pub fn with_texture(mut self, texture: Texture) -> Self {
        self.texture = Some(texture);
        self
    }

    /// The material with an alpha mode.
    pub const fn with_alpha(mut self, alpha: AlphaMode) -> Self {
        self.alpha = alpha;
        self
    }

    /// The material drawn by a custom shader on webgpu, over its fixed function look.
    pub fn with_shader(mut self, shader: CustomShader) -> Self {
        self.shader = Some(shader);
        self
    }

    /// The material with both sides of its triangles drawn.
    pub const fn double_sided(mut self) -> Self {
        self.double_sided = true;
        self
    }

    /// The material without fog.
    pub const fn without_fog(mut self) -> Self {
        self.fog = false;
        self
    }

    /// The material with its texture repeated a number of times.
    pub const fn with_repeat(mut self, x: f32, y: f32) -> Self {
        self.repeat = vec2(x, y);
        self
    }

    pub(crate) const fn is_transparent(&self) -> bool {
        matches!(self.alpha, AlphaMode::Blend | AlphaMode::Additive)
    }

    pub(crate) const fn state(&self) -> MaterialState {
        MaterialState {
            color: self.color,
            lit: self.lit,
            cutout: matches!(self.alpha, AlphaMode::Cutout),
            fog: self.fog,
            blend: match self.alpha {
                AlphaMode::Opaque | AlphaMode::Cutout => Blend::Opaque,
                AlphaMode::Blend => Blend::Alpha,
                AlphaMode::Additive => Blend::Additive,
            },
            depth_test: true,
            depth_write: !self.is_transparent(),
            cull: !self.double_sided,
            uv_transform: [self.repeat.x, self.repeat.y, self.offset.x, self.offset.y],
        }
    }
}
