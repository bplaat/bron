/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use anyhow::{Context, Result, bail};
use regex::regex;
use serde_json::Value;

use crate::metadata::{
    add_excludes, doctest_excludes, features_without_swap, has_target_kind, packages,
    platform_excludes,
};
use crate::process::{NIGHTLY, capture, cargo_script, npm_program, npx_program, run, run_named};
use crate::utils::{relative_slash, source_files};
use crate::{Os, Xtask};

pub(crate) const BACKEND_SWAP_PAIRS: [(&str, &str); 2] =
    [("native-tls", "vendored"), ("bsql", "sqlite-bundled")];

const WINXP_TOOLCHAIN: &str = "tools/winxp-toolchain/make.rs";
const WINXP_GUEST: &str = "apps/web/bastiaan/winxp-image/guest/Cargo.toml";

impl Xtask {
    pub(crate) fn check(&self) -> Result<()> {
        self.check_copyright()?;
        self.check_formatting()?;
        self.check_docker()?;
        self.check_rust()?;
        self.check_rust_deps()?;
        self.check_e2e()?;
        if self.os == Os::Macos {
            self.check_macos_examples()?;
        }
        self.check_others()
    }

    pub(crate) fn check_shared(&self) -> Result<()> {
        self.check_copyright()?;
        self.check_formatting()?;
        self.check_docker()?;
        self.check_rust_deps()
    }

    pub(crate) fn check_editor(&self) -> Result<()> {
        let metadata = self.cargo_metadata()?;
        let excludes = platform_excludes(&metadata, self.os);
        let mut command = editor_check_command(&excludes);
        let status = command.status().context("failed to start cargo check")?;
        if !status.success() {
            bail!("cargo check failed with {status}");
        }
        Ok(())
    }

    pub(crate) fn check_copyright(&self) -> Result<()> {
        println!("Checking copyright headers...");
        let extensions = [
            "rs", "wgsl", "html", "css", "js", "jsx", "ts", "tsx", "cc", "hh",
        ];
        let mut bad = Vec::new();
        for file in self.source_files(&extensions)? {
            let relative = relative_slash(&self.root, &file);
            if relative.starts_with("tools/bob/examples/")
                || relative.ends_with(".min.js")
                || (relative.starts_with("tools/ccontinue/tests/")
                    && file.extension().is_some_and(|ext| ext == "cc"))
            {
                continue;
            }
            let contents = fs::read_to_string(&file)
                .with_context(|| format!("failed to read {}", file.display()))?;
            if !regex!(r"Copyright \(c\) 20[0-9]{2}(-20[0-9]{2})? \w+").is_match(&contents) {
                bad.push(relative);
            }
        }
        if !bad.is_empty() {
            for file in bad {
                eprintln!("Bad copyright header in: {file}");
            }
            bail!("copyright header check failed");
        }
        Ok(())
    }

    pub(crate) fn check_formatting(&self) -> Result<()> {
        self.build_dprint_plugins()?;
        println!("Checking dprint formatting...");
        run(Command::new("dprint").args(["check", "--list-different"]))?;

        println!("Checking clang-format formatting...");
        let mut files = self.source_files(&[])?;
        files.retain(|file| {
            file.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| matches!(ext, "c" | "h" | "cpp" | "hpp" | "m" | "mm" | "java"))
        });
        let mut command = Command::new("clang-format");
        command.args(["--dry-run", "--Werror"]);
        for files in command_batches(&files, command_argument_budget(&command, self.os)?, self.os)?
        {
            let mut command = Command::new("clang-format");
            command.args(["--dry-run", "--Werror"]);
            command.args(files);
            run_named(
                &mut command,
                &format!("clang-format --dry-run --Werror ({} files)", files.len()),
            )?;
        }

