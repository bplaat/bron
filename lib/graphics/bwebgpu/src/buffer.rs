/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Buffers and their mapped views.

use std::cell::{Cell, RefCell, RefMut};
use std::ops::{Bound, Range, RangeBounds};
use std::rc::{Rc, Weak};

use crate::*;

#[derive(Clone)]
pub struct Buffer {
    pub(crate) inner: Rc<BufferInner>,
}

pub(crate) struct BufferInner {
    pub(crate) native: platform::Buffer,
    pub(crate) owner: Weak<Shared>,
    pub(crate) size: u64,
    pub(crate) usage: BufferUsages,
    pub(crate) mapped: Cell<bool>,
    pub(crate) data: RefCell<Vec<u8>>,
}

pub struct BufferSlice<'a> {
    pub(crate) buffer: &'a Buffer,
    pub(crate) range: Range<u64>,
}

pub struct BufferViewMut<'a> {
    pub(crate) data: RefMut<'a, Vec<u8>>,
    pub(crate) range: Range<usize>,
}

impl BufferViewMut<'_> {
    pub fn slice(&mut self, range: Range<usize>) -> &mut [u8] {
        require(
            range.start <= range.end && range.end <= self.range.len(),
            "Mapped slice out of bounds",
        );
        &mut self.data[self.range.start + range.start..self.range.start + range.end]
    }
}

impl std::ops::Deref for BufferViewMut<'_> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.data[self.range.clone()]
    }
}

impl std::ops::DerefMut for BufferViewMut<'_> {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.data[self.range.clone()]
    }
}

pub(crate) fn bounds(range: impl RangeBounds<u64>, size: u64) -> Range<u64> {
    let start = match range.start_bound() {
        Bound::Included(&n) => n,
        Bound::Excluded(&n) => n.checked_add(1).expect("Range overflow"),
        Bound::Unbounded => 0,
    };
    let end = match range.end_bound() {
        Bound::Included(&n) => n.checked_add(1).expect("Range overflow"),
        Bound::Excluded(&n) => n,
        Bound::Unbounded => size,
    };
    require(start <= end && end <= size, "Buffer range out of bounds");
    start..end
}

impl Buffer {
    pub fn slice(&self, range: impl RangeBounds<u64>) -> BufferSlice<'_> {
        BufferSlice {
            buffer: self,
            range: bounds(range, self.inner.size),
        }
    }

    pub const fn as_entire_binding(&self) -> BindingResource<'_> {
        BindingResource::Buffer(BufferBinding { buffer: self })
    }

    pub fn unmap(&self) {
        let mut data = self
            .inner
            .data
            .try_borrow_mut()
            .expect("Mapped view is still alive");
        require(self.inner.mapped.replace(false), "Buffer is not mapped");
        let data = std::mem::take(&mut *data);
        if !data.is_empty() {
            let shared = self.inner.owner.upgrade().expect("Device has been dropped");
            shared
                .native
                .write_buffer(self, 0, &data)
                .expect("Write mapped buffer");
        }
    }
}

impl<'a> BufferSlice<'a> {
    pub fn get_mapped_range_mut(&self) -> Result<BufferViewMut<'a>> {
        if !self.buffer.inner.mapped.get() {
            return Err(Error("Buffer is not mapped".into()));
        }
        Ok(BufferViewMut {
            data: self
                .buffer
                .inner
                .data
                .try_borrow_mut()
                .map_err(|_| Error("Buffer already borrowed".into()))?,
            range: self.range.start as usize..self.range.end as usize,
        })
    }
}
