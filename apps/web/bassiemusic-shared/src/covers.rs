/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The cover images in the data folder.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Result;
use image::Format;
use sha2::Sha256;
use uuid::Uuid;

use crate::thumbnail::thumbnail;

/// Larger images are not used
pub(crate) const MAX_FILE_SIZE: usize = 20 * 1024 * 1024;
const MAX_PIXELS: u64 = 25_000_000;

/// The widths and heights of thumbnails
pub const THUMBNAIL_SIZES: [u32; 2] = [512, 128];

/// The covers by the hash of their image, with thumbnails that are made when they are needed
pub struct Covers {
    folder: PathBuf,
    // A cover always uses the same lock, so its thumbnails are made once and few at the same time
    locks: [Mutex<()>; 4],
}

impl Covers {
    /// Use the covers in a folder, which is created when it is needed
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
            locks: Default::default(),
        }
    }

    /// Keep an image and return its id, or none when it is not a JPEG, PNG or WebP image that can
    /// be used as cover
    pub fn store(&self, image: &[u8]) -> Result<Option<String>> {
        if image.len() > MAX_FILE_SIZE
            || !dimensions(image).is_some_and(|(width, height)| {
                width > 0 && height > 0 && u64::from(width) * u64::from(height) <= MAX_PIXELS
            })
        {
            return Ok(None);
        }
        let id = Sha256::digest(image)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let path = self.path(&id);
        if !fs::metadata(&path).is_ok_and(|metadata| metadata.len() == image.len() as u64) {
            write(&path, image)?;
        }
        Ok(Some(id))
    }

    /// Open the original image or a thumbnail with its MIME type, none when it does not exist
    pub fn open(&self, id: &str, size: Option<u32>) -> Result<Option<(File, &'static str)>> {
        let is_id = id.len() == 64
            && id
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        if !is_id {
            return Ok(None);
        }
        if let Some(size) = size {
            let path = self.thumbnail_path(id, size);
            if let Some(file) = open(&path)? {
                return Ok(Some((file, "image/jpeg")));
            }
            match self.make_thumbnails(id) {
                Ok(()) => return Ok(open(&path)?.map(|file| (file, "image/jpeg"))),
                // Browsers may still be able to show it
                Err(error) => log::warn!("Can't make thumbnail of cover {id}: {error}"),
            }
        }
        let path = self.path(id);
        let Some(file) = open(&path)? else {
            return Ok(None);
        };
        let mut signature = [0; 12];
        File::open(&path)?.read_exact(&mut signature)?;
        let mime = match Format::from_signature(&signature) {
            Some(Format::Png) => "image/png",
            Some(Format::WebP) => "image/webp",
            _ => "image/jpeg",
        };
        Ok(Some((file, mime)))
    }

    /// Delete all the covers that are not used
    pub fn prune(&self, used: &HashSet<String>) -> Result<()> {
        let folders = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            folders => folders?,
        };
        for folder in folders {
            let folder = folder?.path();
            // The system can also have files here, like .DS_Store
            if !folder.is_dir() {
                continue;
            }
            for file in fs::read_dir(folder)? {
                let file = file?;
                let name = file.file_name();
                let id = name.to_string_lossy();
                let id = id.split(['-', '.']).next().unwrap_or_default();
                if !used.contains(id) {
                    fs::remove_file(file.path())?;
                }
            }
        }
        Ok(())
    }

    fn path(&self, id: &str) -> PathBuf {
        self.folder.join(&id[..2]).join(id)
    }

    fn thumbnail_path(&self, id: &str, size: u32) -> PathBuf {
        self.path(id).with_file_name(format!("{id}-{size}.jpg"))
    }

    fn make_thumbnails(&self, id: &str) -> Result<()> {
        let lock = usize::from(id.as_bytes()[0]) % self.locks.len();
        let _lock = self.locks[lock].lock();
        if THUMBNAIL_SIZES
            .iter()
            .all(|size| self.thumbnail_path(id, *size).exists())
        {
            return Ok(());
        }
        let bytes = match fs::read(self.path(id)) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            bytes => bytes?,
        };
        let mut bitmap = image::decode(&bytes)?
            .into_frames()
            .swap_remove(0)
            .into_bitmap();
        for size in THUMBNAIL_SIZES {
            bitmap = thumbnail(&bitmap, size)?;
            write(
                &self.thumbnail_path(id, size),
                &image::encode(&bitmap, Format::Jpeg)?,
            )?;
        }
        Ok(())
    }
}

fn open(path: &Path) -> Result<Option<File>> {
    match File::open(path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Write a file that other threads can already be reading
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let part = path.with_extension(format!("{}.part", Uuid::now_v7()));
    fs::write(&part, bytes)?;
    fs::rename(part, path)?;
    Ok(())
}

// MARK: Dimensions
/// The width and height in the header of a JPEG, PNG or WebP image, to not decode images that are
/// too large. Animations and other images are none.
fn dimensions(image: &[u8]) -> Option<(u32, u32)> {
    match Format::from_signature(image)? {
        Format::Jpeg => jpeg_dimensions(image),
        Format::Png => png_dimensions(image),
        Format::WebP => webp_dimensions(image),
        // Other crates in the workspace can enable more formats
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

fn u16_be(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..)?.first_chunk()?;
    Some(u16::from_be_bytes(*bytes).into())
}

fn u32_be(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..)?.first_chunk()?;
    Some(u32::from_be_bytes(*bytes))
}

fn u32_le(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..)?.first_chunk()?;
    Some(u32::from_le_bytes(*bytes))
}

