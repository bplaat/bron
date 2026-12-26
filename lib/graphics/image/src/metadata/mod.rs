/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Metadata shared by image decoders: TIFF directories, EXIF orientation of pixels, and the
//! readable metadata of EXIF and TIFF tags, XMP packets and ICC profiles.

use alloc::vec::Vec;

use super::{Budget, Result};

pub(crate) const ORIENTATION: u16 = 0x112;
pub(crate) const EXIF_DIRECTORY: u16 = 0x8769;
#[cfg(feature = "jpeg")]
pub(crate) const COLOR_SPACE: u16 = 0xa001;
#[cfg(feature = "jpeg")]
pub(crate) const INTEROPERABILITY_DIRECTORY: u16 = 0xa005;

mod exif;
mod icc;
#[cfg(feature = "jpeg")]
mod jpeg;
mod xmp;

#[cfg(any(feature = "jpeg", feature = "png"))]
pub(crate) use exif::decimal;
pub(crate) use exif::list_exif;
#[cfg(feature = "jpeg")]
pub(crate) use exif::text;
pub(crate) use icc::list_icc;
#[cfg(feature = "jpeg")]
pub use jpeg::{copy_jpeg_exif, reorient_jpeg};
pub(crate) use xmp::list_xmp;

/// How stored pixels are turned to show them, as numbered by the EXIF orientation tag.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Orientation {
    /// Shown as stored.
    #[default]
    Normal = 1,
    /// Mirrored left to right.
    FlipHorizontal = 2,
    /// Turned half around.
    Rotate180 = 3,
    /// Mirrored top to bottom.
    FlipVertical = 4,
    /// Mirrored along the diagonal from the top left.
    Transpose = 5,
    /// Turned a quarter clockwise.
    Rotate90 = 6,
    /// Mirrored along the diagonal from the top right.
    Transverse = 7,
    /// Turned a quarter counterclockwise.
    Rotate270 = 8,
}

const ORIENTATIONS: [Orientation; 8] = [
    Orientation::Normal,
    Orientation::FlipHorizontal,
    Orientation::Rotate180,
    Orientation::FlipVertical,
    Orientation::Transpose,
    Orientation::Rotate90,
    Orientation::Transverse,
    Orientation::Rotate270,
];

impl Orientation {
    /// The orientation of an EXIF tag value.
    pub const fn from_exif(value: u16) -> Option<Self> {
        if value >= 1 && value <= 8 {
            Some(ORIENTATIONS[value as usize - 1])
        } else {
            None
        }
    }

    /// The EXIF tag value.
    pub const fn exif(self) -> u16 {
        self as u16
    }

    // Where the orientation moves a pixel at a position from the middle, x right and y down.
    const fn matrix(self) -> [[i8; 2]; 2] {
        match self {
            Self::Normal => [[1, 0], [0, 1]],
            Self::FlipHorizontal => [[-1, 0], [0, 1]],
            Self::Rotate180 => [[-1, 0], [0, -1]],
            Self::FlipVertical => [[1, 0], [0, -1]],
            Self::Transpose => [[0, 1], [1, 0]],
            Self::Rotate90 => [[0, -1], [1, 0]],
            Self::Transverse => [[0, -1], [-1, 0]],
            Self::Rotate270 => [[0, 1], [-1, 0]],
        }
    }

    /// This orientation followed by another one.
    pub fn then(self, next: Self) -> Self {
        let (a, b) = (next.matrix(), self.matrix());
        let combined: [[i8; 2]; 2] = core::array::from_fn(|row| {
            core::array::from_fn(|column| a[row][0] * b[0][column] + a[row][1] * b[1][column])
        });
        ORIENTATIONS
            .into_iter()
            .find(|orientation| orientation.matrix() == combined)
            .unwrap_or_default()
    }
}

// A metadata segment of a JPEG file: its marker and contents.

// MARK: TIFF directories

pub(crate) const ASCII: u16 = 2;
pub(crate) const SHORT: u16 = 3;
#[cfg(feature = "jpeg")]
pub(crate) const LONG: u16 = 4;

/// TIFF structured data, like EXIF metadata or a TIFF file.
pub(crate) struct ExifData<'a> {
    data: &'a [u8],
    pub(crate) little: bool,
}