        println!("Checking Swift formatting...");
        let files = self.source_files(&["swift"])?;
        let mut command = Command::new("swift");
        command.args(["format", "lint", "--strict"]);
        for files in command_batches(&files, command_argument_budget(&command, self.os)?, self.os)?
        {
            let mut command = Command::new("swift");
            command.args(["format", "lint", "--strict"]);
            command.args(files);
            run_named(
                &mut command,
                &format!("swift format lint --strict ({} files)", files.len()),
            )?;
        }
        Ok(())
    }

    pub(crate) fn check_docker(&self) -> Result<()> {
        println!("Checking Dockerfiles...");
        let mut files = self.source_files(&[])?;
        files.retain(|file| {
            let name = file
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            name == "Dockerfile" || name.ends_with(".Dockerfile")
        });
        for file in files {
            run(Command::new("hadolint").arg(file))?;
        }
        Ok(())
    }

    pub(crate) fn check_rust(&self) -> Result<()> {
        let metadata = self.cargo_metadata()?;
        let excludes = platform_excludes(&metadata, self.os);

        println!("Checking Rust formatting...");
        run(Command::new("cargo").args([NIGHTLY, "fmt", "--", "--check"]))?;

        println!("Checking Rust scripts...");
        for script in self.rust_scripts()? {
            run(Command::new("rustfmt")
                .args([NIGHTLY, "--edition", "2024", "--check"])
                .arg(&script))?;
            run(Command::new("cargo")
                .args([NIGHTLY, "clippy", "-Zscript", "--manifest-path"])
                .arg(&script)
                .args([
                    "--",
                    "-D",
                    "warnings",
                    "-W",
                    "clippy::uninlined_format_args",
                ]))?;
        }

        println!("Linting Rust code...");
        let mut command = Command::new("cargo");
        command.args(["clippy", "--workspace"]);
        add_excludes(&mut command, &excludes);
        command.args([
            "--locked",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
            "-W",
            "clippy::uninlined_format_args",
        ]);
        run(&mut command)?;

        println!("Running Rust tests...");
        let mut command = Command::new("cargo");
        command.args(["test", "--doc", "--all-features", "--locked", "--workspace"]);
        add_excludes(&mut command, &(&excludes | &doctest_excludes(&metadata)));
        run(&mut command)?;

        let mut command = Command::new("cargo");
        command.args([
            "nextest",
            "run",
            "--all-features",
            "--locked",
            "--config-file",
            "nextest.toml",
        ]);
        if env::var("CI").is_ok_and(|value| !value.is_empty()) {
            command.args(["--profile", "ci"]);
        }
        command.arg("--workspace");
        add_excludes(&mut command, &excludes);
        run(&mut command)?;

        for (package, feature) in BACKEND_SWAP_PAIRS {
            if excludes.contains(package) {
                continue;
            }
            println!("Running Rust tests for {package} without {feature} feature...");
            let feature_args = features_without_swap(&metadata, package, feature)?;
            let mut command = Command::new("cargo");
            command.args(["test", "--doc", "--locked", "-p", package]);
            command.args(&feature_args);
            run(&mut command)?;

            let mut command = Command::new("cargo");
            command.args([
                "nextest",
                "run",
                "--locked",
                "--config-file",
                "nextest.toml",
            ]);
            if env::var("CI").is_ok_and(|value| !value.is_empty()) {
                command.args(["--profile", "ci"]);
            }
            command.args(["-p", package]);
            command.args(&feature_args);
            run(&mut command)?;
        }

        // bcanvas draws with Direct2D, its tests draw with GDI+ when BCANVAS_TEST_GDI is set
        if self.os == Os::Windows && !excludes.contains("bcanvas") {
            println!("Running Rust tests for bcanvas with GDI+...");
            let mut command = Command::new("cargo");
            command.args([
                "nextest",
                "run",
                "--all-features",
                "--locked",
                "--config-file",
                "nextest.toml",
            ]);
            if env::var("CI").is_ok_and(|value| !value.is_empty()) {
                command.args(["--profile", "ci"]);
            }
            command.args(["-p", "bcanvas"]).env("BCANVAS_TEST_GDI", "1");
            run(&mut command)?;
        }

        for feature in ["sqlite", "mysql"] {
            println!("Checking bsql with only the {feature} backend...");
            run(Command::new("cargo").args([
                "clippy",
                "--locked",
                "-p",
                "bsql",
                "--all-targets",
                "--no-default-features",
                "--features",
                feature,
                "--",
                "-D",
                "warnings",
                "-W",
                "clippy::uninlined_format_args",
            ]))?;
            run(Command::new("cargo").args([
                "test",
                "--locked",
                "-p",
                "bsql",
                "--no-default-features",
                "--features",
                feature,
            ]))?;
        }

        if self.os != Os::Windows {
            self.check_address_sanitizer(&metadata)?;
        }
        Ok(())
    }

    fn check_address_sanitizer(&self, metadata: &Value) -> Result<()> {
        println!("Running Rust tests with address sanitizer on unsafe libs...");
        let excludes = platform_excludes(metadata, self.os);
        let output = capture(Command::new("rustc").args([NIGHTLY, "-vV"]))?;
        let rustc_info = String::from_utf8(output.stdout)?;
        let target = rustc_info
            .lines()
            .find_map(|line| line.strip_prefix("host: "))
            .context("rustc did not report its host target")?;

        for package in packages(metadata)? {
            let name = package
                .get("name")
                .and_then(Value::as_str)
                .context("Cargo package has no name")?;
            if !has_target_kind(package, &["lib", "proc-macro"]) || name == "bwebview" {
                continue;
            }
            let crate_dir = package
                .get("manifest_path")
                .and_then(Value::as_str)
                .and_then(|manifest| Path::new(manifest).parent())
                .context("Cargo package has no manifest directory")?;
            let has_unsafe = source_files(crate_dir)?
                .into_iter()
                .filter(|file| file.extension().is_some_and(|ext| ext == "rs"))
                .try_fold(false, |found, file| -> Result<bool> {
                    Ok(found || contains_unsafe_block(&fs::read_to_string(file)?))
                })?;
            if !has_unsafe {
                continue;
            }
            let package = name;
            if excludes.contains(package) {
                continue;
            }
            println!("Testing {package} with address sanitizer...");
            let swap = BACKEND_SWAP_PAIRS
                .iter()
                .find_map(|(candidate, feature)| (*candidate == package).then_some(*feature));
            let feature_args = match swap {
                Some(feature) => features_without_swap(metadata, package, feature)?,
                None => vec!["--all-features".to_owned()],
            };
            let mut command = Command::new("cargo");
            command.env("CARGO_INCREMENTAL", "0");
            command.env("CARGO_PROFILE_DEV_DEBUG", "line-tables-only");
            let rustflags = env::var("RUSTFLAGS").unwrap_or_default();
            command.env(
                "RUSTFLAGS",
                format!(
                    "{rustflags}{}-Zsanitizer=address",
                    if rustflags.is_empty() { "" } else { " " }
                ),
            );
            if self.os == Os::Linux && package == "bcanvas" {
                let options = env::var("LSAN_OPTIONS").unwrap_or_default();
                let suppressions = self.root.join("tools/xtask/src/lsan.supp");
                command.env(
                    "LSAN_OPTIONS",
                    format!("{options}:suppressions={}", suppressions.display()),
                );
            }
            command.args([
                NIGHTLY, "test", "-p", package, "--lib", "--tests", "--locked",
            ]);
            command.args(feature_args);
            command.args(["--target", target, "-Zbuild-std"]);
            if target == "aarch64-unknown-linux-gnu" {
                // Unoptimized outlined atomics call ASan-instrumented core code
                // before ASan initializes. Inline those calls in compiler_builtins.
                command.args([
                    "--config",
                    "profile.dev.package.compiler_builtins.opt-level=3",
                ]);
            }
            run(&mut command)?;
        }
        Ok(())
    }

    pub(crate) fn check_rust_deps(&self) -> Result<()> {
        println!("Checking Rust dependencies...");
        run(Command::new("cargo").args(["deny", "check", "--hide-inclusion-graph"]))
    }

    pub(crate) fn check_e2e(&self) -> Result<()> {
        println!("Running end-to-end tests...");
        self.ensure_npm_deps()?;
        run(Command::new(npx_program(self.os)).args([
            "--no-install",
            "--workspace",
            "plaatui-showcase",
            "playwright",
            "install",
            "--with-deps",
        ]))?;

        run(Command::new(npm_program(self.os)).args(["test", "--workspace", "plaatui-showcase"]))?;
        run(Command::new(npm_program(self.os)).args([
            "run",
            "test:e2e",
            "--workspace",
            "bastiaan",
        ]))?;

        run(Command::new("cargo").args(["build", "-p", "plaatnotes", "--locked"]))?;
        run(Command::new(npm_program(self.os)).args(["test", "--workspace", "plaatnotes"]))
    }

    /// The cargo scripts, Rust files that start with a cargo shebang
    fn rust_scripts(&self) -> Result<Vec<PathBuf>> {
        let shebang = format!("#!/usr/bin/env -S cargo {NIGHTLY} -Zscript");
        let mut scripts = Vec::new();
        for file in self.source_files(&["rs"])? {
            let contents = fs::read_to_string(&file)
                .with_context(|| format!("failed to read {}", file.display()))?;
            if contents.starts_with(&shebang) {
                scripts.push(file);
            }
        }
        Ok(scripts)
    }

    pub(crate) fn check_macos_examples(&self) -> Result<()> {
        println!("Building macOS application examples...");
        run(cargo_script("examples/macos/make.rs").arg("native"))
    }

    pub(crate) fn check_portable_builds(&self) -> Result<()> {
        println!("Building Windows and macOS assembly examples...");
        for script in ["examples/windows/make.rs", "examples/macos/make.rs"] {
            run(&mut cargo_script(script))?;
        }

        println!("Building the v86 guest drivers for Windows XP...");
        for task in ["build", "clippy"] {
            run(cargo_script(WINXP_TOOLCHAIN).args([
                "cargo-driver",
                task,
                "--release",
                "--locked",
                "--manifest-path",
                WINXP_GUEST,
                "--bin=v86mou",
                "--bin=v86tools",
                "--bin=v86vid",
                "--bin=v86disp",
            ]))?;
        }
        run(Command::new("cargo").args([
            "test",
            "--locked",
            "--manifest-path",
            WINXP_GUEST,
            "--lib",
            "--bin",
            "confid",
        ]))
    }

    pub(crate) fn check_others(&self) -> Result<()> {
        println!("Building the Bastiaan website...");
        self.ensure_npm_deps()?;
        run(Command::new(npm_program(self.os)).args(["run", "build", "--workspace", "bastiaan"]))?;
        run(Command::new(npm_program(self.os)).args(["test", "--workspace", "bastiaan"]))?;

        self.check_portable_builds()?;
        if self.os == Os::Windows {
            return Ok(());
        }

        println!("Running Nintendo DS toolchain tests...");
        run(cargo_script("tools/nds-toolchain/make.rs").arg("test"))?;

        println!("Running Wii toolchain tests...");
        run(cargo_script("tools/wii-toolchain/make.rs").arg("test"))?;

        println!("Running Wii U toolchain tests...");
        run(cargo_script("tools/wiiu-toolchain/make.rs").arg("test"))?;

        println!(
            "Building Bastiaan, Reversi, the bcanvas showcase and the runner agent for Windows XP..."
        );
        run(cargo_script(WINXP_TOOLCHAIN)
            .args(["cargo", "build", "--release", "--locked", "-p", "reversi"])
            .args(["-p", "bastiaan-app", "-p", "example-bcanvas-showcase"])
            .args(["-p", "winxp-runner"])
            .args([
                "--bin=reversi",
                "--bin=bastiaan-app",
                "--bin=example-bcanvas-showcase",
                "--bin=winxp-runner-agent",
            ])
            .env_remove("RUSTUP_TOOLCHAIN"))?;

        println!("Checking the v86 guest integration for Windows XP...");
        run(cargo_script(WINXP_TOOLCHAIN)
            .args([
                "cargo",
                "clippy",
                "--release",
                "--locked",
                "--manifest-path",
                WINXP_GUEST,
                "--bin=v86agent",
                "--bin=v86setup",
                "--bin=confid",
                "--bin=v86gputest",
            ])
            .env_remove("RUSTUP_TOOLCHAIN"))?;

        self.check_console_examples()
    }

    pub(crate) fn check_console_builds(&self) -> Result<()> {
        println!("Building the Nintendo DS test ROM...");
        run(&mut cargo_script("tools/nds-toolchain/make.rs"))?;
        run(Command::new("make").args(["-C", "tools/nds-toolchain/test/c"]))?;
        self.check_console_examples()
    }

    fn check_console_examples(&self) -> Result<()> {
        for (name, console, examples) in [
            (
                "Wii",
                "wii",
                ["triangles", "cube", "blocks", "canvas"].as_slice(),
            ),
            ("Wii U", "wiiu", ["triangle", "cube", "blocks"].as_slice()),
        ] {
            let toolchain = self.root.join(format!("tools/{console}-toolchain/make.rs"));
            println!("Building {name} examples...");
            run(&mut cargo_script(&toolchain))?;
            for example in examples {
                run(Command::new("make").args(["-C", &format!("examples/{console}/{example}/c")]))?;
                run(cargo_script(&toolchain)
                    .args(["cargo", "build", "--release", "--locked"])
                    .current_dir(format!("examples/{console}/{example}/rust"))
                    .env_remove("RUSTUP_TOOLCHAIN"))?;
            }
            println!("Building the PlaatCraft {name} port...");
            run(cargo_script(&toolchain)
                .args(["cargo", "build", "--release", "--locked"])
                .current_dir("games/plaatcraft")
                .env_remove("RUSTUP_TOOLCHAIN"))?;
        }
        Ok(())
    }

    pub(crate) fn coverage(&self) -> Result<()> {
        let metadata = self.cargo_metadata()?;
        let excludes = platform_excludes(&metadata, self.os);
        let mut command = Command::new("cargo");
        command.args([
            "llvm-cov",
            "nextest",
            "--all-features",
            "--locked",
            "--config-file",
            "nextest.toml",
            "--no-fail-fast",
            "--workspace",
        ]);
        add_excludes(&mut command, &excludes);
        run(&mut command)
    }
}

