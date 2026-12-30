/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A minimal replacement for the [tempfile](https://crates.io/crates/tempfile) crate

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::{env, error, fmt, mem};

const NUM_RAND_CHARS: usize = 6;
const NUM_RETRIES: u32 = 1 << 31;

// MARK: Utils
fn tmpname(prefix: &OsStr, suffix: &OsStr, rand_len: usize) -> io::Result<OsString> {
    const CHARS: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut bytes = vec![0; rand_len];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    let mut name = OsString::with_capacity(prefix.len() + rand_len + suffix.len());
    name.push(prefix);
    name.push(
        bytes
            .iter()
            .map(|byte| CHARS[*byte as usize % CHARS.len()] as char)
            .collect::<String>(),
    );
    name.push(suffix);
    Ok(name)
}

fn create_helper<R>(
    dir: &Path,
    prefix: &OsStr,
    suffix: &OsStr,
    rand_len: usize,
    mut create: impl FnMut(PathBuf) -> io::Result<R>,
) -> io::Result<R> {
    // An absolute path keeps cleanup working after the current directory changes
    let dir = std::path::absolute(dir)?;
    let retries = if rand_len == 0 { 1 } else { NUM_RETRIES };
    for _ in 0..retries {
        match create(dir.join(tmpname(prefix, suffix, rand_len)?)) {
            Err(e) if retries > 1 && e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => return result,
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "too many temporary files exist",
    ))
}

fn create_dir(path: PathBuf) -> io::Result<TempDir> {
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(&path)?;
    #[cfg(not(unix))]
    fs::create_dir(&path)?;
    Ok(TempDir { path })
}

fn create_file(path: PathBuf) -> io::Result<NamedTempFile> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // Share delete access so the open file can be removed and renamed on Windows
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0x1 | 0x2 | 0x4);
    let file = options.open(&path)?;
    Ok(NamedTempFile {
        path: TempPath { path },
        file,
    })
}

// MARK: TempDir
/// Creates a new temporary directory in [`env::temp_dir`], removed when dropped.
pub fn tempdir() -> io::Result<TempDir> {
    TempDir::new()
}

/// Creates a new temporary directory in `dir`, removed when dropped.
pub fn tempdir_in<P: AsRef<Path>>(dir: P) -> io::Result<TempDir> {
    TempDir::new_in(dir)
}

/// A directory that is recursively removed when dropped.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// Creates a new temporary directory in [`env::temp_dir`].
    pub fn new() -> io::Result<TempDir> {
        Builder::new().tempdir()
    }

    /// Creates a new temporary directory in `dir`.
    pub fn new_in<P: AsRef<Path>>(dir: P) -> io::Result<TempDir> {
        Builder::new().tempdir_in(dir)
    }

    /// Creates a new temporary directory in [`env::temp_dir`] whose name starts with `prefix`.
    pub fn with_prefix<S: AsRef<OsStr>>(prefix: S) -> io::Result<TempDir> {
        Builder::new().prefix(&prefix).tempdir()
    }

    /// Creates a new temporary directory in `dir` whose name starts with `prefix`.
    pub fn with_prefix_in<S: AsRef<OsStr>, P: AsRef<Path>>(
        prefix: S,
        dir: P,
    ) -> io::Result<TempDir> {
        Builder::new().prefix(&prefix).tempdir_in(dir)
    }

    /// Returns the path of the directory.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Keeps the directory and returns its path.
    pub fn keep(mut self) -> PathBuf {
        let path = mem::take(&mut self.path);
        mem::forget(self);
        path
    }

    /// Removes the directory, returning the error the drop would ignore.
    pub fn close(self) -> io::Result<()> {
        let path = self.keep();
        fs::remove_dir_all(path)
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        self.path()
    }
}

impl fmt::Debug for TempDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TempDir").field("path", &self.path).finish()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.path);
    }
}

// MARK: TempPath
/// The path of a temporary file that is removed when dropped.
pub struct TempPath {
    path: PathBuf,
}