impl<'a> ExifData<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Option<Self> {
        let little = match data.get(..2)? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        let exif = Self { data, little };
        (exif.read(2, 2)? == 42).then_some(exif)
    }

    pub(crate) fn read(&self, at: usize, length: usize) -> Option<u32> {
        let bytes = self.data.get(at..at.checked_add(length)?)?;
        Some(bytes.iter().enumerate().fold(0, |value, (index, byte)| {
            let shift = if self.little {
                index
            } else {
                length - 1 - index
            } * 8;
            value | u32::from(*byte) << shift
        }))
    }

    /// The first image directory.
    pub(crate) fn first_directory(&self) -> Option<usize> {
        self.read(4, 4).map(|offset| offset as usize)
    }
}

// MARK: Orientation and number entries

impl ExifData<'_> {
    pub(crate) fn orientation(&self) -> Option<u16> {
        let directory = self.first_directory()?;
        let value = self.read(self.entry(directory, ORIENTATION, SHORT)?, 2)? as u16;
        Orientation::from_exif(value).map(Orientation::exif)
    }

    /// The value position of a single-value entry of a type in a directory.
    pub(crate) fn entry(&self, directory: usize, tag: u16, kind: u16) -> Option<usize> {
        (0..self.read(directory, 2)? as usize).find_map(|index| {
            let entry = directory.checked_add(2 + index * 12)?;
            (self.read(entry, 2)? == u32::from(tag)
                && self.read(entry + 2, 2)? == u32::from(kind)
                && (kind == ASCII || self.read(entry + 4, 4)? == 1))
                .then_some(entry + 8)
        })
    }

    // The value position and length of a number entry, a short or long.
    #[cfg(feature = "jpeg")]
    fn number(&self, directory: usize, tag: u16) -> Option<(usize, usize)> {
        self.entry(directory, tag, SHORT)
            .map(|at| (at, 2))
            .or_else(|| self.entry(directory, tag, LONG).map(|at| (at, 4)))
    }

    /// The value of a number entry, a short or long.
    #[cfg(feature = "jpeg")]
    pub(crate) fn get(&self, directory: usize, tag: u16) -> Option<u32> {
        let (at, length) = self.number(directory, tag)?;
        self.read(at, length)
    }
}

// MARK: Pixel orientation

pub(super) fn orient(
    width: u32,
    height: u32,
    mut pixels: Vec<u8>,
    orientation: u16,
    budget: &mut Budget,
) -> Result<(u32, u32, Vec<u8>)> {
    if orientation == 1 {
        return Ok((width, height, pixels));
    }
    if (2..=4).contains(&orientation) {
        let pixel_chunks = pixels.as_chunks_mut::<4>().0;
        let row_width = width as usize;
        let row_height = height as usize;
        match orientation {
            2 => {
                for row in pixel_chunks.chunks_exact_mut(row_width) {
                    row.reverse();
                }
            }
            3 => pixel_chunks.reverse(),
            4 => {
                for y in 0..row_height / 2 {
                    let (top, bottom) = pixel_chunks.split_at_mut((row_height - 1 - y) * row_width);
                    top[y * row_width..][..row_width].swap_with_slice(&mut bottom[..row_width]);
                }
            }
            _ => unreachable!(),
        }
        return Ok((width, height, pixels));
    }
    // Each output row is a source column, read top to bottom or bottom to top.
    let mut output = budget.zeroed(pixels.len())?;
    let source = pixels.as_chunks::<4>().0;
    let rows = output
        .as_chunks_mut::<4>()
        .0
        .chunks_exact_mut(height as usize);
    for (y, row) in rows.enumerate() {
        let x = match orientation {
            5 | 6 => y,
            7 | 8 => width as usize - 1 - y,
            _ => unreachable!("orientation was checked"),
        };
        let column = source[x..].iter().step_by(width as usize);
        if matches!(orientation, 5 | 8) {
            for (pixel, source) in row.iter_mut().zip(column) {
                *pixel = *source;
            }
        } else {
            for (pixel, source) in row.iter_mut().rev().zip(column) {
                *pixel = *source;
            }
        }
    }
    Ok((height, width, output))
}

// MARK: Tests
#[cfg(all(test, feature = "jpeg"))]
mod tests;
