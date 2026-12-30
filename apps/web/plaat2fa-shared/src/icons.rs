/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use base64::prelude::*;

/// Biggest icon image in bytes
pub const MAX_ICON_SIZE: usize = 128 * 1024;

/// Image types an icon can have
pub const ICON_MIME_TYPES: [&str; 2] = ["image/png", "image/jpeg"];

/// Check if a value is a PNG or JPEG image data URL of at most [`MAX_ICON_SIZE`] bytes
pub fn is_icon_data_url(value: &str) -> bool {
    value
        .strip_prefix("data:")
        .and_then(|value| value.split_once(";base64,"))
        .is_some_and(|(mime, data)| {
            ICON_MIME_TYPES.contains(&mime)
                && data.len() <= MAX_ICON_SIZE.div_ceil(3) * 4
                && BASE64_STANDARD
                    .decode(data)
                    .is_ok_and(|bytes| bytes.len() <= MAX_ICON_SIZE)
        })
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_icon_data_url() {
        assert!(is_icon_data_url("data:image/png;base64,iVBORw0KGgo="));
        assert!(is_icon_data_url("data:image/jpeg;base64,/9j/4AAQ"));
        assert!(!is_icon_data_url("data:image/svg+xml;base64,PHN2Zy8+"));
        assert!(!is_icon_data_url("data:image/gif;base64,R0lGODlh"));
        assert!(!is_icon_data_url("data:image/png;base64,not base64!"));
        assert!(!is_icon_data_url("https://example.com/icon.png"));

        let max = BASE64_STANDARD.encode(vec![0; MAX_ICON_SIZE]);
        assert!(is_icon_data_url(&format!("data:image/png;base64,{max}")));
        let too_big = BASE64_STANDARD.encode(vec![0; MAX_ICON_SIZE + 1]);
        assert!(!is_icon_data_url(&format!(
            "data:image/png;base64,{too_big}"
        )));
    }
}
