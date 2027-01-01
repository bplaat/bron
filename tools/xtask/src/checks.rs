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
    add_excludes, doctest_excludes, features_args, features_without_swap, has_target_kind,
    packages, platform_excludes, web_apps,
};
use crate::parallel::{Job, run_parallel};
use crate::process::{
    capture, npm_program, npx_program, offline, offline_env, program_exists, run, run_named,
};
use crate::utils::{relative_slash, source_files};
use crate::{Os, Xtask};

// The nightly for rustfmt and the address sanitizer, keep in sync with rust_toolchain in
// tools/{wii,wiiu}-toolchain/build.sh, the GitHub workflow and tools/winxp-toolchain
pub(crate) const NIGHTLY: &str = "+nightly-2026-11-14";

// The Preact packages that oxlint checks with the hooks and accessibility rules
const PREACT_PACKAGES: [&str; 6] = [
    "apps/desktop/bassielight/web",
    "apps/web/plaat2fa/web",
    "apps/web/plaatauth/web",
    "apps/web/plaatnotes/web",
    "lib/ui/plaatui",
    "lib/ui/plaatui-account",
];

pub(crate) const BACKEND_SWAP_PAIRS: [(&str, &str); 2] = [
    ("rustls-platform-verifier", "vendored"),
    ("bsql", "sqlite-bundled"),
];

impl Xtask {
    // Runs the checks of the CI jobs in parallel
    pub(crate) fn check(&self) -> Result<()> {
        self.ensure_npm_deps()?;
        let mut tasks = vec![
            "check-shared",
            "check-rust",
            "check-android",
            "check-e2e",
            "check-others",
        ];
        if self.os == Os::Macos {
            tasks.push("check-macos-examples");
        }
        let xtask = env::current_exe().context("failed to find the xtask executable")?;
        let jobs = tasks
            .into_iter()
            .map(|task| {
                let mut command = Command::new(&xtask);
                command.arg(task);
                Job::new(task, [command])
            })
            .collect();
        run_parallel(jobs, &self.log_dir("check"))
    }

    pub(crate) fn check_shared(&self) -> Result<()> {
        self.check_copyright()?;
        self.check_formatting()?;
        self.check_docker()?;
        self.check_rust_deps()?;
        self.check_web()
    }

    pub(crate) fn check_editor(&self) -> Result<()> {
        let metadata = self.cargo_metadata()?;
        let excludes = platform_excludes(&metadata, self.os);
        let mut command = editor_check_command(&excludes);
        let status = offline_env(&mut command)
            .status()
            .context("failed to start cargo check")?;
        if !status.success() {
            bail!("cargo check failed with {status}");
        }
        Ok(())
    }