impl TempPath {
    /// Removes the file, returning the error the drop would ignore.
    pub fn close(self) -> io::Result<()> {
        let path = self.keep_path();
        fs::remove_file(path)
    }

    /// Moves the file to `new_path`, replacing any file there.
    pub fn persist<P: AsRef<Path>>(self, new_path: P) -> Result<(), PathPersistError> {
        match fs::rename(&self.path, new_path) {
            Ok(()) => {
                self.keep_path();
                Ok(())
            }
            Err(error) => Err(PathPersistError { error, path: self }),
        }
    }

    /// Keeps the file and returns its path.
    pub fn keep(self) -> Result<PathBuf, PathPersistError> {
        Ok(self.keep_path())
    }

    /// Takes ownership of an existing path, which is removed when dropped.
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn keep_path(mut self) -> PathBuf {
        let path = mem::take(&mut self.path);
        mem::forget(self);
        path
    }
}

impl Deref for TempPath {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TempPath {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<OsStr> for TempPath {
    fn as_ref(&self) -> &OsStr {
        self.path.as_os_str()
    }
}

impl fmt::Debug for TempPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.path.fmt(f)
    }
}

impl Drop for TempPath {
    fn drop(&mut self) {
        _ = fs::remove_file(&self.path);
    }
}

/// The error of [`TempPath::persist`], which gives the path back.
#[derive(Debug)]
pub struct PathPersistError {
    /// The underlying IO error.
    pub error: io::Error,
    /// The temporary path that was not persisted.
    pub path: TempPath,
}

impl From<PathPersistError> for io::Error {
    fn from(error: PathPersistError) -> Self {
        error.error
    }
}

impl From<PathPersistError> for TempPath {
    fn from(error: PathPersistError) -> Self {
        error.path
    }
}

impl fmt::Display for PathPersistError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "failed to persist temporary file path: {}", self.error)
    }
}

impl error::Error for PathPersistError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        Some(&self.error)
    }
}

// MARK: NamedTempFile
/// A named temporary file that is removed when dropped.
pub struct NamedTempFile<F = File> {
    path: TempPath,
    file: F,
}

impl NamedTempFile<File> {
    /// Creates a new named temporary file in [`env::temp_dir`].
    pub fn new() -> io::Result<NamedTempFile> {
        Builder::new().tempfile()
    }

    /// Creates a new named temporary file in `dir`.
    pub fn new_in<P: AsRef<Path>>(dir: P) -> io::Result<NamedTempFile> {
        Builder::new().tempfile_in(dir)
    }

    /// Creates a new named temporary file in [`env::temp_dir`] whose name ends with `suffix`.
    pub fn with_suffix<S: AsRef<OsStr>>(suffix: S) -> io::Result<NamedTempFile> {
        Builder::new().suffix(&suffix).tempfile()
    }

    /// Creates a new named temporary file in `dir` whose name ends with `suffix`.
    pub fn with_suffix_in<S: AsRef<OsStr>, P: AsRef<Path>>(
        suffix: S,
        dir: P,
    ) -> io::Result<NamedTempFile> {
        Builder::new().suffix(&suffix).tempfile_in(dir)
    }

    /// Creates a new named temporary file in [`env::temp_dir`] whose name starts with `prefix`.
    pub fn with_prefix<S: AsRef<OsStr>>(prefix: S) -> io::Result<NamedTempFile> {
        Builder::new().prefix(&prefix).tempfile()
    }

    /// Creates a new named temporary file in `dir` whose name starts with `prefix`.
    pub fn with_prefix_in<S: AsRef<OsStr>, P: AsRef<Path>>(
        prefix: S,
        dir: P,
    ) -> io::Result<NamedTempFile> {
        Builder::new().prefix(&prefix).tempfile_in(dir)
    }
}

impl<F> NamedTempFile<F> {
    /// Returns the path of the file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Closes and removes the file, returning the error the drop would ignore.
    pub fn close(self) -> io::Result<()> {
        let NamedTempFile { path, file } = self;
        drop(file);
        path.close()
    }

