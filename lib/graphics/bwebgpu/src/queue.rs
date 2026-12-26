/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The queue that uploads data and submits command buffers.

use std::rc::Rc;

use crate::*;

pub struct Queue {
    pub(crate) shared: Rc<Shared>,
}

impl Queue {
    pub fn write_buffer(&self, buffer: &Buffer, offset: u64, data: &[u8]) {
        self.shared.check(&buffer.inner.owner);
        require(
            buffer.inner.usage.contains(BufferUsages::COPY_DST) && !buffer.inner.mapped.get(),
            "Buffer cannot be written",
        );
        require(
            offset.is_multiple_of(4) && data.len().is_multiple_of(4),
            "Buffer writes require four-byte alignment",
        );
        require(
            offset <= buffer.inner.size && data.len() as u64 <= buffer.inner.size - offset,
            "Buffer write out of bounds",
        );
        if !data.is_empty() {
            self.shared
                .native
                .write_buffer(buffer, offset, data)
                .expect("Write buffer");
        }
    }

    pub fn write_texture(
        &self,
        dest: TexelCopyTextureInfo<'_>,
        data: &[u8],
        layout: TexelCopyBufferLayout,
        size: Extent3d,
    ) {
        self.shared.check(&dest.texture.inner.owner);
        let texture = &dest.texture.inner;
        require(
            texture.usage.contains(TextureUsages::COPY_DST)
                && texture.format != TextureFormat::Depth32Float,
            "Texture cannot be written",
        );
        require(dest.mip_level < texture.mips, "Mip level out of bounds");
        require(
            size.width > 0 && size.height > 0 && size.depth_or_array_layers > 0,
            "Empty texture write",
        );
        require(
            u64::from(dest.origin.x) + u64::from(size.width)
                <= u64::from((texture.size.width >> dest.mip_level).max(1))
                && u64::from(dest.origin.y) + u64::from(size.height)
                    <= u64::from((texture.size.height >> dest.mip_level).max(1))
                && u64::from(dest.origin.z) + u64::from(size.depth_or_array_layers)
                    <= u64::from(texture.size.depth_or_array_layers),
            "Texture write out of bounds",
        );
        self.shared
            .native
            .write_texture(
                dest.texture,
                dest.mip_level,
                dest.origin,
                &TexelRows::new(data, &layout, size),
            )
            .expect("Write texture");
    }

    pub fn submit(&self, commands: impl IntoIterator<Item = CommandBuffer>) {
        let mut passes = Vec::new();
        for command in commands {
            self.shared.check(&command.owner);
            // A single command buffer hands over its passes as they are.
            if passes.is_empty() {
                passes = command.passes;
            } else {
                passes.extend(command.passes);
            }
        }
        self.shared
            .native
            .submit(passes)
            .expect("Submit graphics commands");
    }
}

/// The RGBA8 rows of a texture write, read in place from caller memory.
pub(crate) struct TexelRows<'a> {
    /// From the first row of the first layer to the end of the last row.
    pub(crate) data: &'a [u8],
    pub(crate) row: usize,
    pub(crate) pitch: usize,
    pub(crate) rows_per_image: usize,
    pub(crate) size: Extent3d,
}

#[allow(dead_code)] // Each backend reads the rows in its own way.
impl<'a> TexelRows<'a> {
    pub(crate) fn new(data: &'a [u8], layout: &TexelCopyBufferLayout, size: Extent3d) -> Self {
        let row = usize::try_from(u64::from(size.width) * 4).expect("Texture row overflow");
        let pitch = layout.bytes_per_row.map_or(row, |n| n as usize);
        let rows_per_image = layout.rows_per_image.unwrap_or(size.height) as usize;
        require(
            pitch >= row && rows_per_image >= size.height as usize,
            "Invalid texture upload stride",
        );
        let start = usize::try_from(layout.offset).expect("Texture offset overflow");
        let end = (size.depth_or_array_layers as usize - 1)
            .checked_mul(rows_per_image)
            .and_then(|n| n.checked_add(size.height as usize - 1))
            .and_then(|n| n.checked_mul(pitch))
            .and_then(|n| n.checked_add(row))
            .and_then(|n| n.checked_add(start))
            .expect("Texture offset overflow");
        Self {
            data: data.get(start..end).expect("Texture upload data too short"),
            row,
            pitch,
            rows_per_image,
            size,
        }
    }

    /// The rows of a layer, from its first row on.
    pub(crate) fn layer(&self, layer: u32) -> &'a [u8] {
        &self.data[layer as usize * self.rows_per_image * self.pitch..]
    }

    /// Whether the rows follow each other without padding.
    pub(crate) const fn is_packed(&self) -> bool {
        self.pitch == self.row
            && (self.rows_per_image == self.size.height as usize
                || self.size.depth_or_array_layers == 1)
    }

    /// Copies the rows into `target` with `pitch` bytes per row and `image` bytes per layer.
    pub(crate) fn copy_to(&self, target: &mut [u8], pitch: usize, image: usize) {
        for layer in 0..self.size.depth_or_array_layers {
            let source = self.layer(layer);
            let target = &mut target[layer as usize * image..];
            for y in 0..self.size.height as usize {
                target[y * pitch..y * pitch + self.row]
                    .copy_from_slice(&source[y * self.pitch..y * self.pitch + self.row]);
            }
        }
    }
}
