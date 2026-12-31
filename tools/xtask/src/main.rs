/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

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

// MARK: Tasks
type Task = small_args::Command<anyhow::Error>;

fn task(name: &'static str, description: &'static str, run: fn(&Xtask) -> Result<()>) -> Task {
    Task::new(name, description).run(move |_| run(&Xtask::new()?))
}

fn package_task(
    name: &'static str,
    description: &'static str,
    run: fn(&Xtask, Option<&str>) -> Result<()>,
) -> Task {
    Task::new(name, description)
        .optional_arg("package", "Only this package")
        .run(move |args| run(&Xtask::new()?, args.get("package")))
}

fn app_task(
    name: &'static str,
    description: &'static str,
    run: fn(&Xtask, &str) -> Result<()>,
) -> Task {
    Task::new(name, description)
        .arg("app", "Folder of the app, like apps/android/plaatplaces")
        .run(move |args| run(&Xtask::new()?, args.value("app")))
}

fn main() -> ExitCode {
    small_args::Cli::new("cargo xtask", env!("CARGO_PKG_VERSION"))
        .commands([
            task(
                "check",
                "Run every check, in parallel like the CI jobs",
                Xtask::check,
            ),
            task(
                "check-editor",
                "Check Rust code for the editor",
                Xtask::check_editor,
            ),
            task(
                "check-shared",
                "Run platform-independent checks",
                Xtask::check_shared,
            ),
            task(
                "check-rust",
                "Format, lint, and test Rust code",
                Xtask::check_rust,
            ),
            task(
                "check-rust-tests",
                "Test Rust code without the JVM and Android bob tests",
                Xtask::check_rust_tests,
            ),
            task(
                "check-android",
                "Build the Android apps with bob",
                Xtask::check_android,
            ),
            task("check-e2e", "Run the browser tests", Xtask::check_e2e),
            task(
                "check-macos-examples",
                "Build native macOS examples",
                Xtask::check_macos_examples,
            ),
            task(
                "check-others",
                "Build the Bastiaan website, examples, and games, and run console tests",
                Xtask::check_others,
            ),
            task(
                "configure-vscode",
                "Set up VS Code with its settings, extensions and tools",
                Xtask::configure_vscode,
            ),
            task("coverage", "Generate Rust coverage", Xtask::coverage),
            Task::new("fuzz", "Fuzz all fuzz targets or only the named package's")
                .optional_arg("package", "Only the fuzz targets of this package")
                .optional_arg("seconds", "Seconds to fuzz each target")
                .run(|args| Xtask::new()?.fuzz(args.get("package"), args.get("seconds"))),
            task(
                "build-pages",
                "Build GitHub Pages artifacts",
                Xtask::build_pages,
            ),
            task(
                "build-bundle",
                "Build native application bundles",
                Xtask::build_bundle,
            ),
            package_task(
                "build-wii-bundle",
                "Build Homebrew Channel bundles of the Wii programs",
                |xtask, package| xtask.build_homebrew_bundle(Console::Wii, package),
            ),
            package_task(
                "build-wiiu-bundle",
                "Build Wii U Menu bundles of the Wii U programs",
                |xtask, package| xtask.build_homebrew_bundle(Console::WiiU, package),
            ),
            task("clean", "Remove generated files", Xtask::clean),
            package_task(
                "install",
                "Install all applications or only the named package",
                Xtask::install,
            ),
            package_task(
                "install-ios",
                "Install iOS applications on the booted simulators",
                Xtask::install_ios,
            ),
            package_task(
                "install-android",
                "Install Android bundles and bob apps on all adb devices",
                Xtask::install_android,
            ),
            package_task(
                "install-wii",
                "Install Wii programs on the connected SD card",
                |xtask, package| xtask.install_homebrew(Console::Wii, package),
            ),
            package_task(
                "install-wiiu",
                "Install Wii U programs on the connected SD card",
                |xtask, package| xtask.install_homebrew(Console::WiiU, package),
            ),
            Task::new(
                "release-android",
                "Release a signed bob Android app on GitHub",
            )
            .arg("name", "Name of the app in apps/android")
            .run(|args| Xtask::new()?.release_android(args.value("name"))),
            app_task(
                "release-notes",
                "Print the changelog section of an app's current version",
                Xtask::print_release_notes,
            ),
            app_task(
                "play-release-notes",
                "Print the release notes of an app's current version for Google Play",
                Xtask::print_play_release_notes,
            ),
        ])
        .run()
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