    /// Moves the file to `new_path`, replacing any file there, and returns the open file.
    pub fn persist<P: AsRef<Path>>(self, new_path: P) -> Result<F, PersistError<F>> {
        let NamedTempFile { path, file } = self;
        match path.persist(new_path) {
            Ok(()) => Ok(file),
            Err(PathPersistError { error, path }) => Err(PersistError {
                error,
                file: NamedTempFile { path, file },
            }),
        }
    }

    /// Keeps the file and returns it with its path.
    pub fn keep(self) -> Result<(F, PathBuf), PersistError<F>> {
        let NamedTempFile { path, file } = self;
        Ok((file, path.keep_path()))
    }

    /// Returns the open file.
    pub const fn as_file(&self) -> &F {
        &self.file
    }

    /// Returns the open file mutably.
    pub const fn as_file_mut(&mut self) -> &mut F {
        &mut self.file
    }

    /// Closes the file and returns its path, which is removed when dropped.
    pub fn into_temp_path(self) -> TempPath {
        self.path
    }

    /// Returns the open file and its path, which is removed when dropped.
    pub fn into_parts(self) -> (F, TempPath) {
        (self.file, self.path)
    }
}

impl<F> AsRef<Path> for NamedTempFile<F> {
    fn as_ref(&self) -> &Path {
        self.path()
    }
}

impl<F> fmt::Debug for NamedTempFile<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NamedTempFile({:?})", self.path)
    }
}

impl<F: Read> Read for NamedTempFile<F> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.file.read(buf)
    }
}

impl<F: Write> Write for NamedTempFile<F> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl<F: Seek> Seek for NamedTempFile<F> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

/// The error of [`NamedTempFile::persist`], which gives the file back.
pub struct PersistError<F = File> {
    /// The underlying IO error.
    pub error: io::Error,
    /// The temporary file that was not persisted.
    pub file: NamedTempFile<F>,
}

impl<F> fmt::Debug for PersistError<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PersistError({:?})", self.error)
    }
}

impl<F> From<PersistError<F>> for io::Error {
    fn from(error: PersistError<F>) -> Self {
        error.error
    }
}

impl<F> From<PersistError<F>> for NamedTempFile<F> {
    fn from(error: PersistError<F>) -> Self {
        error.file
    }
}

impl<F> fmt::Display for PersistError<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "failed to persist temporary file: {}", self.error)
    }
}

impl<F> error::Error for PersistError<F> {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        Some(&self.error)
    }
}

// MARK: Builder
/// Configures the name of a new temporary file or directory.
#[derive(Debug, Clone)]
pub struct Builder<'a, 'b> {
    prefix: &'a OsStr,
    suffix: &'b OsStr,
    rand_bytes: usize,
}

impl Default for Builder<'_, '_> {
    fn default() -> Self {
        Self {
            prefix: OsStr::new(".tmp"),
            suffix: OsStr::new(""),
            rand_bytes: NUM_RAND_CHARS,
        }
    }
}

impl<'a, 'b> Builder<'a, 'b> {
    /// Creates a builder for names like `.tmpXXXXXX`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the start of the name.
    pub fn prefix<S: AsRef<OsStr> + ?Sized>(&mut self, prefix: &'a S) -> &mut Self {
        self.prefix = prefix.as_ref();
        self
    }

    /// Sets the end of the name.
    pub fn suffix<S: AsRef<OsStr> + ?Sized>(&mut self, suffix: &'b S) -> &mut Self {
        self.suffix = suffix.as_ref();
        self
    }

    /// Sets the number of random characters in the name.
    pub const fn rand_bytes(&mut self, rand: usize) -> &mut Self {
        self.rand_bytes = rand;
        self
    }

    /// Creates a named temporary file in [`env::temp_dir`].
    pub fn tempfile(&self) -> io::Result<NamedTempFile> {
        self.tempfile_in(env::temp_dir())
    }

    /// Creates a named temporary file in `dir`.
    pub fn tempfile_in<P: AsRef<Path>>(&self, dir: P) -> io::Result<NamedTempFile> {
        create_helper(
            dir.as_ref(),
            self.prefix,
            self.suffix,
            self.rand_bytes,
            create_file,
        )
    }

