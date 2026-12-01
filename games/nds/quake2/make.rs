#!/usr/bin/env -S cargo +nightly-2026-11-14 -Zscript
---
[package]
name = "quake2"
edition = "2024"

[dependencies]
sha2 = { path = "../../../lib/crypto/sha2" }
zip = { path = "../../../lib/data/zip" }

[patch.crates-io]
crc = { path = "../../../lib/data/crc" }
digest = { path = "../../../lib/crypto/digest" }
jiff = { path = "../../../lib/data/jiff" }
---

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Builds Quake II for the Nintendo DS: fetches id Software's GPL Quake II source, applies patches/
//! and builds target/quake2.nds with the game data in assets/ embedded.
//!
//! Usage: make.rs [command]...
//!   (none)          fetch, patch and build
//!   dev             fetch and patch, then edit and commit in target/<workdir>/
//!   export-patches  write the commits in target/<workdir>/ back to patches/
//!   clean           remove target/

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::{env, fs, thread};

use sha2::Sha256;
use zip::ZipArchive;

const NAME: &str = "quake2";
const REPO_URL: &str = "https://github.com/id-Software/Quake-2";
const VERSION: &str = "372afde46e7defc9dd2d719a1732b8ace1fa096e";
const SOURCE_SHA256: &str = "465bd8bc40a9f0a2899aac3baa045f1c3449788283cf9e8a1b800f9b3ff3fa05";
/// The directory in the source with Makefile.nds
const MAKE_DIR: &str = ".";

// The freely distributable Quake II demo 3.14 (baseq2/pak0.pak, the first unit) is embedded by
// default with its license, which has to go with it
const DEMO_URL: &str = "https://deponie.yamagi.org/quake2/idstuff/q2-314-demo-x86.exe";
const DEMO_SHA256: &str = "7ace5a43983f10d6bdc9d9b6e17a1032ba6223118d389bd170df89b945a04a1e";
const PAK0_SHA256: &str = "cae257182f34d3913f3d663e1d7cf865d668feda6af393d4ecf3e9e408b48d09";

/// Fetches the game data to assets/: the full game from a GOG installer, else the demo
fn fetch_assets(port: &Port) -> Result {
    // The full game's baseq2/pak0.pak replaces the demo one, with its license
    if port.assets_dir.join("baseq2/pak1.pak").is_file() {
        return Ok(());
    }
    if port.gog_extract(
        "app/",
        &["baseq2/pak0.pak", "baseq2/pak1.pak", "baseq2/pak2.pak"],
    )? {
        _ = fs::remove_file(port.assets_dir.join("baseq2/license.txt"));
        msg("Added the Quake II baseq2/pak0.pak, pak1.pak and pak2.pak to assets/");
        return Ok(());
    }
    if port.assets_dir.join("baseq2/pak0.pak").is_file() {
        return Ok(());
    }
    let archive = port.download(DEMO_URL, DEMO_SHA256)?;
    let demo = read(&archive)?;
    let license = zip_entry(&demo, "Install/Data/DOCS/license.txt")?;
    save(&port.assets_dir.join("baseq2/license.txt"), &license, None)?;
    let pak0 = zip_entry(&demo, "Install/Data/baseq2/pak0.pak")?;
    save(
        &port.assets_dir.join("baseq2/pak0.pak"),
        &pak0,
        Some(PAK0_SHA256),
    )?;
    msg("Added the Quake II demo baseq2/pak0.pak to assets/");
    Ok(())
}

/// The data of an entry in a zip archive, also one with a self-extractor in front
fn zip_entry(archive: &[u8], name: &str) -> Result<Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(archive))
        .map_err(|error| format!("can't open zip: {error}"))?;
    for index in 0..archive.len() {
        let mut file = archive
            .by_index(index)
            .map_err(|error| format!("can't read zip: {error}"))?;
        if file.name() == name {
            let mut data = Vec::new();
            file.read_to_end(&mut data)
                .map_err(|error| format!("can't extract {name}: {error}"))?;
            return Ok(data);
        }
    }
    Err(format!("No {name} in the archive"))
}

/// Copies the files from assets/ the ROM embeds through NitroFS to nitro
fn fill_nitro(port: &Port, nitro: &Path) -> Result {
    // assets/ is Quake II's base directory (baseq2/, mod directories), embedded with lowercase names
    // like Quake II uses
    for file in files_under(&port.assets_dir)? {
        let dest = nitro.join(relative(&file, &port.assets_dir).to_lowercase());
        create_dir(dest.parent().expect("dest has a directory"))?;
        copy(&file, &dest)?;
    }
    Ok(())
}

