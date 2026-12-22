/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env::consts::ARCH;
use std::process::{Command, exit};

use crate::args::Profile;
use crate::bobje::Bobje;
use crate::command::split_flags;
use crate::target::{Os, Target};
use crate::tasks::cx::is_source;

pub(crate) fn is_nasm(source_file: &str) -> bool {
    source_file.ends_with(".asm")
}

/// Whether the source is a complete executable, that NASM writes without a linker
pub(crate) fn is_nasm_executable(bobje: &Bobje) -> bool {
    let is_flat = bobje.source_files.iter().any(|path| is_nasm(path))
        && split_flags(&bobje.manifest.build.nasm_flags)
            .windows(2)
            .any(|flags| flags == ["-f", "bin"]);
    if is_flat
        && (bobje.os() != Os::Windows
            || !bobje.r#type.is_binary()
            || bobje.profile == Profile::Test
            || bobje
                .source_files
                .iter()
                .filter(|path| is_source(path))
                .count()
                > 1)
    {
        eprintln!("NASM can only write a Windows program of one source file with -f bin");
        exit(1);
    }
    is_flat
}

/// The arguments that assemble a source, without the output
pub(crate) fn nasm_args(bobje: &Bobje, source_file: &str) -> Vec<String> {
    let arch = bobje.target.as_ref().map_or(ARCH, Target::arch);
    let Some(format) = object_format(bobje.os(), arch) else {
        eprintln!(
            "{} has NASM code, that is only for x86 computers, choose one with --target",
            bobje.name
        );
        exit(1);
    };
    let mut args = vec!["-f".to_string(), format.to_string()];
    if format == "win64" {
        args.push("-DWIN64".to_string());
    }
    args.push(match bobje.profile {
        Profile::Release => "-DRELEASE".to_string(),
        _ => "-DDEBUG".to_string(),
    });
    // The last format wins
    args.extend(split_flags(&bobje.manifest.build.nasm_flags));
    args.push(source_file.to_string());
    args
}

/// The source and all files that it includes
pub(crate) fn nasm_inputs(args: &[String]) -> Vec<String> {
    let output = Command::new("nasm")
        .arg("-M")
        .args(args)
        .output()
        .unwrap_or_else(|error| {
            eprintln!("Can't run nasm: {error}, install NASM");
            exit(1);
        });
    if !output.status.success() {
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        exit(1);
    }
    parse_dependencies(&String::from_utf8_lossy(&output.stdout))
}

/// Parses the Makefile rule that NASM prints
fn parse_dependencies(rule: &str) -> Vec<String> {
    let (_, files) = rule.split_once(" : ").unwrap_or_default();
    files
        .replace("\\ ", "\0")
        .split_whitespace()
        .filter(|file| *file != "\\")
        .map(|file| file.replace('\0', " "))
        .collect()
}

fn object_format(os: Os, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        (Os::Macos, "x86_64") => Some("macho64"),
        (Os::Linux, "x86_64") => Some("elf64"),
        (Os::Linux, "i586" | "i686") => Some("elf32"),
        (Os::Windows, "x86_64") => Some("win64"),
        (Os::Windows, "i586" | "i686") => Some("win32"),
        _ => None,
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_the_format_of_the_target() {
        assert_eq!(object_format(Os::Windows, "i686"), Some("win32"));
        assert_eq!(object_format(Os::Linux, "x86_64"), Some("elf64"));
        assert_eq!(object_format(Os::Macos, "aarch64"), None);
    }

    #[test]
    fn parses_the_files_that_a_source_includes() {
        assert_eq!(
            parse_dependencies("app : src/app.asm ../lib.inc \\\n  my\\ icon.ico\n\n"),
            ["src/app.asm", "../lib.inc", "my icon.ico"]
        );
    }
}
