/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::io::{Read, Seek, SeekFrom, Write};

use crate::{
    CRC32, MAX_ARCHIVE_SIZE, MAX_TOTAL_UNCOMPRESSED_SIZE, MAX_UNCOMPRESSED_SIZE, ZipArchive,
    ZipError,
};

#[cfg(unix)]
mod directory {
    use std::fs::{self, File};
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    use jiff::Timestamp;
    use jiff::tz::TimeZone;

    use super::*;

    /// Writes a new ZIP containing the directory and its descendants to an empty writer.
    /// Preserves Unix modes, symlinks, and modification times within the ZIP timestamp range.
    pub fn write_directory(mut writer: impl Write, path: &Path) -> Result<(), ZipError> {
        let name = path
            .file_name()
            .ok_or(ZipError::InvalidZip("missing directory name"))?;
        if !fs::symlink_metadata(path)?.is_dir() {
            return Err(ZipError::InvalidZip("expected a directory"));
        }
        let mut archive = DirectoryArchive {
            writer: &mut writer,
            directory: Vec::new(),
            offset: 0,
            count: 0,
            total_size: 0,
            timezone: TimeZone::system(),
        };
        archive.add(path, Path::new(name))?;
        let directory_size = archive.directory.len() as u64;
        archive.writer.write_all(&archive.directory)?;
        write_end(
            archive.writer,
            archive.count,
            directory_size,
            archive.offset,
        )?;
        archive.writer.write_all(&[0; 2])?;
        archive.writer.flush()?;
        Ok(())
    }

    struct DirectoryArchive<'a, W> {
        writer: &'a mut W,
        directory: Vec<u8>,
        offset: u64,
        count: u16,
        total_size: usize,
        timezone: TimeZone,
    }

    impl<W: Write> DirectoryArchive<'_, W> {
        fn add(&mut self, path: &Path, relative_path: &Path) -> Result<(), ZipError> {
            let metadata = fs::symlink_metadata(path)?;
            let file_type = metadata.file_type();
            let name = relative_path
                .to_str()
                .ok_or(ZipError::InvalidZip("entry name is not UTF-8"))?;
            let directory_name;
            let (name, data) = if file_type.is_dir() {
                directory_name = format!("{name}/");
                (directory_name.as_str(), Vec::new())
            } else if file_type.is_symlink() {
                (
                    name,
                    fs::read_link(path)?.into_os_string().into_encoded_bytes(),
                )
            } else if file_type.is_file() {
                let mut data = Vec::new();
                File::open(path)?
                    .take(MAX_UNCOMPRESSED_SIZE as u64 + 1)
                    .read_to_end(&mut data)?;
                (name, data)
            } else {
                return Err(ZipError::InvalidZip("unsupported file type"));
            };
            let mut entry = Entry::new(name, &data, file_type.is_file())?;
            entry.mode = Some(metadata.mode());
            let mut extra = [0x55, 0x54, 5, 0, 1, 0, 0, 0, 0];
            if let Ok(seconds) = i32::try_from(metadata.mtime()) {
                extra[5..].copy_from_slice(&seconds.to_le_bytes());
                entry.extra = &extra;
            }
            if let Ok(timestamp) = Timestamp::from_second(metadata.mtime()) {
                let local = timestamp
                    .to_zoned_datetime(self.timezone.clone())
                    .datetime();
                let date = local.date();
                if (1980..=2107).contains(&date.year()) {
                    entry.dos_date = ((date.year() as u16 - 1980) << 9)
                        | ((date.month() as u16) << 5)
                        | date.day() as u16;
                    entry.dos_time = ((local.hour() as u16) << 11)
                        | ((local.minute() as u16) << 5)
                        | (local.second() as u16 / 2);
                }
            }

            if self.count == u16::MAX - 1 {
                return Err(ZipError::InvalidZip("too many entries"));
            }
            self.total_size += data.len();
            if self.total_size > MAX_TOTAL_UNCOMPRESSED_SIZE {
                return Err(ZipError::InvalidZip(
                    "total uncompressed archive size exceeds limit",
                ));
            }
            let next_offset = self.offset + entry.local_size();
            check_archive_size(
                next_offset,
                self.directory.len() as u64 + entry.central_size(),
                0,
            )?;
            entry.write_local(self.writer)?;
            entry.write_central(&mut self.directory, self.offset as u32)?;
            self.offset = next_offset;
            self.count += 1;
            drop(data);

            if file_type.is_dir() {
                for child in fs::read_dir(path)? {
                    let child = child?;
                    self.add(&child.path(), &relative_path.join(child.file_name()))?;
                }
            }
            Ok(())
        }
    }
}

#[cfg(unix)]
pub use directory::write_directory;

/// Appends a file to a single-disk, non-ZIP64 archive, preserving existing entries verbatim.
/// Returns an error if the name already exists. The reader must also support writing and seeking.
pub fn append_file<R: Read + Write + Seek>(
    reader: R,
    name: &str,
    data: &[u8],
) -> Result<(), ZipError> {
    append(reader, name, data, true)
}

