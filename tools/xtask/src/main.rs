/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Development tasks for the workspace.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::homebrew::Console;
use crate::process::{capture, npm_program, offline, run};
use crate::utils::source_files;

mod build;
mod checks;
mod clean;
mod fuzz;
#[cfg(any(unix, windows))]
mod headers;
mod homebrew;
mod metadata;
mod parallel;
mod process;
mod release;
mod utils;
mod vscode;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Os {
    Linux,
    Macos,
    Windows,
}

impl Os {
    fn detect() -> Result<Self> {
        match env::consts::OS {
            "linux" => Ok(Self::Linux),
            "macos" => Ok(Self::Macos),
            "windows" => Ok(Self::Windows),
            other => bail!("unsupported OS: {other}"),
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Macos => "macos",
            Self::Windows => "windows",
        }
    }
}

struct Xtask {
    root: PathBuf,
    os: Os,
}

impl Xtask {
    fn new() -> Result<Self> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .context("xtask must live at <workspace>/tools/xtask")?
            .to_owned();
        env::set_current_dir(&root)
            .with_context(|| format!("failed to enter {}", root.display()))?;
        Ok(Self {
            root,
            os: Os::detect()?,
        })
    }

    fn run(&self, task: &str, package: Option<&str>, seconds: Option<&str>) -> Result<()> {
        if seconds.is_some() && task != "fuzz" {
            bail!("task {task} does not accept seconds");
        }
        if package.is_some()
            && !matches!(
                task,
                "fuzz"
                    | "install"
                    | "install-ios"
                    | "install-android"
                    | "install-wii"
                    | "install-wiiu"
                    | "release-android"
                    | "release-notes"
                    | "play-release-notes"
                    | "build-wii-bundle"
                    | "build-wiiu-bundle"
            )
        {
            bail!("task {task} does not accept a package");
        }
        match task {
            "build-pages" => self.build_pages(),
            "build-bundle" => self.build_bundle(),
            "build-wii-bundle" => self.build_homebrew_bundle(Console::Wii, package),
            "build-wiiu-bundle" => self.build_homebrew_bundle(Console::WiiU, package),
            "clean" => self.clean(),
            "check" => self.check(),
            "check-editor" => self.check_editor(),
            "check-shared" => self.check_shared(),
            "check-rust" => self.check_rust(),
            "check-rust-tests" => self.check_rust_tests(),
            "check-android" => self.check_android(),
            "check-e2e" => self.check_e2e(),
            "check-macos-examples" => self.check_macos_examples(),
            "check-others" => self.check_others(),
            "configure-vscode" => self.configure_vscode(),
            "coverage" => self.coverage(),
            "fuzz" => self.fuzz(package, seconds),
            "install" => self.install(package),
            "install-ios" => self.install_ios(package),
            "install-android" => self.install_android(package),
            "install-wii" => self.install_homebrew(Console::Wii, package),
            "install-wiiu" => self.install_homebrew(Console::WiiU, package),
            "release-android" => self.release_android(package),
            "release-notes" => self.print_release_notes(package),
            "play-release-notes" => self.print_play_release_notes(package),
            "help" | "--help" | "-h" => {
                Self::print_help();
                Ok(())
            }
            other => {
                Self::print_help();
                bail!("unknown task: {other}")
            }
        }
    }

    fn print_help() {
        println!("Repository tasks");
        println!();
        println!("Usage: cargo xtask <task> [package]");
        println!();
        println!("Tasks:");
        println!("  check            Run every check, in parallel like the CI jobs");
        println!("  check-editor     Check Rust code for the editor");
        println!("  check-shared     Run platform-independent checks");
        println!("  check-rust       Format, lint, and test Rust code");
        println!("  check-rust-tests Test Rust code without the JVM and Android bob tests");
        println!("  check-android    Build the Android apps with bob");
        println!("  check-e2e        Run the browser tests");
        println!("  check-macos-examples      Build native macOS examples");
        println!(
            "  check-others     Build the Bastiaan website, examples, and games, and run console tests"
        );
        println!("  configure-vscode Set up VS Code with its settings, extensions and tools");
        println!("  coverage         Generate Rust coverage");
        println!("  fuzz [name] [seconds]     Fuzz all fuzz targets or only the named package's");
        println!("  build-pages      Build GitHub Pages artifacts");
        println!("  build-bundle     Build native application bundles");
        println!("  build-wii-bundle [name]   Build Homebrew Channel bundles of the Wii programs");
        println!("  build-wiiu-bundle [name]  Build Wii U Menu bundles of the Wii U programs");
        println!("  clean            Remove generated files");
        println!("  install [name]   Install all applications or only the named package");
        println!("  install-ios [name]        Install iOS applications on the booted simulators");
        println!(
            "  install-android [name]    Install Android bundles and bob apps on all adb devices"
        );
        println!("  install-wii [name]        Install Wii programs on the connected SD card");
        println!("  install-wiiu [name]       Install Wii U programs on the connected SD card");
        println!("  release-android <name>    Release a signed bob Android app on GitHub");
        println!(
            "  release-notes <folder>    Print the changelog section of an app's current version"
        );
        println!(
            "  play-release-notes <folder>  Print the release notes of an app's current version for Google Play"
        );
    }

    fn ensure_npm_deps(&self) -> Result<()> {
        if !self.root.join("node_modules").is_dir() {
            let mut command = Command::new(npm_program(self.os));
            command.arg("ci");
            if offline() {
                command.arg("--offline");
            }
            run(&mut command)?;
        }
        Ok(())
    }

    // The folder for the logs of the jobs of a task that runs them in parallel
    fn log_dir(&self, task: &str) -> PathBuf {
        self.root.join("target/xtask/logs").join(task)
    }

    fn cargo_metadata(&self) -> Result<Value> {
        let output = capture(Command::new("cargo").args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
        ]))?;
        serde_json::from_slice(&output.stdout).context("failed to parse cargo metadata")
    }

    fn source_files(&self, extensions: &[&str]) -> Result<Vec<PathBuf>> {
        let mut files = source_files(&self.root)?;
        let bassiemusic = self.root.join("apps/web/bassiemusic");
        files.retain(|file| !file.starts_with(&bassiemusic));
        if !extensions.is_empty() {
            files.retain(|file| {
                file.extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extensions.contains(&extension))
            });
        }
        files.sort();
        Ok(files)
    }
}

type Args = (String, Option<String>, Option<String>);

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args> {
    let task = args.next().unwrap_or_else(|| "check".to_owned());
    let package = args.next();
    let seconds = args.next();
    if let Some(argument) = args.next() {
        bail!("unexpected argument: {argument}");
    }
    Ok((task, package, seconds))
}

fn main() -> Result<()> {
    let (task, package, seconds) = parse_args(env::args().skip(1))?;
    Xtask::new()?.run(&task, package.as_deref(), seconds.as_deref())
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_name_matches_variant() {
        assert_eq!(Os::Linux.name(), "linux");
        assert_eq!(Os::Macos.name(), "macos");
        assert_eq!(Os::Windows.name(), "windows");
    }

    #[test]
    fn os_detect_matches_current_platform() -> Result<()> {
        let expected = match env::consts::OS {
            "linux" => Os::Linux,
            "macos" => Os::Macos,
            "windows" => Os::Windows,
            _ => return Ok(()),
        };
        assert!(Os::detect()? == expected);
        Ok(())
    }
}