// MARK: Port

type Result<T = ()> = std::result::Result<T, String>;

struct Port {
    dir: PathBuf,
    build_dir: PathBuf,
    assets_dir: PathBuf,
    src_dir: PathBuf,
    toolchain_dir: PathBuf,
}

fn main() -> ExitCode {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let port = Port {
        build_dir: dir.join("target"),
        assets_dir: dir.join("assets"),
        src_dir: dir.join(format!("target/{}", src_name())),
        toolchain_dir: dir
            .ancestors()
            .nth(3)
            .expect("port is in games/nds")
            .join("tools/nds-toolchain"),
        dir,
    };
    let mut commands = env::args().skip(1).collect::<Vec<_>>();
    if commands.is_empty() {
        commands.push("all".to_owned());
    }
    for command in commands {
        if let Err(error) = port.run(&command) {
            eprintln!("\x1b[1;31m[{NAME}]\x1b[0m {error}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// The directory the source archive extracts to
fn src_name() -> String {
    let repo = REPO_URL.rsplit('/').next().expect("repo url has a name");
    format!("{repo}-{VERSION}")
}

impl Port {
    fn run(&self, command: &str) -> Result {
        match command {
            "all" => {
                self.fetch()?;
                self.patch()?;
                self.build()
            }
            "dev" => {
                self.fetch()?;
                self.patch()?;
                msg(&format!(
                    "Edit and commit in target/{}/, then run ./make.rs export-patches",
                    src_name()
                ));
                Ok(())
            }
            "export-patches" => self.export_patches(),
            "clean" => match fs::remove_dir_all(&self.build_dir) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err(format!("can't remove target/: {error}"))
                }
                _ => Ok(()),
            },
            _ => Err(format!("Unknown command: {command}")),
        }
    }

    fn fetch(&self) -> Result {
        create_dir(&self.build_dir)?;
        let archive = self.download(
            &format!("{REPO_URL}/archive/{VERSION}.tar.gz"),
            SOURCE_SHA256,
        )?;
        if !self.src_dir.is_dir() {
            msg(&format!("Extracting {}", file_name(&archive)));
            unpack_archive(&archive, &self.src_dir)
                .map_err(|error| format!("can't extract {}: {error}", archive.display()))?;
        }
        fetch_assets(self)
    }

    /// Turns the pristine source into a git repo and applies the patches as commits
    fn patch(&self) -> Result {
        let git_dir = self.src_dir.join(".git");
        if git_dir.is_dir() {
            if git_dir.join("rebase-apply").exists() {
                return Err(
                    "Patch application is incomplete. Finish or abort it in the source checkout."
                        .to_owned(),
                );
            }
            return Ok(());
        }
        msg("Applying patches");
        self.git(&["init", "-q"])?;
        // Deterministic identity so patch commits are reproducible
        self.git(&["config", "user.name", "Bastiaan van der Plaat"])?;
        self.git(&["config", "user.email", "bastiaan.v.d.plaat@gmail.com"])?;
        self.git(&["config", "commit.gpgsign", "false"])?;
        self.git(&["config", "core.autocrlf", "false"])?;
        self.git(&["add", "-A", "-f"])?;
        self.git(&["commit", "-q", "-m", &format!("Upstream {VERSION}")])?;
        self.git(&["tag", "upstream"])?;
        let patches = self.patches()?;
        if !patches.is_empty() {
            run(Command::new("git")
                .arg("-C")
                .arg(&self.src_dir)
                .args(["am", "-q", "--keep-cr"])
                .args(patches))?;
        }
        Ok(())
    }

    /// Writes the commits on top of upstream back to patches/
    fn export_patches(&self) -> Result {
        if !self.src_dir.join(".git").is_dir() {
            return Err("No patched source tree, run ./make.rs dev first".to_owned());
        }
        for patch in self.patches()? {
            fs::remove_file(&patch)
                .map_err(|error| format!("can't remove {}: {error}", patch.display()))?;
        }
        run(Command::new("git")
            .arg("-C")
            .arg(&self.src_dir)
            .args([
                "format-patch",
                "-q",
                "--no-numbered",
                "--zero-commit",
                "--no-signature",
                "-o",
            ])
            .arg(self.dir.join("patches"))
            .arg("upstream..HEAD"))?;
        let count = capture(Command::new("git").arg("-C").arg(&self.src_dir).args([
            "rev-list",
            "--count",
            "upstream..HEAD",
        ]))?;
        msg(&format!(
            "Exported {} patches",
            String::from_utf8_lossy(&count).trim()
        ));
        Ok(())
    }

    fn build(&self) -> Result {
        run(Command::new("cargo")
            .args(["+nightly-2026-11-14", "-Zscript"])
            .arg(self.toolchain_dir.join("make.rs")))?;

        let nitro = self.build_dir.join("nitrofs");
        _ = fs::remove_dir_all(&nitro);
        create_dir(&nitro)?;
        fill_nitro(self, &nitro)?;
        let mut embedded = files_under(&nitro)?
            .iter()
            .map(|file| relative(file, &nitro))
            .collect::<Vec<_>>();
        embedded.sort();
        msg(&format!("Embedding {}", embedded.join(" ")));

        let jobs = thread::available_parallelism().map_or(1, |jobs| jobs.get());
        let make_dir = self.src_dir.join(MAKE_DIR);
        run(Command::new("make")
            .arg("-C")
            .arg(&make_dir)
            .args(["-f", "Makefile.nds", &format!("-j{jobs}")])
            .arg(format!(
                "TOOLCHAIN={}",
                self.toolchain_dir.to_string_lossy().replace('\\', "/")
            ))
            .arg(format!(
                "ICON={}",
                self.dir
                    .join("icon.bmp")
                    .to_string_lossy()
                    .replace('\\', "/")
            ))
            .arg(format!(
                "NITRO_DIR={}",
                nitro.to_string_lossy().replace('\\', "/")
            )))?;
        copy(
            &make_dir.join(format!("{NAME}.nds")),
            &self.build_dir.join(format!("{NAME}.nds")),
        )?;
        msg(&format!("Built target/{NAME}.nds"));
        Ok(())
    }

    /// The patches in patches/, in order
    fn patches(&self) -> Result<Vec<PathBuf>> {
        let mut patches = files_in(&self.dir.join("patches"))?
            .into_iter()
            .filter(|file| {
                file.extension()
                    .is_some_and(|extension| extension == "patch")
            })
            .collect::<Vec<_>>();
        patches.sort();
        Ok(patches)
    }

    fn git(&self, args: &[&str]) -> Result {
        run(Command::new("git").arg("-C").arg(&self.src_dir).args(args))
    }

    /// Downloads url to target/ (unless present), verifies its sha256 and returns its path
    fn download(&self, url: &str, sha256: &str) -> Result<PathBuf> {
        let dest = self
            .build_dir
            .join(url.rsplit('/').next().expect("url has a file name"));
        if !dest.is_file() {
            msg(&format!("Downloading {url}"));
            let part = dest.with_file_name(format!("{}.part", file_name(&dest)));
            run(Command::new("curl")
                .args(["-fL", "--retry", "3", "-o"])
                .arg(&part)
                .arg(url))?;
            rename(&part, &dest)?;
        }
        if sha256_file(&dest)? != sha256 {
            _ = fs::remove_file(&dest);
            return Err(format!("Checksum mismatch for {url}"));
        }
        Ok(dest)
    }

    /// Extracts the given files (lowercase, under prefix in the installer) from a GOG setup_*.exe
    /// next to this script into assets/ with innoextract, returns false without the installer or
    /// innoextract
    fn gog_extract(&self, prefix: &str, files: &[&str]) -> Result<bool> {
        let mut setups = files_in(&self.dir)?
            .into_iter()
            .filter(|file| {
                let name = file_name(file);
                name.starts_with("setup_") && name.ends_with(".exe")
            })
            .collect::<Vec<_>>();
        setups.sort();
        let Some(setup) = setups.first() else {
            return Ok(false);
        };
        let setup_name = file_name(setup);
        if Command::new("innoextract")
            .arg("--version")
            .output()
            .is_err()
        {
            msg(&format!("Install innoextract to use {setup_name}"));
            return Ok(false);
        }

        msg(&format!("Extracting {setup_name}"));
        let dir = self.build_dir.join("gog");
        _ = fs::remove_dir_all(&dir);
        let mut command = Command::new("innoextract");
        command.args(["-s", "-L", "-d"]).arg(&dir);
        for file in files {
            command.arg("-I").arg(format!("/{prefix}{file}"));
        }
        let extracted = if run(command.arg(setup)).is_err() {
            msg(&format!("Failed to extract {setup_name}"));
            false
        } else if let Some(file) = files
            .iter()
            .find(|file| !dir.join(format!("{prefix}{file}")).is_file())
        {
            msg(&format!("No {file} in {setup_name}"));
            false
        } else {
            for file in files {
                let dest = self.assets_dir.join(file);
                create_dir(dest.parent().expect("dest has a directory"))?;
                rename(&dir.join(format!("{prefix}{file}")), &dest)?;
            }
            true
        };
        _ = fs::remove_dir_all(&dir);
        Ok(extracted)
    }
}

// MARK: Helpers

fn msg(message: &str) {
    println!("\x1b[1;34m[{NAME}]\x1b[0m {message}");
}

fn run(command: &mut Command) -> Result {
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{command:?} failed with {status}")),
        Err(error) => Err(format!("can't run {command:?}: {error}")),
    }
}

fn capture(command: &mut Command) -> Result<Vec<u8>> {
    match command.output() {
        Ok(output) if output.status.success() => Ok(output.stdout),
        Ok(output) => Err(format!("{command:?} failed with {}", output.status)),
        Err(error) => Err(format!("can't run {command:?}: {error}")),
    }
}

/// Writes data to dest through a .part file, when it has the expected sha256 if given
fn save(dest: &Path, data: &[u8], sha256: Option<&str>) -> Result {
    let name = file_name(dest);
    if sha256.is_some_and(|sha256| sha256_hex(data) != sha256) {
        return Err(format!("Unexpected {name}"));
    }
    create_dir(dest.parent().expect("dest has a directory"))?;
    let part = dest.with_file_name(format!("{name}.part"));
    fs::write(&part, data).map_err(|error| format!("can't write {}: {error}", part.display()))?;
    rename(&part, dest)
}

fn unpack_archive(path: &Path, destination: &Path) -> std::io::Result<()> {
    // Publish the extracted source tree only after the archive has been read in full.
    let parent = destination.parent().expect("source has a parent directory");
    let staging = parent.join(format!(".source-{}", std::process::id()));
    fs::create_dir(&staging)?;
    let result = (|| {
        let status = Command::new("tar")
            .arg("-xf")
            .arg(path)
            .arg("-C")
            .arg(&staging)
            .status()?;
        if !status.success() {
            return Err(std::io::Error::other(format!("tar exited with {status}")));
        }
        let name = destination.file_name().expect("source has a name");
        fs::rename(staging.join(name), destination)
    })();
    let cleanup = fs::remove_dir_all(staging);
    result.and(cleanup)
}

fn sha256_file(path: &Path) -> Result<String> {
    Ok(sha256_hex(&read(path)?))
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|error| format!("can't read {}: {error}", path.display()))
}

