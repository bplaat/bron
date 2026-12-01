#!/usr/bin/env -S cargo +nightly-2026-11-14 -Zscript
---
[package]
name = "macos-examples"
edition = "2024"

[dependencies]
sha2 = { path = "../../lib/crypto/sha2" }

[patch.crates-io]
digest = { path = "../../lib/crypto/digest" }
---

/*
 * Copyright (c) 2022-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Builds the macOS examples. The assembly examples are assembled with NASM, the ARM64 and
//! portable executable ones with an ad-hoc code signature for their Mach-O executables.
//!
//! Usage: make.rs [assembly|native|<source.s>...]
//!   assembly (default)  build the assembly examples
//!   native              build the application examples with make
//!   <source.s>...       build only these assembly examples

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::{env, fs, slice};

use sha2::Sha256;

type Result<T = ()> = std::result::Result<T, String>;

const USAGE: &str = "usage: make.rs [assembly|native|<source.s>...]";
const ASSEMBLY_EXAMPLES: &[&str] = &[
    "hello-arm64.s",
    "hello-libc-arm64.s",
    "hello-libc-x86_64.s",
    "hello-static-x86_64.s",
    "alert/asm/alert.s",
    "portable-executable/hello.s",
    "portable-executable/alert.s",
];
const NATIVE_EXAMPLES: &[&str] = &[
    "alert",
    "window",
    "metal-triangle",
    "opengl-triangle",
    "metal-blocks",
    "opengl-blocks",
];

fn main() -> ExitCode {
    match make(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn make(args: Vec<String>) -> Result {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["assembly"] => ASSEMBLY_EXAMPLES
            .iter()
            .try_for_each(|source| build(&dir.join(source))),
        ["native"] => build_native(dir),
        _ if args.iter().all(|arg| arg.ends_with(".s")) => args.iter().try_for_each(|source| {
            build(&fs::canonicalize(source).map_err(|_| format!("no such file: {source}"))?)
        }),
        _ => Err(USAGE.to_owned()),
    }
}

/// Builds the executable of an assembly example, next to its source
fn build(source: &Path) -> Result {
    if source
        .parent()
        .is_some_and(|dir| dir.ends_with("portable-executable"))
    {
        build_portable(source)
    } else if source.to_string_lossy().ends_with("-arm64.s") {
        build_arm64(source)
    } else {
        let output = source.with_extension("");
        nasm(source, &output, &[])?;
        make_executable(&output)
    }
}

fn build_native(dir: &Path) -> Result {
    for example in NATIVE_EXAMPLES {
        let mut projects = fs::read_dir(dir.join(example))
            .map_err(|error| format!("can't read {example}: {error}"))?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.join("Makefile").is_file())
            .collect::<Vec<_>>();
        projects.sort();
        for project in projects {
            run(Command::new("make").arg("-C").arg(project))?;
        }
    }
    Ok(())
}

// MARK: Executables

const ARM64_PAGE_SIZE: usize = 0x4000;
const MACHO_COPY_SIZE: usize = 0x4000;
const SIGNATURE_ALIGNMENT: usize = 16;

struct Arch {
    signature_define: &'static str,
    /// Whether every portable executable embeds a Mach-O for it
    required: bool,
    cpu_type: u32,
    cpu_subtype: u32,
    page_size: usize,
}

const X86_64: Arch = Arch {
    signature_define: "MACHO_X86_64_SIGNATURE_FILE",
    required: true,
    cpu_type: 0x0100_0007,
    cpu_subtype: 3,
    page_size: 0x1000,
};
const ARM64: Arch = Arch {
    signature_define: "MACHO_ARM64_SIGNATURE_FILE",
    required: false,
    cpu_type: 0x0100_000c,
    cpu_subtype: 0,
    page_size: 0x4000,
};

/// Builds an ARM64 Mach-O executable, assembled once to sign the code, then again with the
/// signature included
fn build_arm64(source: &Path) -> Result {
    let output = source.with_extension("");
    let name = file_name(&output);
    let build_dir = BuildDir::new(&output)?;
    let identifier_size = identifier_size_define(&name);

    let prefix = build_dir.join(format!("{name}.prefix"));
    nasm(source, &prefix, slice::from_ref(&identifier_size))?;
    let (signature, capacity) = adhoc_signature(&read(&prefix)?, &name, ARM64_PAGE_SIZE)?;
    let signature_file = build_dir.join("signature.bin");
    write(
        &signature_file,
        &pad_signature(signature, capacity, capacity)?,
    )?;

    let executable = build_dir.join(&name);
    let signature = path_define("SIGNATURE_FILE", &signature_file);
    nasm(source, &executable, &[identifier_size, signature])?;
    finish(&executable, &output)
}

/// Builds a portable executable and signs its embedded x86_64 and ARM64 Mach-O executables. Each
/// signature covers the code before it, so the file is assembled again after each one.
fn build_portable(source: &Path) -> Result {
    let output = source.with_extension("com");
    let name = file_name(&output);
    let build_dir = BuildDir::new(&output)?;
    let mut defines = vec![identifier_size_define(&name)];

    let prefix = build_dir.join("prefix.com");
    nasm(source, &prefix, &defines)?;
    for arch in [&X86_64, &ARM64] {
        let signature_file = build_dir.join(format!("{}.bin", arch.signature_define));
        if write_portable_signature(&prefix, &signature_file, &name, arch)? {
            defines.push(path_define(arch.signature_define, &signature_file));
            nasm(source, &prefix, &defines)?;
        } else if arch.required {
            return Err(format!(
                "embedded Mach-O header for {} is missing",
                arch.signature_define
            ));
        }
    }

    let executable = build_dir.join(&name);
    fs::rename(&prefix, &executable).map_err(|error| format!("can't rename: {error}"))?;
    finish(&executable, &output)
}

/// Signs the Mach-O for this architecture, whose header the portable file embeds and copies to
/// its start when it runs as a Mach-O, returns false when the portable file has no Mach-O for it
fn write_portable_signature(
    portable_file: &Path,
    signature_file: &Path,
    name: &str,
    arch: &Arch,
) -> Result<bool> {
    let portable = read(portable_file)?;
    let header = [MH_MAGIC_64, arch.cpu_type, arch.cpu_subtype, MH_EXECUTE]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect::<Vec<_>>();
    let Some(offset) = portable
        .windows(header.len())
        .position(|window| window == header)
    else {
        return Ok(false);
    };
    let Some(header_copy) = portable.get(offset..offset + MACHO_COPY_SIZE) else {
        return Err("embedded Mach-O header copy extends beyond the portable file".to_owned());
    };
    let mut macho = portable.clone();
    macho[..MACHO_COPY_SIZE].copy_from_slice(header_copy);

    let (signature, capacity) = adhoc_signature(&macho, name, arch.page_size)?;
    let size = signature.len().next_multiple_of(SIGNATURE_ALIGNMENT);
    write(signature_file, &pad_signature(signature, size, capacity)?)?;
    Ok(true)
}

fn identifier_size_define(name: &str) -> String {
    format!("SIGNATURE_IDENTIFIER_SIZE={}", name.len() + 1)
}

fn path_define(define: &str, path: &Path) -> String {
    // NASM expands this string in an incbin directive relative to the source directory.
    let dir = path.parent().expect("signature has a build directory");
    let dir = file_name(dir);
    let file = file_name(path);
    format!("{define}=\"{dir}/{file}\"")
}

/// Makes the built executable executable and moves it to the output
fn finish(executable: &Path, output: &Path) -> Result {
    make_executable(executable)?;
    fs::rename(executable, output)
        .map_err(|error| format!("can't move {}: {error}", output.display()))
}

// MARK: Code signature

const MH_MAGIC_64: u32 = 0xfeed_facf;
const MH_EXECUTE: u32 = 2;
const LC_CODE_SIGNATURE: u32 = 0x1d;
const LC_SEGMENT_64: u32 = 0x19;
const TEXT_SEGMENT_NAME: &[u8; 16] = b"__TEXT\0\0\0\0\0\0\0\0\0\0";
const CSMAGIC_CODEDIRECTORY: u32 = 0xfade_0c02;
const CSMAGIC_EMBEDDED_SIGNATURE: u32 = 0xfade_0cc0;
const CS_ADHOC: u32 = 0x00002;
const CS_LINKER_SIGNED: u32 = 0x20000;
const CS_EXECSEG_MAIN_BINARY: u64 = 0x1;
const CS_HASHTYPE_SHA256: u8 = 2;
const PLATFORM_MACOS: u8 = 1;
const HASH_SIZE: usize = 32;
const CODE_DIRECTORY_HEADER_SIZE: usize = 88;
const SUPERBLOB_HEADER_SIZE: usize = 20;

/// The layout of a Mach-O that `adhoc_signature` needs
struct Layout {
    /// The signed code size, where the signature starts
    code_limit: usize,
    /// The space reserved for the signature
    capacity: usize,
    /// The file size of the __TEXT segment
    executable_size: u64,
}

fn read_layout(macho: &[u8]) -> Result<Layout> {
    let bytes = |offset: usize, size: usize| {
        macho
            .get(offset..offset + size)
            .ok_or("Mach-O is truncated")
    };
    let u32_at = |offset| {
        Ok::<_, &str>(u32::from_le_bytes(
            bytes(offset, 4)?.try_into().expect("4 bytes"),
        ))
    };
    let u64_at = |offset| {
        Ok::<_, &str>(u64::from_le_bytes(
            bytes(offset, 8)?.try_into().expect("8 bytes"),
        ))
    };
    if u32_at(0)? != MH_MAGIC_64 {
        return Err("input is not a 64-bit Mach-O executable".to_owned());
    }
    let (mut signature, mut executable_size) = (None, None);
    let mut offset = 32;
    for _ in 0..u32_at(16)? {
        match u32_at(offset)? {
            LC_CODE_SIGNATURE => signature = Some((u32_at(offset + 8)?, u32_at(offset + 12)?)),
            LC_SEGMENT_64 if bytes(offset + 8, 16)? == TEXT_SEGMENT_NAME => {
                // filesize, after segname, vmaddr, vmsize and fileoff
                executable_size = Some(u64_at(offset + 48)?);
            }
            _ => {}
        }
        offset += u32_at(offset + 4)? as usize;
    }
    match (signature, executable_size) {
        (Some((code_limit, capacity)), Some(executable_size)) => Ok(Layout {
            code_limit: code_limit as usize,
            capacity: capacity as usize,
            executable_size,
        }),
        _ => Err("Mach-O signature or __TEXT layout is missing".to_owned()),
    }
}

/// Returns the unpadded embedded signature and the space the Mach-O reserves for it
fn adhoc_signature(macho: &[u8], name: &str, page_size: usize) -> Result<(Vec<u8>, usize)> {
    let layout = read_layout(macho)?;
    let hashes = macho
        .get(..layout.code_limit)
        .ok_or("Mach-O is shorter than its signed code")?
        .chunks(page_size)
        .map(Sha256::digest)
        .collect::<Vec<_>>();
    let hash_offset = CODE_DIRECTORY_HEADER_SIZE + name.len() + 1;

    let mut code_directory = Vec::new();
    for value in [
        CSMAGIC_CODEDIRECTORY,
        (hash_offset + hashes.len() * HASH_SIZE) as u32,
        0x20400, // version
        CS_ADHOC | CS_LINKER_SIGNED,
        hash_offset as u32,
        CODE_DIRECTORY_HEADER_SIZE as u32, // identifier offset
        0,                                 // special slots
        hashes.len() as u32,
        layout.code_limit as u32,
    ] {
        code_directory.extend(value.to_be_bytes());
    }
    code_directory.extend([
        HASH_SIZE as u8,
        CS_HASHTYPE_SHA256,
        PLATFORM_MACOS,
        page_size.trailing_zeros() as u8,
    ]);
    // Spare, scatter, team and spare fields, the 64-bit code limit and executable segment base stay zero
    code_directory.resize(72, 0);
    code_directory.extend(layout.executable_size.to_be_bytes());
    code_directory.extend(CS_EXECSEG_MAIN_BINARY.to_be_bytes());
    code_directory.extend(name.as_bytes());
    code_directory.push(0);
    code_directory.extend(hashes.concat());

    let mut signature = Vec::new();
    for value in [
        CSMAGIC_EMBEDDED_SIGNATURE,
        (SUPERBLOB_HEADER_SIZE + code_directory.len()) as u32,
        1, // blob count
        0, // code directory slot
        SUPERBLOB_HEADER_SIZE as u32,
    ] {
        signature.extend(value.to_be_bytes());
    }
    signature.extend(code_directory);
    Ok((signature, layout.capacity))
}

/// Zero pads a signature to at least size bytes, which must fit in the reserved space
fn pad_signature(mut signature: Vec<u8>, size: usize, capacity: usize) -> Result<Vec<u8>> {
    let needed = signature.len().max(size);
    if needed > capacity {
        return Err(format!(
            "signature needs {needed} bytes, Mach-O reserves {capacity}"
        ));
    }
    signature.resize(needed, 0);
    Ok(signature)
}

// MARK: Helpers

/// A temporary directory next to the output, removed when dropped
struct BuildDir(PathBuf);

impl BuildDir {
    fn new(output: &Path) -> Result<Self> {
        let dir = PathBuf::from(format!("{}.{}", output.display(), std::process::id()));
        fs::create_dir_all(&dir)
            .map_err(|error| format!("can't create {}: {error}", dir.display()))?;
        Ok(Self(dir))
    }

    fn join(&self, name: impl AsRef<Path>) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for BuildDir {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .expect("path has a file name")
        .to_string_lossy()
        .into_owned()
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|error| format!("can't read {}: {error}", path.display()))
}

fn write(path: &Path, data: &[u8]) -> Result {
    fs::write(path, data).map_err(|error| format!("can't write {}: {error}", path.display()))
}

/// Assembles a flat binary in the directory of the source, so its includes resolve from there
fn nasm(source: &Path, output: &Path, defines: &[String]) -> Result {
    let mut command = Command::new("nasm");
    command
        .current_dir(source.parent().expect("source has a directory"))
        .args(["-f", "bin"]);
    for define in defines {
        command.args(["-D", define]);
    }
    run(command
        .arg(source.file_name().expect("source has a file name"))
        .arg("-o")
        .arg(output))
}

fn run(command: &mut Command) -> Result {
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{command:?} failed with {status}")),
        Err(error) => Err(format!("can't run {command:?}: {error}")),
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path)
        .map_err(|error| format!("can't read {}: {error}", path.display()))?
        .permissions();
    permissions.set_mode(permissions.mode() | 0o100);
    fs::set_permissions(path, permissions)
        .map_err(|error| format!("can't make {} executable: {error}", path.display()))
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> Result {
    Ok(())
}
