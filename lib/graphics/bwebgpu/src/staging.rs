/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Mapped upload memory, written when the caller writes and copied at the next submit.

use std::ptr;

use crate::{Buffer, Extent3d, Origin3d, Result, TexelRows, Texture};

/// Chunks up to this size are kept for later submissions, larger ones are freed after use.
const CHUNK_SIZE: usize = 4 << 20;
const IDLE_CHUNKS: usize = 4;

/// Upload memory that stays mapped while it exists.
pub(crate) trait Chunk {
    fn size(&self) -> usize;
    fn memory(&self) -> *mut u8;
}

pub(crate) enum Target {
    Buffer {
        buffer: Buffer,
        offset: u64,
        size: u64,
    },
    Texture {
        texture: Texture,
        mip: u32,
        origin: Origin3d,
        size: Extent3d,
    },
}

/// A copy from a chunk of the same submission into a resource, which it keeps alive.
pub(crate) struct Upload {
    pub(crate) target: Target,
    pub(crate) chunk: usize,
    pub(crate) offset: u64,
}

pub(crate) struct Staging<C> {
    uploads: Vec<Upload>,
    chunks: Vec<C>,
    used: usize,
    idle: Vec<C>,
    // The emptied lists of a completed submission, reused by the next one.
    spare: Option<(Vec<Upload>, Vec<C>)>,
}

impl<C: Chunk> Staging<C> {
    pub(crate) const fn new() -> Self {
        Self {
            uploads: Vec::new(),
            chunks: Vec::new(),
            used: 0,
            idle: Vec::new(),
            spare: None,
        }
    }

    fn reserve(
        &mut self,
        size: usize,
        alignment: usize,
        create: impl FnOnce(usize) -> Result<C>,
    ) -> Result<(usize, *mut u8)> {
        if let Some(chunk) = self.chunks.last() {
            let offset = self.used.next_multiple_of(alignment);
            if offset + size <= chunk.size() {
                self.used = offset + size;
                return Ok((offset, unsafe { chunk.memory().add(offset) }));
            }
        }
        let chunk = match self.idle.iter().position(|chunk| chunk.size() >= size) {
            Some(index) => self.idle.swap_remove(index),
            None => create(size.max(CHUNK_SIZE))?,
        };
        let memory = chunk.memory();
        self.chunks.push(chunk);
        self.used = size;
        Ok((0, memory))
    }

    pub(crate) fn write_buffer(
        &mut self,
        buffer: &Buffer,
        offset: u64,
        data: &[u8],
        create: impl FnOnce(usize) -> Result<C>,
    ) -> Result<()> {
        let (at, memory) = self.reserve(data.len(), 4, create)?;
        unsafe { ptr::copy_nonoverlapping(data.as_ptr(), memory, data.len()) };
        self.uploads.push(Upload {
            target: Target::Buffer {
                buffer: buffer.clone(),
                offset,
                size: data.len() as u64,
            },
            chunk: self.chunks.len() - 1,
            offset: at as u64,
        });
        Ok(())
    }

    /// Stages rows with `pitch` bytes per row and `image` bytes per layer.
    pub(crate) fn write_texture(
        &mut self,
        texture: &Texture,
        mip: u32,
        origin: Origin3d,
        rows: &TexelRows<'_>,
        (pitch, image, alignment): (usize, usize, usize),
        create: impl FnOnce(usize) -> Result<C>,
    ) -> Result<()> {
        let size = image * rows.size.depth_or_array_layers as usize;
        let (at, memory) = self.reserve(size, alignment, create)?;
        rows.copy_to(
            unsafe { std::slice::from_raw_parts_mut(memory, size) },
            pitch,
            image,
        );
        self.uploads.push(Upload {
            target: Target::Texture {
                texture: texture.clone(),
                mip,
                origin,
                size: rows.size,
            },
            chunk: self.chunks.len() - 1,
            offset: at as u64,
        });
        Ok(())
    }

    /// Takes the uploads of the next submission and the chunks they read from.
    pub(crate) fn take(&mut self) -> (Vec<Upload>, Vec<C>) {
        self.used = 0;
        let (uploads, chunks) = self.spare.take().unwrap_or_default();
        (
            std::mem::replace(&mut self.uploads, uploads),
            std::mem::replace(&mut self.chunks, chunks),
        )
    }

    /// Returns the uploads and chunks of a completed submission.
    pub(crate) fn recycle(&mut self, mut uploads: Vec<Upload>, mut chunks: Vec<C>) {
        uploads.clear();
        for chunk in chunks.drain(..) {
            if chunk.size() <= CHUNK_SIZE && self.idle.len() < IDLE_CHUNKS {
                self.idle.push(chunk);
            }
        }
        // A frame waited twice returns empty lists the second time.
        self.spare.get_or_insert((uploads, chunks));
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    struct Memory(Vec<u8>);

    impl Chunk for Memory {
        fn size(&self) -> usize {
            self.0.len()
        }
        fn memory(&self) -> *mut u8 {
            self.0.as_ptr().cast_mut()
        }
    }

    fn create(size: usize) -> Result<Memory> {
        Ok(Memory(vec![0; size]))
    }

    #[test]
    fn chunks_are_shared_aligned_and_recycled() {
        let mut staging = Staging::<Memory>::new();
        let (first, _) = staging.reserve(3, 4, create).unwrap();
        let (second, _) = staging.reserve(4, 4, create).unwrap();
        assert_eq!((first, second), (0, 4));
        assert_eq!(staging.chunks.len(), 1);
        staging.reserve(CHUNK_SIZE, 4, create).unwrap();
        assert_eq!(staging.chunks.len(), 2);
        let large = CHUNK_SIZE + 1;
        staging.reserve(large, 4, create).unwrap();
        let (uploads, chunks) = staging.take();
        assert!(uploads.is_empty());
        assert_eq!(chunks.len(), 3);
        staging.recycle(uploads, chunks);
        // Chunks above the default size are freed instead of kept.
        assert_eq!(staging.idle.len(), 2);
        staging.reserve(8, 4, create).unwrap();
        assert_eq!((staging.idle.len(), staging.chunks.len()), (1, 1));
        // The next submission reuses the lists of the completed one.
        let capacity = staging.spare.as_ref().unwrap().1.capacity();
        staging.take();
        assert_eq!(staging.chunks.capacity(), capacity);
    }
}
