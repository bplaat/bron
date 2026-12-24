/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::io::{Read, Seek, SeekFrom};

use crate::Error;

const WINDOW_SIZE: usize = 8 * 1024;
const SEARCH_CHUNK_SIZE: u64 = 64 * 1024;
const MAX_SEARCH_CHUNKS: usize = 16;

/// Random access reader that buffers small reads
pub(crate) struct Source<R> {
    reader: R,
    len: u64,
    window: Vec<u8>,
    window_start: u64,
}

impl<R: Read + Seek> Source<R> {
    pub(crate) fn new(mut reader: R) -> Result<Self, Error> {
        let len = reader.seek(SeekFrom::End(0))?;
        Ok(Self {
            reader,
            len,
            window: Vec::new(),
            window_start: 0,
        })
    }

    pub(crate) const fn len(&self) -> u64 {
        self.len
    }

    /// Fill the buffer with the bytes at an offset.
    pub(crate) fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), Error> {
        if offset
            .checked_add(buffer.len() as u64)
            .is_none_or(|end| end > self.len)
        {
            return Err(Error::Invalid("data ends too early"));
        }
        if buffer.len() > WINDOW_SIZE {
            self.reader.seek(SeekFrom::Start(offset))?;
            return Ok(self.reader.read_exact(buffer)?);
        }
        if self.window_slice(offset, buffer.len()).is_none() {
            let size = (self.len - offset).min(WINDOW_SIZE as u64) as usize;
            self.window.clear();
            self.reader.seek(SeekFrom::Start(offset))?;
            self.window.resize(size, 0);
            self.reader.read_exact(&mut self.window)?;
            self.window_start = offset;
        }
        if let Some(bytes) = self.window_slice(offset, buffer.len()) {
            buffer.copy_from_slice(bytes);
        }
        Ok(())
    }

    fn window_slice(&self, offset: u64, len: usize) -> Option<&[u8]> {
        let start = usize::try_from(offset.checked_sub(self.window_start)?).ok()?;
        self.window.get(start..start.checked_add(len)?)
    }

    pub(crate) fn array<const N: usize>(&mut self, offset: u64) -> Result<[u8; N], Error> {
        let mut array = [0; N];
        self.read_at(offset, &mut array)?;
        Ok(array)
    }

    /// Read bytes after checking that the file really has them.
    pub(crate) fn bytes(&mut self, offset: u64, len: u64) -> Result<Vec<u8>, Error> {
        if len > self.len.saturating_sub(offset) {
            return Err(Error::Invalid("data ends too early"));
        }
        let mut bytes = vec![0; len as usize];
        self.read_at(offset, &mut bytes)?;
        Ok(bytes)
    }

    /// Search backwards through the last megabyte of a range, with each offset and the bytes there.
    pub(crate) fn find_last<T>(
        &mut self,
        start: u64,
        end: u64,
        size: usize,
        mut check: impl FnMut(&mut Self, u64, &[u8]) -> Result<Option<T>, Error>,
    ) -> Result<Option<T>, Error> {
        let mut chunk_end = end;
        for _ in 0..MAX_SEARCH_CHUNKS {
            if chunk_end <= start {
                break;
            }
            let chunk_start = chunk_end.saturating_sub(SEARCH_CHUNK_SIZE).max(start);
            // Overlap for matches that cross the end of the chunk
            let overlap_end = (chunk_end + size as u64 - 1).min(end);
            let chunk = self.bytes(chunk_start, overlap_end - chunk_start)?;
            for (index, bytes) in chunk.windows(size).enumerate().rev() {
                if let Some(value) = check(self, chunk_start + index as u64, bytes)? {
                    return Ok(Some(value));
                }
            }
            chunk_end = chunk_start;
        }
        Ok(None)
    }
}