fn command_argument_budget(command: &Command, os: Os) -> Result<usize> {
    // Batch scripts run through cmd.exe; native programs use CreateProcessW.
    #[cfg(windows)]
    let limit = if Path::new(command.get_program())
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")
        }) {
        8191usize
    } else {
        32_767usize
    };
    #[cfg(unix)]
    let limit = unix_arg_max()?;
    let environment = if os == Os::Windows {
        0
    } else {
        env::vars_os()
            .map(|(key, value)| key.to_string_lossy().len() + value.to_string_lossy().len() + 18)
            .sum()
    };
    let fixed_args = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|arg| command_argument_size(Path::new(arg), os))
        .sum::<usize>();
    // Leave room for the command interpreter on Windows and argv overhead on Unix.
    let reserve = if os == Os::Windows { 1024 } else { 4096 };
    limit
        .checked_sub(environment + fixed_args + reserve)
        .context("environment leaves no room for command arguments")
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn unix_arg_max() -> Result<usize> {
    // SAFETY: sysconf only reads the requested process configuration value.
    let limit = unsafe { crate::headers::sysconf(crate::headers::SC_ARG_MAX) };
    usize::try_from(limit)
        .ok()
        .filter(|limit| *limit > 0)
        .context("sysconf failed to read ARG_MAX")
}

