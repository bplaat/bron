/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

const MAGIC: &[u8] = b"\0cargo-bundle-assets:v1\0";

/// Select external assets and refresh procedural macro folder enumeration once per invocation.
pub(crate) fn configure(command: &mut Command) {
    static REVISION: OnceLock<String> = OnceLock::new();
    let revision = REVISION.get_or_init(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("System clock predates Unix epoch")
            .as_nanos()
            .to_string()
    });
    command
        .env("CARGO_BUNDLE", "1")
        .env("CARGO_BUNDLE_ASSETS_REVISION", revision);
}

/// Collect inline metadata records, including all slices of universal executables.
fn collect(bytes: &mut [u8]) -> io::Result<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    let mut offset = 0;
    while let Some(start) = bytes[offset..]
        .windows(MAGIC.len())
        .position(|window| window == MAGIC)
    {
        let header = offset + start;
        let start = header + MAGIC.len();
        let length = bytes
            .get(start..start + 4)
            .ok_or_else(|| io::Error::other("Truncated asset metadata length"))?;
        let length = u32::from_le_bytes(length.try_into().expect("four bytes")) as usize;
        let start = start + 4;
        let end = start
            .checked_add(length)
            .ok_or_else(|| io::Error::other("Asset metadata too large"))?;
        let record = bytes
            .get(start..end)
            .ok_or_else(|| io::Error::other("Truncated asset metadata"))?;
        // v1 payload: postcard tuple (collection ID, UTF-8 root, relative file names).
        let ((collection, root, names), rest): ((String, PathBuf, Vec<String>), _) =
            postcard::take_from_bytes(record).map_err(io::Error::other)?;
        if !rest.is_empty() {
            return Err(io::Error::other("Trailing asset metadata bytes"));
        }
        if collection.len() != 16 || !collection.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(io::Error::other("Invalid asset collection ID"));
        }
        let root = root.canonicalize()?;
        for name in names {
            if name.is_empty()
                || name.contains('\\')
                || !Path::new(&name)
                    .components()
                    .all(|part| matches!(part, Component::Normal(_)))
            {
                return Err(io::Error::other("Invalid relative asset name"));
            }
            let source = root.join(&name).canonicalize()?;
            if !source.starts_with(&root) || !source.is_file() {
                return Err(io::Error::other("Asset is outside its collection"));
            }
            let destination = format!("{collection}/{name}");
            if let Some(previous) = files.insert(destination, source.clone())
                && previous != source
                && fs::read(previous)? != fs::read(source)?
            {
                return Err(io::Error::other(
                    "Conflicting asset collections across architectures",
                ));
            }
        }
        // Omit build paths from published Wasm without changing section offsets.
        bytes[header..end].fill(0);
        offset = end;
    }
    Ok(files)
}

/// Copy declared resources beside the platform's executable or into its Resources directory.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn copy(binary: impl AsRef<Path>, resources: impl AsRef<Path>) {
    let mut bytes = fs::read(binary).expect("Failed to read executable asset metadata");
    copy_resources(&mut bytes, resources);
}

/// Copy the declared files and clear the metadata in the in-memory executable.
pub(crate) fn copy_resources(bytes: &mut [u8], resources: impl AsRef<Path>) -> Vec<String> {
    let files = collect(bytes).expect("Failed to collect bundle assets");
    for (name, source) in &files {
        let destination = resources.as_ref().join(name);
        fs::create_dir_all(destination.parent().expect("Asset has a parent"))
            .expect("Failed to create asset directory");
        fs::copy(source, destination).expect("Failed to copy bundle asset");
    }
    files.into_keys().collect()
}

/// Merge declared asset payloads across executable architectures.
pub(crate) fn collect_shared(binaries: &[PathBuf]) -> io::Result<BTreeMap<String, Vec<u8>>> {
    let mut shared = BTreeMap::new();
    for binary in binaries {
        for (name, source) in collect(&mut fs::read(binary)?)? {
            let data = fs::read(source)?;
            if shared.get(&name).is_some_and(|previous| *previous != data) {
                return Err(io::Error::other("Conflicting assets across architectures"));
            }
            shared.entry(name).or_insert(data);
        }
    }
    Ok(shared)
}