    pub(crate) fn check_copyright(&self) -> Result<()> {
        println!("Checking copyright headers...");
        let extensions = [
            "rs", "wgsl", "html", "css", "js", "jsx", "ts", "tsx", "cc", "hh", "java",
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

        if !program_exists("swift") {
            eprintln!("warning: swift not found, skipping the Swift formatting check");
            return Ok(());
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
        if !program_exists("hadolint") {
            eprintln!("warning: hadolint not found, skipping the Dockerfile check");
            return Ok(());
        }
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

        run(&mut workspace_nextest_command(&excludes))?;

        let swaps = BACKEND_SWAP_PAIRS
            .into_iter()
            .filter(|(package, _)| !excludes.contains(*package))
            .collect::<Vec<_>>();
        if !swaps.is_empty() {
            println!("Running Rust tests without the backend swap features...");
            let mut features = Vec::new();
            for (package, feature) in &swaps {
                features.extend(features_without_swap(&metadata, package, feature)?);
            }
            let package_args = swaps
                .iter()
                .flat_map(|(package, _)| ["-p", package])
                .collect::<Vec<_>>();
            run(Command::new("cargo")
                .args(["test", "--doc", "--locked"])
                .args(&package_args)
                .args(features_args(&features)))?;
            run(nextest_command()
                .args(&package_args)
                .args(features_args(&features)))?;
        }

        // bcanvas draws with Direct2D, its tests draw with GDI+ when BCANVAS_TEST_GDI is set
        if self.os == Os::Windows && !excludes.contains("bcanvas") {
            println!("Running Rust tests for bcanvas with GDI+...");
            let mut command = nextest_command();
            command.arg("--all-features");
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

        self.check_address_sanitizer(&metadata)
    }

    // Only the tests, for a slow runner that adds just its CPU architecture to the other runners,
    // without the bob tests that build JVM and Android apps
    pub(crate) fn check_rust_tests(&self) -> Result<()> {
        let excludes = platform_excludes(&self.cargo_metadata()?, self.os);
        println!("Running Rust tests...");
        run(workspace_nextest_command(&excludes).args([
            "-E",
            "not (package(bob) & test(/java|kotlin|android|failed_build/))",
        ]))
    }

    fn check_address_sanitizer(&self, metadata: &Value) -> Result<()> {
        let target = &host_target(NIGHTLY)?;
        if target == "aarch64-pc-windows-msvc" {
            println!("Skipping the address sanitizer, which MSVC doesn't support on ARM64");
            return Ok(());
        }
        println!("Running Rust tests with address sanitizer on unsafe libs...");
        let excludes = platform_excludes(metadata, self.os);

        // Test the packages in one run, and those with a backend swap in another
        let mut packages_all_features = Vec::new();
        let mut packages_swapped = Vec::new();
        let mut swapped_features = Vec::new();
        for package in packages(metadata)? {
            let name = package
                .get("name")
                .and_then(Value::as_str)
                .context("Cargo package has no name")?;
            if !has_target_kind(package, &["lib", "proc-macro"])
                || name == "bwebview"
                || excludes.contains(name)
            {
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
            match BACKEND_SWAP_PAIRS
                .iter()
                .find(|(candidate, _)| *candidate == name)
            {
                Some((_, feature)) => {
                    packages_swapped.push(name);
                    swapped_features.extend(features_without_swap(metadata, name, feature)?);
                }
                None => packages_all_features.push(name),
            }
        }

        for (packages, feature_args) in [
            (packages_all_features, vec!["--all-features".to_owned()]),
            (packages_swapped, features_args(&swapped_features)),
        ] {
            if packages.is_empty() {
                continue;
            }
            println!("Testing {} with address sanitizer...", packages.join(", "));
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
            if self.os == Os::Windows {
                // The tests load the ASan runtime DLL of MSVC
                let mut paths = vec![msvc_asan_runtime_dir()?];
                paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
                command.env("PATH", env::join_paths(paths)?);
            }
            if self.os == Os::Linux {
                let options = env::var("LSAN_OPTIONS").unwrap_or_default();
                let suppressions = self.root.join("tools/xtask/src/lsan.supp");
                command.env(
                    "LSAN_OPTIONS",
                    format!("{options}:suppressions={}", suppressions.display()),
                );
            }
            command.args([NIGHTLY, "test"]);
            for package in packages {
                command.args(["-p", package]);
            }
            command.args(["--lib", "--tests", "--locked", "--no-fail-fast"]);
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

    // The packages of the pages, which build the web backends of the libraries they use.
    pub(crate) fn check_web(&self) -> Result<()> {
        println!("Linting the web packages...");
        self.ensure_npm_deps()?;
        run(Command::new(npx_program(self.os))
            .args(["--no-install", "oxlint", "--deny-warnings"])
            .args(PREACT_PACKAGES))?;
        let mut command = Command::new("cargo");
        command.args(["clippy", "--locked", "--target", "wasm32-unknown-unknown"]);
        for app in web_apps(&self.cargo_metadata()?)? {
            command.args(["-p", &app.package]);
        }
        command.args([
            "--",
            "-D",
            "warnings",
            "-W",
            "clippy::uninlined_format_args",
        ]);
        run(&mut command)
    }

    pub(crate) fn check_rust_deps(&self) -> Result<()> {
        println!("Checking Rust dependencies...");
        let mut command = Command::new("cargo");
        command.arg("deny");
        if offline() {
            command.arg("--offline");
        }
        run(command.args(["check", "--hide-inclusion-graph"]))
    }

    pub(crate) fn check_e2e(&self) -> Result<()> {
        println!("Running end-to-end tests...");
        self.ensure_npm_deps()?;
        if !offline() {
            run(Command::new(npx_program(self.os)).args([
                "--no-install",
                "--workspace",
                "plaatui-showcase",
                "playwright",
                "install",
                "--with-deps",
            ]))?;
        }

        let npm = npm_program(self.os);
        let mut plaatui = Command::new(npm);
        plaatui.args(["test", "--workspace", "plaatui-showcase"]);
        let mut bastiaan = Command::new(npm);
        bastiaan.args(["run", "test:e2e", "--workspace", "bastiaan"]);
        let target_dir = self
            .cargo_metadata()?
            .get("target_directory")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .context("cargo metadata has no target directory")?;
        // Server apps whose tests run against the debug build, named in the <NAME>_SERVER variable
        let server_job = |name: &'static str| {
            let mut build = Command::new("cargo");
            build.args(["build", "-p", name, "--locked"]);
            let mut test = Command::new(npm);
            test.args(["test", "--workspace", name]).env(
                format!("{}_SERVER", name.to_uppercase()),
                target_dir.join(format!("debug/{name}{}", env::consts::EXE_SUFFIX)),
            );
            Job::new(name, [build, test])
        };
        run_parallel(
            vec![
                Job::new("plaatui-showcase", [plaatui]),
                Job::new("bastiaan", [bastiaan]),
                server_job("plaatnotes"),
                server_job("plaat2fa"),
                server_job("plaatauth"),
            ],
            &self.log_dir("check-e2e"),
        )
    }

    pub(crate) fn check_macos_examples(&self) -> Result<()> {
        println!("Building macOS and iOS application examples...");
        let bob = self.build_bob()?;
        for (example, ios) in self.macos_examples()? {
            let mut command = Command::new(&bob);
            command.args(["build", "-C"]).arg(example);
            if ios {
                command.arg("--ios");
            }
            run(&mut command)?;
        }
        for app in self.installable_apps(true)? {
            if app.ios {
                run(Command::new(&bob)
                    .args(["build", "--ios", "-C"])
                    .arg(app.directory))?;
            }
        }
        Ok(())
    }

    /// The folders of the examples that bob builds, and whether they are iOS apps
    fn macos_examples(&self) -> Result<Vec<(PathBuf, bool)>> {
        let mut examples = Vec::new();
        for topic in fs::read_dir(self.root.join("examples/macos"))? {
            let topic = topic?;
            if !topic.file_type()?.is_dir() {
                continue;
            }
            let ios = topic.file_name().display().to_string().starts_with("ios");
            for example in fs::read_dir(topic.path())? {
                let example = example?.path();
                if example.join("bob.toml").is_file() || example.join("Cargo.toml").is_file() {
                    examples.push((example, ios));
                }
            }
        }
        examples.sort();
        Ok(examples)
    }

    // Builds the Android apps with bob, which check-rust tests
    pub(crate) fn check_android(&self) -> Result<()> {
        println!("Building Android apps...");
        let bob = self.build_bob()?;
        for app in self.bob_apps()? {
            run(Command::new(&bob).args(["build", "--time", "-C"]).arg(app))?;
        }
        Ok(())
    }

    /// Builds the workspace bob, a stale bob from PATH could build the apps differently.
    pub(crate) fn build_bob(&self) -> Result<PathBuf> {
        run(Command::new("cargo").args(["build", "--locked", "-p", "bob"]))?;
        self.cargo_metadata()?
            .get("target_directory")
            .and_then(Value::as_str)
            .map(|target| Path::new(target).join(format!("debug/bob{}", env::consts::EXE_SUFFIX)))
            .context("cargo metadata has no target directory")
    }

    /// The folders of the Android apps that bob builds.
    pub(crate) fn bob_apps(&self) -> Result<Vec<PathBuf>> {
        let mut apps = fs::read_dir(self.root.join("apps/android"))?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<Vec<_>, _>>()?;
        apps.retain(|app| app.join("bob.toml").is_file());
        apps.sort();
        Ok(apps)
    }

    // Builds the website, examples and games and runs the console toolchain tests, with a job for
    // each toolchain
    pub(crate) fn check_others(&self) -> Result<()> {
        self.ensure_npm_deps()?;
        let npm = npm_program(self.os);
        let mut web = vec![
            command(npm, ["run", "build", "--workspace", "bastiaan"]),
            command(npm, ["test", "--workspace", "bastiaan"]),
            command("sh", ["examples/windows/build.sh"]),
            command("sh", ["examples/macos/build.sh"]),
        ];
        // The console and Windows XP toolchains build with Unix shell scripts, so Windows only
        // builds the website and the examples
        if self.os == Os::Windows {
            return run_parallel(vec![Job::new("web", web)], &self.log_dir("check-others"));
        }
        web.push(command("bash", ["tools/nds-toolchain/build.sh", "test"]));

        let mut winxp = vec![winxp_cargo(
            "cargo",
            [
                "build",
                "--release",
                "--locked",
                "-p",
                "reversi",
                "-p",
                "bastiaan-desktop",
                "-p",
                "example-bcanvas-showcase",
                "-p",
                "winxp-runner",
                "--bin=reversi",
                "--bin=bastiaan-desktop",
                "--bin=example-bcanvas-showcase",
                "--bin=winxp-runner-agent",
            ],
        )];
        // The v86 guest integration for Windows XP
        let guest = "apps/web/bastiaan/winxp-image/guest/Cargo.toml";
        for (cargo, bins) in [
            (
                "cargo",
                ["v86agent", "v86setup", "confid", "v86gputest"].as_slice(),
            ),
            (
                "cargo-driver",
                ["v86mou", "v86tools", "v86vid", "v86disp"].as_slice(),
            ),
        ] {
            let mut command = winxp_cargo(
                cargo,
                ["clippy", "--release", "--locked", "--manifest-path", guest],
            );
            for bin in bins {
                command.args(["--bin", bin]);
            }
            winxp.push(command);
        }
        winxp.push(command(
            "cargo",
            [
                "test",
                "--locked",
                "--manifest-path",
                guest,
                "--lib",
                "--bin",
                "confid",
            ],
        ));

        let mut jobs = vec![Job::new("web-nds", web), Job::new("winxp", winxp)];
        for (console, examples) in [
            ("wii", ["triangles", "cube", "blocks", "canvas"].as_slice()),
            ("wiiu", ["triangle", "cube", "blocks"].as_slice()),
        ] {
            let cargo = self
                .root
                .join(format!("tools/{console}-toolchain/bin/cargo"));
            let console_cargo = |dir: &str| {
                let mut command = Command::new(&cargo);
                command
                    .args(["build", "--release", "--locked"])
                    .current_dir(dir)
                    .env_remove("RUSTUP_TOOLCHAIN");
                command
            };
            let mut commands = vec![command(
                "bash",
                [&format!("tools/{console}-toolchain/build.sh"), "test"],
            )];
            for example in examples {
                commands.push(command(
                    "make",
                    ["-C", &format!("examples/{console}/{example}/c")],
                ));
                commands.push(console_cargo(&format!("examples/{console}/{example}/rust")));
            }
            // The PlaatCraft port
            commands.push(console_cargo("games/plaatcraft"));
            jobs.push(Job::new(console, commands));
        }
        run_parallel(jobs, &self.log_dir("check-others"))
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

// The folder of the x64 MSVC tools, which holds clang_rt.asan_dynamic-x86_64.dll
fn msvc_asan_runtime_dir() -> Result<PathBuf> {
    let program_files = env::var_os("ProgramFiles(x86)").context("ProgramFiles(x86) is not set")?;
    let output = capture(
        Command::new(
            Path::new(&program_files).join("Microsoft Visual Studio/Installer/vswhere.exe"),
        )
        .args(["-latest", "-products", "*", "-property", "installationPath"]),
    )?;
    let vc = PathBuf::from(String::from_utf8(output.stdout)?.trim()).join("VC");
    let version =
        fs::read_to_string(vc.join("Auxiliary/Build/Microsoft.VCToolsVersion.default.txt"))
            .context("failed to read the MSVC tools version")?;
    Ok(vc
        .join("Tools/MSVC")
        .join(version.trim())
        .join("bin/Hostx64/x64"))
}

/// The host target triple of a rustc toolchain, like `+nightly`.
pub(crate) fn host_target(toolchain: &str) -> Result<String> {
    let output = capture(Command::new("rustc").args([toolchain, "-vV"]))?;
    String::from_utf8(output.stdout)?
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .map(str::to_owned)
        .context("rustc did not report its host target")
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

fn command<S: AsRef<std::ffi::OsStr>>(program: &str, args: impl IntoIterator<Item = S>) -> Command {
    let mut command = Command::new(program);
    command.args(args);
    command
}

// Cargo of the Windows XP toolchain, which picks its own Rust toolchain
fn winxp_cargo<'a>(cargo: &str, args: impl IntoIterator<Item = &'a str>) -> Command {
    let mut command = Command::new(format!("tools/winxp-toolchain/bin/{cargo}"));
    command.args(args).env_remove("RUSTUP_TOOLCHAIN");
    command
}

fn nextest_command() -> Command {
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
    command
}

fn workspace_nextest_command(excludes: &std::collections::BTreeSet<String>) -> Command {
    let mut command = nextest_command();
    command.args(["--all-features", "--workspace"]);
    add_excludes(&mut command, excludes);
    command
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