    /// Creates a temporary directory in [`env::temp_dir`].
    pub fn tempdir(&self) -> io::Result<TempDir> {
        self.tempdir_in(env::temp_dir())
    }

    /// Creates a temporary directory in `dir`.
    pub fn tempdir_in<P: AsRef<Path>>(&self, dir: P) -> io::Result<TempDir> {
        create_helper(
            dir.as_ref(),
            self.prefix,
            self.suffix,
            self.rand_bytes,
            create_dir,
        )
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tempdir_is_removed_on_drop() {
        let dir = tempdir().unwrap();
        let path = dir.path().to_path_buf();
        assert!(path.is_dir());
        assert!(path.is_absolute());
        fs::write(dir.path().join("file.txt"), "data").unwrap();
        drop(dir);
        assert!(!path.exists());
    }

    #[test]
    fn tempdir_keep_and_close() {
        let path = tempdir().unwrap().keep();
        assert!(path.is_dir());
        fs::remove_dir(&path).unwrap();

        let dir = tempdir().unwrap();
        let path = dir.path().to_path_buf();
        dir.close().unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn builder_names_have_prefix_suffix_and_random_part() {
        let parent = tempdir().unwrap();
        let file = Builder::new()
            .prefix("test-")
            .suffix(".plist")
            .tempfile_in(parent.path())
            .unwrap();
        let name = file.path().file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("test-") && name.ends_with(".plist"));
        assert_eq!(name.len(), "test-".len() + NUM_RAND_CHARS + ".plist".len());
        assert_eq!(file.path().parent(), Some(parent.path()));

        let default = NamedTempFile::new_in(parent.path()).unwrap();
        let name = default.path().file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(".tmp"));
    }

    #[test]
    fn names_are_unique() {
        let parent = tempdir().unwrap();
        let files: Vec<_> = (0..32)
            .map(|_| NamedTempFile::new_in(parent.path()).unwrap())
            .collect();
        let mut paths: Vec<_> = files.iter().map(|file| file.path().to_path_buf()).collect();
        paths.sort();
        paths.dedup();
        assert_eq!(paths.len(), files.len());
    }

    #[test]
    fn existing_name_without_random_part_fails() {
        let parent = tempdir().unwrap();
        let mut builder = Builder::new();
        builder.prefix("fixed").rand_bytes(0);
        let _first = builder.tempfile_in(parent.path()).unwrap();
        let error = builder.tempfile_in(parent.path()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    }

    #[test]
    fn named_file_reads_writes_and_is_removed_on_drop() {
        let mut file = NamedTempFile::with_suffix(".txt").unwrap();
        file.write_all(b"hello").unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        let mut contents = String::new();
        file.read_to_string(&mut contents).unwrap();
        assert_eq!(contents, "hello");
        let path = file.path().to_path_buf();
        assert!(path.to_str().unwrap().ends_with(".txt"));
        drop(file);
        assert!(!path.exists());
    }

    #[test]
    fn persist_replaces_the_target() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("target.txt");
        fs::write(&target, "old").unwrap();
        let mut file = NamedTempFile::new_in(dir.path()).unwrap();
        file.write_all(b"new").unwrap();
        let temp = file.path().to_path_buf();
        file.persist(&target).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        assert!(!temp.exists());
    }

    #[test]
    fn persist_failure_gives_the_file_back() {
        let dir = tempdir().unwrap();
        let file = NamedTempFile::new_in(dir.path()).unwrap();
        let error = file
            .persist(dir.path().join("missing").join("target"))
            .unwrap_err();
        assert!(error.file.path().exists());
    }

    #[test]
    fn temp_path_and_keep() {
        let file = NamedTempFile::new().unwrap();
        let path = file.into_temp_path();
        let owned = path.to_path_buf();
        assert!(owned.exists());
        drop(path);
        assert!(!owned.exists());

        let (file, path) = NamedTempFile::new().unwrap().keep().unwrap();
        drop(file);
        assert!(path.exists());
        fs::remove_file(path).unwrap();
    }
}