fn command_batches(files: &[PathBuf], budget: usize, os: Os) -> Result<Vec<&[PathBuf]>> {
    let mut batches = Vec::new();
    let mut start = 0;
    let mut used = 0;
    for (index, file) in files.iter().enumerate() {
        let size = command_argument_size(file, os);
        if size > budget {
            bail!("path is too long for a command: {}", file.display());
        }
        if used + size > budget {
            batches.push(&files[start..index]);
            start = index;
            used = 0;
        }
        used += size;
    }
    if start < files.len() {
        batches.push(&files[start..]);
    }
    Ok(batches)
}

fn command_argument_size(path: &Path, os: Os) -> usize {
    if os == Os::Windows {
        // Quoting can double backslashes; count UTF-16 code units for cmd.exe.
        path.to_string_lossy().encode_utf16().count() * 2 + 4
    } else {
        // Include the terminating NUL and argv pointer, with some margin.
        path.to_string_lossy().len() + 16
    }
}

fn editor_check_command(excludes: &std::collections::BTreeSet<String>) -> Command {
    let mut command = Command::new("cargo");
    command.args([
        "check",
        "--workspace",
        "--all-targets",
        "--all-features",
        "--locked",
        "--message-format=json",
    ]);
    add_excludes(&mut command, excludes);
    command
}