/// Add shared APK entries once, even when multiple native ABIs use the same collection.
pub(crate) fn append_apk(apk: &mut fs::File, binaries: &[PathBuf]) -> io::Result<()> {
    let shared = collect_shared(binaries)?;
    for (name, data) in shared {
        zip::append_stored_file(&mut *apk, &format!("assets/{name}"), &data)
            .map_err(io::Error::other)?;
    }
    Ok(())
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> tempfile::TempDir {
        let fixture = tempfile::tempdir().expect("Create fixture directory");
        fs::create_dir(fixture.path().join("nested")).expect("Create fixture folder");
        fs::write(
            fixture.path().join("nested/example.txt"),
            "bundle fixture\n",
        )
        .expect("Write fixture");
        fixture
    }

    fn record(root: &Path, name: &str) -> Vec<u8> {
        let data =
            postcard::to_allocvec(&("0123456789abcdef", root, &[name][..])).expect("Valid fixture");
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend(data);
        bytes
    }

    #[test]
    fn collects_universal_records_without_duplicate_resources() {
        let fixture = fixture();
        let root = fixture.path();
        let mut bytes = b"executable header".to_vec();
        bytes.extend(record(root, "nested/example.txt"));
        bytes.extend(b"second architecture");
        bytes.extend(record(root, "nested/example.txt"));
        let files = collect(&mut bytes).expect("Valid fixture");
        assert_eq!(files.len(), 1);
        assert_eq!(
            fs::read(files.values().next().expect("Valid fixture")).expect("Valid fixture"),
            b"bundle fixture\n"
        );
    }

    #[test]
    fn stages_web_assets_without_publishing_build_paths() {
        let scratch = tempfile::tempdir().expect("Create scratch directory");
        let fixture = fixture();
        let root = fixture.path();
        let metadata = record(root, "nested/example.txt");
        let mut bytes = [b"header".as_slice(), &metadata, &metadata, b"tail"].concat();
        let names = copy_resources(&mut bytes, scratch.path());
        assert_eq!(names, ["0123456789abcdef/nested/example.txt"]);
        assert_eq!(
            fs::read(scratch.path().join(&names[0])).expect("Copied resource"),
            b"bundle fixture\n"
        );
        assert_eq!(
            bytes,
            [b"header".as_slice(), &vec![0; metadata.len() * 2], b"tail"].concat()
        );
    }

    #[test]
    fn packages_shared_apk_entries_once_and_copies_resources() {
        use std::io::{Read, Seek};

        let scratch = tempfile::tempdir().expect("Create scratch directory");
        let fixture = fixture();
        let root = fixture.path();
        let binary = scratch.path().join("executable");
        fs::write(&binary, record(root, "nested/example.txt")).expect("Write metadata");
        let resources = scratch.path().join("Resources");
        copy(&binary, &resources);
        assert_eq!(
            fs::read(resources.join("0123456789abcdef/nested/example.txt"))
                .expect("Copied resource"),
            b"bundle fixture\n"
        );

        let apk_path = scratch.path().join("example.apk");
        let mut empty_zip = [0u8; 22];
        empty_zip[..4].copy_from_slice(b"PK\x05\x06");
        fs::write(&apk_path, empty_zip).expect("Create APK");
        let mut apk = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&apk_path)
            .expect("Open APK");
        append_apk(&mut apk, &[binary.clone(), binary.clone(), binary])
            .expect("Append shared assets");
        apk.rewind().expect("Rewind APK");
        let mut archive = zip::ZipArchive::new(apk).expect("Valid APK");
        assert_eq!(archive.len(), 1);
        let mut entry = archive.by_index(0).expect("Shared asset");
        assert_eq!(entry.name(), "assets/0123456789abcdef/nested/example.txt");
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).expect("Read asset");
        assert_eq!(bytes, b"bundle fixture\n");
        let bytes = fs::read(apk_path).expect("Read APK");
        assert_eq!(&bytes[8..10], &[0, 0], "Stored ZIP entry");
    }

    #[test]
    fn rejects_different_payloads_under_the_same_collection_name() {
        let scratch = tempfile::tempdir().expect("Create scratch directory");
        let first = scratch.path().join("first");
        let second = scratch.path().join("second");
        fs::create_dir_all(&first).expect("First root");
        fs::create_dir_all(&second).expect("Second root");
        fs::write(first.join("file"), b"first").expect("First asset");
        fs::write(second.join("file"), b"second").expect("Second asset");
        let mut bytes = record(&first, "file");
        bytes.extend(record(&second, "file"));
        assert!(collect(&mut bytes).is_err());
    }

    #[test]
    fn rejects_malformed_postcard_and_trailing_payload_bytes() {
        let fixture = fixture();
        let root = fixture.path();
        let mut bytes = record(root, "nested/example.txt");
        let length = (bytes.len() - MAGIC.len() - 4 + 1) as u32;
        bytes[MAGIC.len()..MAGIC.len() + 4].copy_from_slice(&length.to_le_bytes());
        bytes.push(0);
        assert!(collect(&mut bytes).is_err());

        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.push(0xff);
        assert!(collect(&mut bytes).is_err());
    }

    #[test]
    fn rejects_invalid_names_and_truncated_records() {
        let fixture = fixture();
        let root = fixture.path();
        for name in ["../Cargo.toml", "/etc/passwd", "nested\\example.txt", ""] {
            assert!(collect(&mut record(root, name)).is_err());
        }
        let mut bytes = record(root, "nested/example.txt");
        for end in MAGIC.len()..bytes.len() {
            assert!(collect(&mut bytes[..end]).is_err());
        }
        assert!(collect(&mut [0; 32]).expect("Valid fixture").is_empty());
    }
}