/// Appends an uncompressed file like [`append_file`], for entries that are memory-mapped
/// in place, like Android native libraries.
pub fn append_stored_file<R: Read + Write + Seek>(
    reader: R,
    name: &str,
    data: &[u8],
) -> Result<(), ZipError> {
    append(reader, name, data, false)
}

fn append<R: Read + Write + Seek>(
    mut reader: R,
    name: &str,
    data: &[u8],
    compress: bool,
) -> Result<(), ZipError> {
    if name.ends_with('/') {
        return Err(ZipError::InvalidZip("invalid file name"));
    }
    let entry = Entry::new(name, data, compress)?;
    reader.rewind()?;
    let mut archive = ZipArchive::new(&mut reader)?;
    let count = u16::try_from(archive.len() + 1)
        .ok()
        .filter(|count| *count != u16::MAX)
        .ok_or(ZipError::InvalidZip("too many entries"))?;
    for index in 0..archive.len() {
        if archive.by_index(index)?.name() == name {
            return Err(ZipError::InvalidZip("file already exists"));
        }
    }
    if archive.extracted_size + data.len() > MAX_TOTAL_UNCOMPRESSED_SIZE {
        return Err(ZipError::InvalidZip(
            "total uncompressed archive size exceeds limit",
        ));
    }
    let end = archive.end;
    drop(archive);

    let length = reader.seek(SeekFrom::End(0))?;
    let mut comment = vec![0; (length - end.offset as u64 - 20) as usize];
    reader.seek(SeekFrom::Start(end.offset as u64 + 20))?;
    reader.read_exact(&mut comment)?;
    let mut directory = vec![0; end.offset - end.directory_offset];
    reader.seek(SeekFrom::Start(end.directory_offset as u64))?;
    reader.read_exact(&mut directory)?;
    let offset = u32::try_from(length).map_err(|_| ZipError::InvalidZip("archive too large"))?;
    let new_directory_offset = length + entry.local_size();
    let new_directory_size = directory.len() as u64 + entry.central_size();
    check_archive_size(
        new_directory_offset,
        new_directory_size,
        (comment.len() - 2) as u64,
    )?;
    reader.seek(SeekFrom::End(0))?;
    entry.write_local(&mut reader)?;
    reader.write_all(&directory)?;
    entry.write_central(&mut reader, offset)?;
    write_end(&mut reader, count, new_directory_size, new_directory_offset)?;
    // Preserve the archive comment.
    reader.write_all(&comment)?;
    reader.flush()?;
    Ok(())
}

const fn check_archive_size(
    offset: u64,
    directory_size: u64,
    comment_len: u64,
) -> Result<(), ZipError> {
    if offset + directory_size + 22 + comment_len > MAX_ARCHIVE_SIZE as u64 {
        return Err(ZipError::InvalidZip("archive size exceeds limit"));
    }
    Ok(())
}

fn write_end(
    writer: &mut impl Write,
    count: u16,
    directory_size: u64,
    offset: u64,
) -> Result<(), ZipError> {
    writer.write_all(b"PK\x05\x06")?;
    writer.write_all(&[0; 4])?;
    writer.write_all(&count.to_le_bytes())?;
    writer.write_all(&count.to_le_bytes())?;
    writer.write_all(&(directory_size as u32).to_le_bytes())?;
    writer.write_all(&(offset as u32).to_le_bytes())?;
    Ok(())
}

struct Entry<'a> {
    name: &'a str,
    data: &'a [u8],
    compressed: Option<Vec<u8>>,
    checksum: u32,
    mode: Option<u32>,
    dos_time: u16,
    dos_date: u16,
    extra: &'a [u8],
}

impl<'a> Entry<'a> {
    fn new(name: &'a str, data: &'a [u8], compress: bool) -> Result<Self, ZipError> {
        if name.is_empty()
            || name.starts_with(['/', '\\'])
            || name.contains(['\\', ':', '\0'])
            || name
                .trim_end_matches('/')
                .split('/')
                .any(|part| matches!(part, "." | ".." | ""))
        {
            return Err(ZipError::InvalidZip("invalid file name"));
        }
        if name.len() > u16::MAX as usize {
            return Err(ZipError::InvalidZip("name too long"));
        }
        if data.len() > MAX_UNCOMPRESSED_SIZE {
            return Err(ZipError::InvalidZip(
                "uncompressed entry size exceeds limit",
            ));
        }
        let compressed = compress
            .then(|| deflate::compress(data, deflate::Level::Default))
            .filter(|compressed| compressed.len() < data.len());
        Ok(Self {
            name,
            data,
            compressed,
            checksum: CRC32.checksum(data),
            mode: None,
            dos_time: 0,
            dos_date: 0x21,
            extra: &[],
        })
    }

