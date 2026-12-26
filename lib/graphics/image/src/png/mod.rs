/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use crc::{CRC_32_ISO_HDLC, Crc};

use crate::{DecodeError, Reader, Result};

mod decode;
mod encode;

pub(super) use decode::decode;
pub(super) use encode::{encode, encode_animation};

fn chunk<'a>(r: &mut Reader<'a>) -> Result<(&'a [u8], &'a [u8])> {
    let len = r.be32()? as usize;
    if len > 0x7fff_ffff {
        return Err(DecodeError::InvalidData);
    }
    let kind = r.take(4)?;
    if !kind.iter().all(u8::is_ascii_alphabetic) || kind[2] & 32 != 0 {
        return Err(DecodeError::InvalidData);
    }
    let bytes = r.take(len)?;
    let expected = r.be32()?;
    if chunk_crc(kind, bytes) != expected {
        return Err(DecodeError::InvalidData);
    }
    Ok((kind, bytes))
}

static CRC32: Crc<u32> = Crc::<u32>::new(&CRC_32_ISO_HDLC);

fn chunk_crc(kind: &[u8], data: &[u8]) -> u32 {
    let mut digest = CRC32.digest();
    digest.update(kind);
    digest.update(data);
    digest.finalize()
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a16, b16, c16) = (i16::from(a), i16::from(b), i16::from(c));
    let pa = (b16 - c16).abs();
    let pb = (a16 - c16).abs();
    let pc = (a16 + b16 - 2 * c16).abs();
    // Selects rather than branches; ties prefer a, then b, as the specification requires.
    let (predictor, best) = if pb < pa { (b, pb) } else { (a, pa) };
    if pc < best { c } else { predictor }
}

// MARK: Tests
#[cfg(test)]
mod tests;