fn jpeg_dimensions(image: &[u8]) -> Option<(u32, u32)> {
    let mut offset = 2;
    loop {
        if *image.get(offset)? != 0xff {
            return None;
        }
        match *image.get(offset + 1)? {
            // Padding
            0xff => offset += 1,
            // Markers without data
            0x01 | 0xd0..=0xd8 => offset += 2,
            // Start of frame
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                return Some((u16_be(image, offset + 7)?, u16_be(image, offset + 5)?));
            }
            // Start of scan or end of image
            0xd9 | 0xda => return None,
            _ => offset += 2 + u16_be(image, offset + 2)? as usize,
        }
    }
}

fn png_dimensions(image: &[u8]) -> Option<(u32, u32)> {
    let size = (u32_be(image, 16)?, u32_be(image, 20)?);
    let mut offset = 8_usize;
    loop {
        match image.get(offset + 4..offset + 8)? {
            b"IDAT" => return Some(size),
            b"acTL" => return None,
            _ => offset = offset.checked_add(u32_be(image, offset)? as usize + 12)?,
        }
    }
}

fn webp_dimensions(image: &[u8]) -> Option<(u32, u32)> {
    match image.get(12..16)? {
        b"VP8X" => {
            let is_animated = image.get(20)? & 2 != 0;
            let width = u32_le(image, 24)? & 0xff_ffff;
            let height = u32_le(image, 26)? >> 8;
            (!is_animated).then_some((width + 1, height + 1))
        }
        b"VP8L" => {
            let bits = u32_le(image, 21)?;
            Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
        }
        b"VP8 " => {
            let bits = u32_le(image, 26)?;
            Some((bits & 0x3fff, bits >> 16 & 0x3fff))
        }
        _ => None,
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    fn image(format: Format, width: u32, height: u32, alpha: u8) -> Vec<u8> {
        let pixels = [200, 40, 40, alpha].repeat((width * height) as usize);
        let bitmap = image::Bitmap::new(width, height, pixels).unwrap();
        image::encode(&bitmap, format).unwrap()
    }

    fn read((mut file, mime): (File, &'static str)) -> (Vec<u8>, &'static str) {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        (bytes, mime)
    }

    #[test]
    fn test_store_and_open() {
        let folder = tempfile::tempdir().unwrap();
        let covers = Covers::new(folder.path().join("covers"));
        let png = image(Format::Png, 60, 40, 128);
        let id = covers.store(&png).unwrap().unwrap();
        assert_eq!(covers.store(&png).unwrap().unwrap(), id);
        assert_eq!(
            read(covers.open(&id, None).unwrap().unwrap()),
            (png, "image/png")
        );
        for size in THUMBNAIL_SIZES {
            let (thumbnail, mime) = read(covers.open(&id, Some(size)).unwrap().unwrap());
            assert_eq!(mime, "image/jpeg");
            assert_eq!(dimensions(&thumbnail), Some((size, size)));
        }

        for unknown in ["../../secret", &"0".repeat(64), &id.to_uppercase()] {
            assert!(covers.open(unknown, None).unwrap().is_none());
            assert!(covers.open(unknown, Some(128)).unwrap().is_none());
        }

        fs::write(covers.folder.join(".DS_Store"), "").unwrap();
        covers.prune(&HashSet::from([id.clone()])).unwrap();
        assert!(covers.open(&id, None).unwrap().is_some());
        covers.prune(&HashSet::new()).unwrap();
        assert!(covers.open(&id, None).unwrap().is_none());
    }

    #[test]
    fn test_store_rejects_unusable_images() {
        let folder = tempfile::tempdir().unwrap();
        let covers = Covers::new(folder.path());
        let mut huge = image(Format::Png, 1, 1, 255);
        huge[16..20].copy_from_slice(&100_000_u32.to_be_bytes());
        huge[20..24].copy_from_slice(&100_000_u32.to_be_bytes());
        for bytes in [
            b"not an image".as_slice(),
            &[],
            b"\xff\xd8\xff",
            b"RIFF\0\0\0\0WEBPVP8X",
            b"GIF89a\x04\0\x04\0\0\0\0",
            &huge,
        ] {
            assert!(covers.store(bytes).unwrap().is_none());
        }
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn test_broken_image_has_no_thumbnail() {
        let folder = tempfile::tempdir().unwrap();
        let covers = Covers::new(folder.path());
        let mut broken = image(Format::Png, 60, 40, 255);
        let len = broken.len();
        broken[len - 24..len - 12].fill(0);
        let id = covers.store(&broken).unwrap().unwrap();
        // The original is served instead
        assert_eq!(
            read(covers.open(&id, Some(128)).unwrap().unwrap()),
            (broken, "image/png")
        );
    }

    #[test]
    fn test_dimensions() {
        assert_eq!(
            dimensions(&image(Format::Jpeg, 30, 20, 255)),
            Some((30, 20))
        );
        assert_eq!(dimensions(&image(Format::Png, 30, 20, 255)), Some((30, 20)));
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0\x1d\0\0\x13\0\0".to_vec();
        assert_eq!(dimensions(&webp), Some((30, 20)));
        webp[20] = 2;
        assert_eq!(dimensions(&webp), None);
    }
}
