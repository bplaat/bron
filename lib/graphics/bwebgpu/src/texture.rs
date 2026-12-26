/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Textures, their views, samplers and bitmap render targets.

use std::rc::{Rc, Weak};

use crate::*;

#[derive(Clone)]
pub struct Texture {
    pub(crate) inner: Rc<TextureInner>,
}

pub(crate) struct TextureInner {
    pub(crate) native: platform::Texture,
    pub(crate) owner: Weak<Shared>,
    pub(crate) size: Extent3d,
    pub(crate) mips: u32,
    pub(crate) format: TextureFormat,
    pub(crate) usage: TextureUsages,
    pub(crate) _window: Option<Rc<dyn std::any::Any>>,
}

#[derive(Clone)]
pub struct TextureView {
    pub(crate) texture: Texture,
    pub(crate) dimension: TextureViewDimension,
}

/// A render target whose pixels can be read into an image bitmap.
#[cfg(feature = "image")]
pub struct BitmapTarget {
    pub(crate) texture: Texture,
}

#[cfg(feature = "image")]
impl BitmapTarget {
    pub fn create_view(&self) -> TextureView {
        self.texture.create_view(&TextureViewDescriptor::default())
    }

    /// Wait for submitted rendering and return tightly packed RGBA8 pixels.
    pub fn read(&self, queue: &Queue) -> Result<image::Bitmap> {
        queue.shared.check(&self.texture.inner.owner);
        let size = self.texture.inner.size;
        let bytes = queue.shared.native.read_texture(
            &self.texture.inner.native,
            size.width,
            size.height,
        )?;
        image::Bitmap::new(size.width, size.height, bytes).map_err(|error| Error(error.to_string()))
    }
}

impl Texture {
    pub fn create_view(&self, desc: &TextureViewDescriptor) -> TextureView {
        let dimension = desc
            .dimension
            .unwrap_or(if self.inner.size.depth_or_array_layers > 1 {
                TextureViewDimension::D2Array
            } else {
                TextureViewDimension::D2
            });
        require(
            matches!(dimension, TextureViewDimension::D2Array)
                == (self.inner.size.depth_or_array_layers > 1),
            "Texture view dimension does not match its layer count",
        );
        TextureView {
            texture: self.clone(),
            dimension,
        }
    }
}

#[derive(Clone)]
pub struct Sampler {
    pub(crate) native: Rc<platform::Sampler>,
    pub(crate) owner: Weak<Shared>,
}
