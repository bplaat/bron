/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Windows UTF-16 string pointers, literals and native path conversion.
//!
//! Implements the borrowed `PCWSTR` subset of windows-strings. The
//! `wide_literal!` and `wide` extensions serve Bron's raw Win32 bindings.
//! Without the `alloc` feature, which `std` enables, the crate needs only core.

#![cfg_attr(not(any(test, feature = "std")), no_std)]
#![allow(unsafe_code)]

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "alloc")]
use alloc::string::{FromUtf16Error, String};
use core::{fmt, ptr, slice};

/// A pointer to a null-terminated UTF-16 string.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PCWSTR(pub *const u16);

#[allow(
    clippy::missing_const_for_fn,
    reason = "Matches the upstream method qualifiers"
)]
impl PCWSTR {
    /// Wraps a raw UTF-16 pointer.
    pub const fn from_raw(pointer: *const u16) -> Self {
        Self(pointer)
    }

    /// Returns the underlying pointer.
    pub const fn as_ptr(&self) -> *const u16 {
        self.0
    }

    /// Constructs a null pointer.
    pub const fn null() -> Self {
        Self(ptr::null())
    }

    /// Returns whether the pointer is null.
    pub fn is_null(&self) -> bool {
        self.0.is_null()
    }

    /// Counts the UTF-16 units before the terminator.
    ///
    /// # Safety
    ///
    /// The pointer must be readable through the first terminator.
    pub unsafe fn len(&self) -> usize {
        let mut length = 0;
        // SAFETY: The caller guarantees readable units through the terminator.
        while unsafe { self.0.add(length).read() } != 0 {
            length += 1;
        }
        length
    }

    /// Checks whether the first unit is the terminator.
    ///
    /// # Safety
    ///
    /// The pointer must be readable through the first terminator.
    pub unsafe fn is_empty(&self) -> bool {
        // SAFETY: The caller guarantees at least one readable unit.
        unsafe { self.0.read() == 0 }
    }

    /// Borrows the units before the terminator.
    ///
    /// # Safety
    ///
    /// The buffer must stay readable and immutable through the first terminator for the borrow.
    pub unsafe fn as_wide(&self) -> &[u16] {
        // SAFETY: The caller guarantees the length scan and returned borrow are valid.
        unsafe { slice::from_raw_parts(self.0, self.len()) }
    }

    #[cfg(feature = "alloc")]
    /// Decodes the string as UTF-16.
    ///
    /// # Safety
    ///
    /// The buffer must be readable through the first terminator.
    pub unsafe fn to_string(&self) -> Result<String, FromUtf16Error> {
        // SAFETY: The pointer remains readable for decoding.
        String::from_utf16(unsafe { self.as_wide() })
    }

    /// Displays the string with replacement characters for invalid UTF-16.
    ///
    /// # Safety
    ///
    /// The buffer must remain readable and immutable through the terminator for the borrow.
    pub unsafe fn display(&self) -> impl fmt::Display + '_ {
        struct WideDisplay<'a>(&'a [u16]);
        impl fmt::Display for WideDisplay<'_> {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                use fmt::Write;
                for character in char::decode_utf16(self.0.iter().copied()) {
                    formatter.write_char(character.unwrap_or(char::REPLACEMENT_CHARACTER))?;
                }
                Ok(())
            }
        }
        // SAFETY: The caller guarantees the buffer for the returned borrow.
        WideDisplay(unsafe { self.as_wide() })
    }
}

impl Default for PCWSTR {
    fn default() -> Self {
        Self::null()
    }
}

impl AsRef<Self> for PCWSTR {
    fn as_ref(&self) -> &Self {
        self
    }
}

/// A null-terminated UTF-16 literal as a Windows string pointer.
#[macro_export]
macro_rules! w {
    ($text:literal) => {
        $crate::PCWSTR::from_raw($crate::wide_literal!(@encode $text, true).as_ptr())
    };
}

/// A null-terminated UTF-16 literal as a slice for hand-written bindings.
#[macro_export]
macro_rules! wide_literal {
    ($text:expr) => {
        $crate::wide_literal!(@encode $text, false)
    };
    (@encode $text:expr, $allow_nul:literal) => {{
        const TEXT: &str = $text;
        const LEN: usize = {
            let bytes = TEXT.as_bytes();
            let mut len = 1;
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] & 0xc0 != 0x80 {
                    len += if bytes[i] >= 0xf0 { 2 } else { 1 };
                }
                i += 1;
            }
            len
        };
        const WIDE: &[u16] = &{
            let bytes = TEXT.as_bytes();
            let mut result = [0; LEN];
            let mut i = 0;
            let mut j = 0;
            while i < bytes.len() {
                let first = bytes[i];
                let (mut code, extra) = match first {
                    0..=0x7f => (first as u32, 0),
                    0xc0..=0xdf => ((first & 0x1f) as u32, 1),
                    0xe0..=0xef => ((first & 0x0f) as u32, 2),
                    _ => ((first & 0x07) as u32, 3),
                };
                let end = i + extra + 1;
                i += 1;
                while i < end {
                    code = (code << 6) | (bytes[i] & 0x3f) as u32;
                    i += 1;
                }
                assert!($allow_nul || code != 0, "wide string literal contains a null character");
                if code > 0xffff {
                    code -= 0x10000;
                    result[j] = 0xd800 | (code >> 10) as u16;
                    j += 1;
                    result[j] = 0xdc00 | (code & 0x3ff) as u16;
                } else {
                    result[j] = code as u16;
                }
                j += 1;
            }
            result
        };
        WIDE
    }};
}

/// Encode a native Windows string or path as null-terminated UTF-16.
#[cfg(all(windows, feature = "std"))]
pub fn wide(text: &(impl AsRef<std::ffi::OsStr> + ?Sized)) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;

    text.as_ref().encode_wide().chain([0]).collect()
}

// MARK: Tests
#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use super::*;

    #[test]
    fn encodes_unicode_and_the_terminator_at_compile_time() {
        const WIDE: &[u16] = wide_literal!("A\u{e9}\u{1f642}");
        const POINTER: PCWSTR = w!("A\u{e9}\u{1f642}");
        assert_eq!(WIDE, [0x41, 0xe9, 0xd83d, 0xde42, 0]);
        // SAFETY: w! points to a static UTF-16 literal containing these five units.
        let units = unsafe { slice::from_raw_parts(POINTER.as_ptr(), WIDE.len()) };
        assert_eq!(units, WIDE);
    }

    #[test]
    fn upstream_literal_preserves_units_after_an_interior_nul() {
        const VALUE: PCWSTR = w!("a\0b");
        // SAFETY: w! stores all input units and the final terminator in static storage.
        let units = unsafe { slice::from_raw_parts(VALUE.as_ptr(), 4) };
        assert_eq!(units, [b'a' as u16, 0, b'b' as u16, 0]);
        // SAFETY: The pointer refers to a terminated static literal.
        assert_eq!(unsafe { VALUE.to_string() }.expect("UTF-16 string"), "a");
    }
}