fn contains_unsafe_block(contents: &str) -> bool {
    regex!(r"unsafe\s*\{").is_match(contents)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn batches_fit_the_command_budget() -> Result<()> {
        let files = [
            PathBuf::from("short.json"),
            PathBuf::from("a/deeply/nested/file.json"),
            PathBuf::from("another/deeply/nested/file.json"),
        ];
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            let budget =
                command_argument_size(&files[0], os) + command_argument_size(&files[1], os);
            let batches = command_batches(&files, budget, os)?;
            assert_eq!(batches, [&files[..2], &files[2..]]);
            assert!(batches.iter().all(|batch| {
                batch
                    .iter()
                    .map(|file| command_argument_size(file, os))
                    .sum::<usize>()
                    <= budget
            }));
            assert!(command_batches(&files, 1, os).is_err());
            assert!(command_batches(&[], budget, os)?.is_empty());
        }
        Ok(())
    }

    #[test]
    fn editor_check_emits_cargo_json_and_excludes_unsupported_packages() {
        let excludes = ["unsupported".to_owned()]
            .into_iter()
            .collect::<BTreeSet<_>>();
        let command = editor_check_command(&excludes);
        let args = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            args,
            [
                "check",
                "--workspace",
                "--all-targets",
                "--all-features",
                "--locked",
                "--message-format=json",
                "--exclude",
                "unsupported",
            ]
        );
    }
}