    fn header(&self, writer: &mut impl Write) -> Result<(), ZipError> {
        let method = if self.compressed.is_some() { 8 } else { 0 };
        for value in [20u16, 0x800, method, self.dos_time, self.dos_date] {
            writer.write_all(&value.to_le_bytes())?;
        }
        for value in [
            self.checksum,
            self.payload().len() as u32,
            self.data.len() as u32,
        ] {
            writer.write_all(&value.to_le_bytes())?;
        }
        writer.write_all(&(self.name.len() as u16).to_le_bytes())?;
        writer.write_all(&(self.extra.len() as u16).to_le_bytes())?;
        Ok(())
    }

    fn payload(&self) -> &[u8] {
        self.compressed.as_deref().unwrap_or(self.data)
    }

    fn local_size(&self) -> u64 {
        (30 + self.name.len() + self.extra.len() + self.payload().len()) as u64
    }

    const fn central_size(&self) -> u64 {
        (46 + self.name.len() + self.extra.len()) as u64
    }

    fn write_local(&self, writer: &mut impl Write) -> Result<(), ZipError> {
        writer.write_all(b"PK\x03\x04")?;
        self.header(writer)?;
        writer.write_all(self.name.as_bytes())?;
        writer.write_all(self.extra)?;
        writer.write_all(self.payload())?;
        Ok(())
    }

    fn write_central(&self, writer: &mut impl Write, offset: u32) -> Result<(), ZipError> {
        writer.write_all(b"PK\x01\x02")?;
        writer.write_all(&[20, if self.mode.is_some() { 3 } else { 0 }])?;
        self.header(writer)?;
        writer.write_all(&[0; 6])?;
        let attributes =
            (self.mode.unwrap_or_default() << 16) | if self.name.ends_with('/') { 0x10 } else { 0 };
        writer.write_all(&attributes.to_le_bytes())?;
        writer.write_all(&offset.to_le_bytes())?;
        writer.write_all(self.name.as_bytes())?;
        writer.write_all(self.extra)?;
        Ok(())
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn appends_compressed_and_stored_files_preserving_existing_bytes() {
        let mut bytes = b"PK\x05\x06".to_vec();
        bytes.extend_from_slice(&[0; 18]);
        let mut archive = Cursor::new(bytes);
        let data = vec![42; 4096];
        append_file(&mut archive, "resources.bin", &data).unwrap();
        let original = archive.get_ref().clone();
        append_file(&mut archive, "classes.dex", b"dex").unwrap();
        assert!(archive.get_ref().starts_with(&original));
        archive.set_position(0);
        let mut reader = ZipArchive::new(&mut archive).unwrap();
        assert_eq!(reader.len(), 2);
        let mut extracted = Vec::new();
        reader
            .by_index(0)
            .unwrap()
            .read_to_end(&mut extracted)
            .unwrap();
        assert_eq!(extracted, data);
        extracted.clear();
        reader
            .by_index(1)
            .unwrap()
            .read_to_end(&mut extracted)
            .unwrap();
        assert_eq!(extracted, b"dex");
        drop(reader);
        archive.set_position(0);
        assert!(append_file(&mut archive, "classes.dex", b"duplicate").is_err());
        archive.set_position(0);
        assert!(append_file(&mut archive, "../escape", b"bad").is_err());
    }

    #[test]
    fn stored_files_keep_their_bytes_uncompressed() {
        let mut bytes = b"PK\x05\x06".to_vec();
        bytes.extend_from_slice(&[0; 18]);
        let mut archive = Cursor::new(bytes);
        let data = vec![7; 4096];
        append_stored_file(&mut archive, "lib/arm64-v8a/libapp.so", &data).unwrap();
        assert!(
            archive
                .get_ref()
                .windows(data.len())
                .any(|window| window == data)
        );
        archive.set_position(0);
        let mut extracted = Vec::new();
        ZipArchive::new(&mut archive)
            .unwrap()
            .by_index(0)
            .unwrap()
            .read_to_end(&mut extracted)
            .unwrap();
        assert_eq!(extracted, data);
    }

    #[test]
    fn preserves_comments_and_rejects_unsafe_names_and_multi_disk_archives() {
        let mut bytes = b"PK\x05\x06".to_vec();
        bytes.extend_from_slice(&[0; 16]);
        bytes.extend_from_slice(&7u16.to_le_bytes());
        bytes.extend_from_slice(b"comment");
        for name in [
            "",
            "/absolute",
            "../escape",
            "a/../escape",
            "C:/escape",
            "a\\b",
            "a//b",
        ] {
            let mut archive = Cursor::new(bytes.clone());
            assert!(append_file(&mut archive, name, b"data").is_err(), "{name}");
            assert_eq!(archive.into_inner(), bytes);
        }
        let mut archive = Cursor::new(bytes.clone());
        append_file(&mut archive, "file", b"contents").unwrap();
        assert!(archive.get_ref().ends_with(b"comment"));
        archive.set_position(0);
        assert_eq!(ZipArchive::new(archive).unwrap().len(), 1);
        bytes[4] = 1;
        let mut archive = Cursor::new(bytes.clone());
        assert!(append_file(&mut archive, "file", b"contents").is_err());
        assert_eq!(archive.into_inner(), bytes);
    }
}