/// The regular files in a directory without hidden ones, like a shell glob, not recursive
fn files_in(dir: &Path) -> Result<Vec<PathBuf>> {
    Ok(entries(dir)?
        .into_iter()
        .filter(|path| path.is_file())
        .collect())
}

/// The regular files under a directory without hidden ones, recursive
fn files_under(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for path in entries(dir)? {
        if path.is_dir() {
            files.extend(files_under(&path)?);
        } else if path.is_file() {
            files.push(path);
        }
    }
    Ok(files)
}

fn entries(dir: &Path) -> Result<Vec<PathBuf>> {
    Ok(fs::read_dir(dir)
        .map_err(|error| format!("can't read {}: {error}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| !file_name(path).starts_with('.'))
        .collect())
}

/// A path relative to dir with / separators
fn relative(path: &Path, dir: &Path) -> String {
    let relative = path.strip_prefix(dir).expect("path is in dir");
    let parts = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>();
    parts.join("/")
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .expect("path has a file name")
        .to_string_lossy()
        .into_owned()
}

fn create_dir(dir: &Path) -> Result {
    fs::create_dir_all(dir).map_err(|error| format!("can't create {}: {error}", dir.display()))
}

fn copy(from: &Path, to: &Path) -> Result {
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|error| format!("can't copy {} to {}: {error}", from.display(), to.display()))
}

fn rename(from: &Path, to: &Path) -> Result {
    fs::rename(from, to)
        .map_err(|error| format!("can't move {} to {}: {error}", from.display(), to.display()))
}
