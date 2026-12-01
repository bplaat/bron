#!/usr/bin/env -S cargo +nightly-2026-11-14 -Zscript
---
[package]
name = "winxp-toolchain"
edition = "2024"
---

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Builds the Windows XP toolchain in the repository target/winxp-toolchain/: copies the std
//! sources of the nightly Rust to src/rust-std/ and applies patches/rust-std/, fetches mingw-w64
//! and LLVM's compiler-rt builtins to src/ and builds them with clang into sysroot/, the C runtime
//! on XP's own msvcrt.dll.
//!
//! Usage: make.rs [command]...
//!   (none)          fetch, patch and build
//!   export-patches  write the commits in ../../target/winxp-toolchain/src/rust-std/ back to patches/rust-std/
//!   test            build test/rust/ and run it in Windows XP in QEMU
//!   clean           remove ../../target/winxp-toolchain/
//!   cargo <args>    build the toolchain, then run the nightly cargo for Windows XP with the patched
//!                   std, the toolchain's clang for cc-rs and LLVM's windres for winresource
//!   cargo-driver <args>
//!                   run the nightly cargo for Windows XP kernel drivers
//!   run [winxp-runner options] <program.exe> [arguments]
//!                   run a program in Windows XP in QEMU with winxp-runner, cargo's runner
//!   env             print the sh exports of the C toolchain for Windows XP, for
//!                   eval "$(tools/winxp-toolchain/make.rs env)"

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio, exit};
use std::time::SystemTime;
use std::{env, thread};

// The std sources come from this nightly's rust-src, they must match its compiler
const RUST_TOOLCHAIN: &str = "nightly-2026-11-14";
const MINGW_URL: &str = "https://github.com/mingw-w64/mingw-w64.git";
const MINGW_VERSION: &str = "v14.0.0";
const MINGW_COMMIT: &str = "9b3dd0125792fe94d16cacdc596dbd42fca1b369";
const LLVM_URL: &str = "https://github.com/llvm/llvm-project.git";
const LLVM_VERSION: &str = "llvmorg-23.1.3";
const LLVM_COMMIT: &str = "0d261d1ca552c95a8f007e061c787ac7132fbcbc";

/// The compiler-rt builtins for other systems and the unwinder, which panic=abort doesn't need
const SKIPPED_BUILTINS: &[&str] = &[
    "atomic",
    "crtbegin",
    "crtend",
    "emutls",
    "gcc_personality_v0",
    "os_version_check",
];
/// The bfloat16 builtins, built only when clang supports the type for this target
const BFLOAT16_BUILTINS: &[&str] = &[
    "extendbfsf2",
    "truncdfbf2",
    "truncsfbf2",
    "truncxfbf2",
    "trunctfbf2",
];

type Result<T = ()> = std::result::Result<T, String>;

struct Toolchain {
    dir: PathBuf,
    build_dir: PathBuf,
    src_dir: PathBuf,
    objects_dir: PathBuf,
    rust_dir: PathBuf,
    mingw_dir: PathBuf,
    llvm_dir: PathBuf,
    sysroot: PathBuf,
    /// The directory of the LLVM tools, empty when there is no clang
    llvm: PathBuf,
    /// lld's ld.lld
    lld: PathBuf,
}

/// The toolchain and target variables of the cargo build that runs make.rs run as its runner
const CARGO_ENV: &[&str] = &[
    "RUSTUP_TOOLCHAIN",
    "RUSTC",
    "RUSTC_WRAPPER",
    "RUSTC_WORKSPACE_WRAPPER",
    "CARGO_BUILD_TARGET",
    "CARGO_BUILD_BUILD_DIR",
    "CARGO_UNSTABLE_BUILD_STD",
    "CARGO_UNSTABLE_JSON_TARGET_SPEC",
];
/// The variables that make.rs cargo sets itself: the patched std sources and the C toolchain of
/// build scripts
const OWN_ENV: &[&str] = &[
    "__CARGO_TESTS_ONLY_SRC_ROOT",
    "CC_i686_winxp_windows_gnu",
    "CFLAGS_i686_winxp_windows_gnu",
    "AR_i686_winxp_windows_gnu",
    "RC",
];

fn main() -> ExitCode {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // Canonical, the C sources get their paths in __FILE__
    let build_dir = match fs::canonicalize(dir.join("../..")) {
        Ok(root) => root.join("target/winxp-toolchain"),
        Err(error) => {
            eprintln!("\x1b[1;31m[toolchain]\x1b[0m can't find the repository: {error}");
            return ExitCode::FAILURE;
        }
    };
    let src_dir = build_dir.join("src");
    let (llvm, lld) = find_llvm();
    let toolchain = Toolchain {
        objects_dir: build_dir.join("build"),
        rust_dir: src_dir.join("rust-std"),
        mingw_dir: src_dir.join("mingw-w64"),
        llvm_dir: src_dir.join("llvm"),
        sysroot: build_dir.join("sysroot"),
        llvm,
        lld,
        src_dir,
        build_dir,
        dir,
    };
    let mut args = env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() {
        args.push("all".to_owned());
    }
    for (index, command) in args.iter().enumerate() {
        // These commands take the rest of the arguments and exit with the status of what they run
        let rest = &args[index + 1..];
        let result = match command.as_str() {
            "cargo" => toolchain
                .cargo(rest)
                .and_then(|mut command| status(&mut command)),
            "cargo-driver" => toolchain
                .cargo_driver(rest)
                .and_then(|mut command| status(&mut command)),
            "run" => toolchain.run_program(rest),
            _ => {
                if let Err(error) = toolchain.run(command) {
                    eprintln!("\x1b[1;31m[toolchain]\x1b[0m {error}");
                    return ExitCode::FAILURE;
                }
                continue;
            }
        };
        match result {
            Ok(code) => exit(code),
            Err(error) => {
                eprintln!("\x1b[1;31m[toolchain]\x1b[0m {error}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

/// Finds LLVM and lld: Homebrew's on macOS, the newest /usr/lib/llvm-<version> of the distribution
/// or apt.llvm.org on Linux, else the ones on the PATH. Returns the directory of the LLVM tools and
/// ld.lld.
fn find_llvm() -> (PathBuf, PathBuf) {
    let has = |dir: &PathBuf, tool: &str| {
        dir.join(format!("{tool}{}", env::consts::EXE_SUFFIX))
            .is_file()
    };
    let mut versioned = fs::read_dir("/usr/lib")
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            let version = name.strip_prefix("llvm-")?.parse::<u32>().ok()?;
            Some((version, PathBuf::from(format!("/usr/lib/{name}/bin"))))
        })
        .collect::<Vec<_>>();
    versioned.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
    let path = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>();
    let llvm = brew_bin("llvm")
        .into_iter()
        .chain(versioned.into_iter().map(|(_, dir)| dir))
        .chain(path.clone())
        .find(|dir| has(dir, "clang"))
        .unwrap_or_default();
    let lld = brew_bin("lld")
        .into_iter()
        .chain([llvm.clone()])
        .chain(path)
        .find(|dir| has(dir, "ld.lld"))
        .map_or_else(
            || PathBuf::from("ld.lld"),
            |dir| dir.join(format!("ld.lld{}", env::consts::EXE_SUFFIX)),
        );
    (llvm, lld)
}

/// The bin directory of a Homebrew formula on macOS, where Apple's clang has no lld
fn brew_bin(formula: &str) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    // One formula at a time, brew answers that without loading itself
    let output = Command::new("brew")
        .args(["--prefix", formula])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| PathBuf::from(String::from_utf8_lossy(&output.stdout).trim()).join("bin"))
}

impl Toolchain {
    fn run(&self, command: &str) -> Result {
        match command {
            "all" => self.build(),
            "export-patches" => {
                let _lock = self.lock()?;
                self.export_patches()
            }
            "test" => {
                let manifest = self.dir.join("test/rust/Cargo.toml");
                let target_dir = self.objects_dir.join("test");
                run(&mut self.cargo(&[
                    "run".to_owned(),
                    "--release".to_owned(),
                    "--manifest-path".to_owned(),
                    manifest.display().to_string(),
                    "--target-dir".to_owned(),
                    target_dir.display().to_string(),
                    "--".to_owned(),
                    "one".to_owned(),
                    "two words".to_owned(),
                ])?)
            }
            "env" => {
                self.print_env();
                Ok(())
            }
            "clean" => {
                let _lock = self.lock()?;
                msg("Removing ../../target/winxp-toolchain/");
                remove_dir(&self.build_dir)
            }
            _ => Err(format!("Unknown command: {command}")),
        }
    }

    /// The nightly cargo for Windows XP: the target and build-std go in as arguments, not
    /// variables, so cargo's runner, a cargo script itself, builds for the host
    fn cargo(&self, args: &[String]) -> Result<Command> {
        self.build()?;
        let target = "i686-winxp-windows-gnu";
        let patched = fs::read_to_string(self.rust_dir.join(".patched"))
            .map_err(|error| format!("can't read the rust-std patch commit: {error}"))?;
        let windres = self.windres()?;
        let (mut command, trailing) = self.nightly_cargo("winxp", args);
        command
            .arg(config(
                "build.target",
                &toml_string(self.dir.join(format!("{target}.json"))),
            ))
            .args(["-Zbuild-std=std,panic_abort", "-Zjson-target-spec"])
            .arg(config(
                &format!("target.{target}.runner"),
                &format!(
                    "[\"cargo\", \"+{RUST_TOOLCHAIN}\", \"-Zscript\", {}, \"run\"]",
                    toml_string(self.dir.join("make.rs"))
                ),
            ))
            // Cargo doesn't notice changes to the std sources, the patch commit rebuilds std
            .arg(config(
                &format!("target.{target}.rustflags"),
                &format!(
                    "[\"-L\", {}, \"-C\", \"metadata={}\"]",
                    toml_string(format!("native={}", self.sysroot.join("lib").display())),
                    patched.trim()
                ),
            ))
            .env("__CARGO_TESTS_ONLY_SRC_ROOT", self.rust_dir.join("library"))
            // cc-rs build scripts compile C for the target with the toolchain's clang, winresource
            // compiles Windows resources with LLVM's windres
            .env("CC_i686_winxp_windows_gnu", self.llvm_tool("clang"))
            .env("CFLAGS_i686_winxp_windows_gnu", self.cc_flags().join(" "))
            .env("AR_i686_winxp_windows_gnu", self.llvm_tool("llvm-ar"))
            .env("RC", windres)
            .args(trailing);
        Ok(command)
    }

    /// The nightly cargo for Windows XP kernel drivers: the i686-winxp-windows-driver target builds
    /// core without SSE and links .sys files for the native subsystem. Drivers import from the
    /// kernel with raw-dylib, so they don't need the sysroot.
    fn cargo_driver(&self, args: &[String]) -> Result<Command> {
        let (mut command, trailing) = self.nightly_cargo("winxp-driver", args);
        command
            .arg(config(
                "build.target",
                &toml_string(self.dir.join("i686-winxp-windows-driver.json")),
            ))
            .args([
                "-Zbuild-std=core,compiler_builtins",
                "-Zbuild-std-features=compiler-builtins-mem",
                "-Zjson-target-spec",
            ])
            // core enables SSE for some SIMD functions, which soft-float targets warn about
            .arg(config("future-incompat-report.frequency", "\"never\""))
            .args(trailing);
        Ok(command)
    }

    /// The cargo of the pinned nightly, with its own build directory unless one is set
    fn nightly_cargo<'a>(&self, build_dir: &str, args: &'a [String]) -> (Command, &'a [String]) {
        // External Cargo subcommands such as Clippy only receive options after the subcommand.
        let end = args
            .iter()
            .position(|arg| arg == "--")
            .unwrap_or(args.len());
        let mut command = Command::new("cargo");
        command.arg(format!("+{RUST_TOOLCHAIN}")).args(&args[..end]);
        if env::var_os("CARGO_BUILD_BUILD_DIR").is_none() {
            let target_dir = self.build_dir.parent().expect("build dir is in target/");
            command.arg(config(
                "build.build-dir",
                &toml_string(target_dir.join("cargo-build").join(build_dir)),
            ));
        }
        (command, &args[end..])
    }

    /// Runs a Windows program in Windows XP in QEMU with winxp-runner, which it builds first with
    /// its agent for Windows XP, and returns its exit code
    fn run_program(&self, args: &[String]) -> Result<i32> {
        let target_dir = self.build_dir.parent().expect("build dir is in target/");
        let manifest = target_dir
            .parent()
            .expect("target/ is in the repository")
            .join("Cargo.toml");
        // Cargo runs this as the runner of a build for Windows XP, leave out its toolchain and target
        let mut host_cargo = Command::new("cargo");
        for var in CARGO_ENV.iter().chain(OWN_ENV) {
            host_cargo.env_remove(var);
        }
        run(host_cargo
            .args([
                "build",
                "-q",
                "--release",
                "-p",
                "winxp-runner",
                "--bin",
                "winxp-runner",
            ])
            .arg("--manifest-path")
            .arg(&manifest)
            .arg("--target-dir")
            .arg(target_dir))?;
        let mut agent = self.cargo(&[
            "build".to_owned(),
            "-q".to_owned(),
            "--release".to_owned(),
            "-p".to_owned(),
            "winxp-runner".to_owned(),
            "--bin".to_owned(),
            "winxp-runner-agent".to_owned(),
            "--manifest-path".to_owned(),
            manifest.display().to_string(),
            "--target-dir".to_owned(),
            target_dir.display().to_string(),
        ])?;
        for var in CARGO_ENV {
            agent.env_remove(var);
        }
        run(&mut agent)?;
        let mut runner = Command::new(
            target_dir.join(format!("release/winxp-runner{}", env::consts::EXE_SUFFIX)),
        );
        for var in CARGO_ENV.iter().chain(OWN_ENV) {
            runner.env_remove(var);
        }
        status(runner.args(args))
    }

    /// Prints the C toolchain for Windows XP as sh exports, without building it
    fn print_env(&self) {
        let llvm = if self.llvm.as_os_str().is_empty() {
            String::new()
        } else {
            format!("{}{}", self.llvm.display(), std::path::MAIN_SEPARATOR)
        };
        let clang = format!(
            "{} {}",
            self.llvm_tool("clang").display(),
            self.cc_flags().join(" ")
        );
        let windres = format!(
            "{} --target=pe-i386",
            self.llvm_tool("llvm-windres").display()
        );
        let lld = self.lld.display().to_string();
        for (name, value) in [
            ("LLVM", llvm.as_str()),
            ("LLD", &lld),
            ("CC", &clang),
            ("AR", &self.llvm_tool("llvm-ar").display().to_string()),
            (
                "RANLIB",
                &self.llvm_tool("llvm-ranlib").display().to_string(),
            ),
            ("WINDRES", &windres),
            ("STRIP", &self.llvm_tool("llvm-strip").display().to_string()),
            ("LD", &lld),
        ] {
            println!("export {name}='{}'", value.replace('\'', "'\\''"));
        }
    }

    /// The C compiler flags for Windows XP: clang with the toolchain's mingw-w64 sysroot, linking
    /// with lld and compiler-rt for subsystem 5.01
    fn cc_flags(&self) -> Vec<String> {
        vec![
            "--target=i686-w64-mingw32".to_owned(),
            format!("--sysroot={}", self.sysroot.display()),
            format!("-resource-dir={}", self.build_dir.join("clang").display()),
            "-march=pentium4".to_owned(),
            "-Qunused-arguments".to_owned(),
            "-fuse-ld=lld".to_owned(),
            format!("--ld-path={}", self.lld.display()),
            "-rtlib=compiler-rt".to_owned(),
            "-unwindlib=none".to_owned(),
            "-Wl,--major-os-version=5,--minor-os-version=1,--major-subsystem-version=5,--minor-subsystem-version=1"
                .to_owned(),
        ]
    }

    /// LLVM's windres named for the target, which it then compiles for: winresource only takes a
    /// program, without arguments
    fn windres(&self) -> Result<PathBuf> {
        let _lock = self.lock()?;
        let bin_dir = self.build_dir.join("bin");
        create_dir(&bin_dir)?;
        let windres = bin_dir.join(format!(
            "i686-w64-mingw32-windres{}",
            env::consts::EXE_SUFFIX
        ));
        let target = self.llvm_tool("llvm-windres");
        if fs::read_link(&windres).ok() != Some(target.clone())
            && !(cfg!(windows) && windres.exists())
        {
            link(&target, &windres)?;
        }
        Ok(windres)
    }

    fn build(&self) -> Result {
        let _lock = self.lock()?;
        self.fetch()?;
        self.patch("rust-std")?;
        self.build_mingw()?;
        self.build_libraries()
    }

    /// Waits for other builds of the toolchain, the lock is released when it's dropped
    fn lock(&self) -> Result<File> {
        let path = self.build_dir.with_extension("lock");
        create_dir(path.parent().expect("lock is in target/"))?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|error| format!("can't open {}: {error}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(TryLockError::WouldBlock) => {
                msg("Waiting for another build");
                file.lock()
                    .map(|()| file)
                    .map_err(|error| format!("can't lock {}: {error}", path.display()))
            }
            Err(TryLockError::Error(error)) => {
                Err(format!("can't lock {}: {error}", path.display()))
            }
        }
    }

    fn fetch(&self) -> Result {
        thread::scope(|scope| {
            let mingw = scope.spawn(|| {
                self.clone_repo(
                    MINGW_URL,
                    MINGW_VERSION,
                    MINGW_COMMIT,
                    &self.mingw_dir,
                    &["/mingw-w64-headers/", "/mingw-w64-crt/"],
                )
            });
            let llvm = scope.spawn(|| {
                self.clone_repo(
                    LLVM_URL,
                    LLVM_VERSION,
                    LLVM_COMMIT,
                    &self.llvm_dir,
                    &["/compiler-rt/lib/builtins/"],
                )
            });
            let rust = scope.spawn(|| self.copy_rust());
            let results = [mingw, llvm, rust].map(|handle| handle.join().expect("fetch thread"));
            if results.iter().any(Result::is_err) {
                for error in results.iter().filter_map(|result| result.as_ref().err()) {
                    eprintln!("\x1b[1;31m[toolchain]\x1b[0m {error}");
                }
                return Err("Failed to fetch the Windows XP toolchain dependencies".to_owned());
            }
            Ok(())
        })
    }

    /// Clones a tag of a repo to dir (unless present) and verifies its commit, only the given
    /// paths are checked out
    fn clone_repo(
        &self,
        url: &str,
        version: &str,
        commit: &str,
        dir: &Path,
        paths: &[&str],
    ) -> Result {
        if dir.is_dir() {
            return Ok(());
        }
        msg(&format!("Cloning {url} {version}"));
        let part = with_suffix(dir, ".part");
        _ = fs::remove_dir_all(&part);
        create_dir(&self.src_dir)?;
        let output = Command::new("git")
            .args([
                "-c",
                "advice.detachedHead=false",
                "clone",
                "--config",
                "core.autocrlf=false",
                "-q",
                "--depth",
                "1",
                "--branch",
            ])
            .arg(version)
            .args(["--filter=blob:none", "--sparse", url])
            .arg(&part)
            .output()
            .map_err(|error| format!("can't run git: {error}"))?;
        // Annotated release tags make git warn that the tag "is not a commit", which it is
        for line in String::from_utf8_lossy(&output.stderr).lines() {
            if !line.contains("is not a commit") {
                eprintln!("{line}");
            }
        }
        run(Command::new("git")
            .arg("-C")
            .arg(&part)
            .args(["sparse-checkout", "set", "--no-cone"])
            .args(paths))?;
        if git_output(&part, &["rev-parse", "HEAD"])? != commit {
            return Err(format!("Unexpected commit for {url} {version}"));
        }
        rename(&part, dir)
    }

    /// Copies the std sources of the nightly into a repo, its rust-src matches its compiler
    fn copy_rust(&self) -> Result {
        if self.rust_dir.is_dir() {
            return Ok(());
        }
        msg(&format!("Copying the std sources of Rust {RUST_TOOLCHAIN}"));
        run(Command::new("rustup")
            .args([
                "-q",
                "toolchain",
                "install",
                "--profile",
                "minimal",
                "-c",
                "rust-src",
                RUST_TOOLCHAIN,
            ])
            .stdout(Stdio::null()))
        .map_err(|_| format!("Failed to install Rust {RUST_TOOLCHAIN}"))?;
        let sysroot = capture(Command::new("rustc").args([
            &format!("+{RUST_TOOLCHAIN}"),
            "--print",
            "sysroot",
        ]))?;
        let part = with_suffix(&self.rust_dir, ".part");
        _ = fs::remove_dir_all(&part);
        create_dir(&part)?;
        copy_dir(
            &Path::new(sysroot.trim()).join("lib/rustlib/src/rust/library"),
            &part.join("library"),
        )?;
        run(Command::new("git")
            .arg("-C")
            .arg(&part)
            .args(["init", "-q"]))?;
        run(Command::new("git").arg("-C").arg(&part).args(["add", "-A"]))?;
        run(Command::new("git")
            .arg("-C")
            .arg(&part)
            .args([
                "-c",
                "user.name=winxp-toolchain",
                "-c",
                "user.email=winxp-toolchain@localhost",
            ])
            .args([
                "commit",
                "-q",
                "-m",
                &format!("Rust {RUST_TOOLCHAIN} std sources"),
            ]))?;
        rename(&part, &self.rust_dir)
    }

    /// Applies the patches of a repo as commits on top of its upstream commit, again when they
    /// changed
    fn patch(&self, name: &str) -> Result {
        let dir = self.src_dir.join(name);
        let patched = dir.join(".patched");
        let patches_dir = self.dir.join("patches").join(name);
        if !outdated(&patched, &[&patches_dir])? {
            return Ok(());
        }
        // Applying resets ../../target/winxp-toolchain/src/<name>/, so stop when it has work that
        // isn't exported yet
        let applied = fs::read_to_string(&patched).unwrap_or_default();
        if !applied.is_empty()
            && (!git_output(&dir, &["status", "--porcelain", "--untracked-files=no"])?.is_empty()
                || git_output(&dir, &["rev-parse", "HEAD"])? != applied.trim())
        {
            return Err(format!(
                "../../target/winxp-toolchain/src/{name}/ has changes that aren't in patches/{name}/, run \
                 ./make.rs export-patches or remove ../../target/winxp-toolchain/src/{name}/"
            ));
        }
        msg(&format!("Applying {name} patches"));
        // git am keeps the authors of the patches, but needs a committer identity
        if git_output(&dir, &["config", "user.email"])
            .unwrap_or_default()
            .is_empty()
        {
            git(&dir, &["config", "user.name", "winxp-toolchain"])?;
            git(&dir, &["config", "user.email", "winxp-toolchain@localhost"])?;
        }
        git(&dir, &["config", "commit.gpgsign", "false"])?;
        if git_output(&dir, &["rev-parse", "-q", "--verify", "upstream"]).is_err() {
            git(&dir, &["tag", "upstream"])?;
        }
        _ = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["am", "--abort"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        git(&dir, &["reset", "-q", "--hard", "upstream"])?;
        let applied = run(Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["am", "-q", "--keep-cr", "--whitespace=nowarn"])
            .args(patches_in(&patches_dir)?));
        if applied.is_err() {
            _ = git(&dir, &["am", "--abort"]);
            _ = fs::remove_file(&patched);
            return Err(format!("Failed to apply the {name} patches"));
        }
        write(
            &patched,
            &format!("{}\n", git_output(&dir, &["rev-parse", "HEAD"])?),
        )
    }

    fn export_patches(&self) -> Result {
        if !self.rust_dir.join(".git").is_dir() {
            return Err("No patched rust-std, run ./make.rs first".to_owned());
        }
        let patches_dir = self.dir.join("patches/rust-std");
        for patch in patches_in(&patches_dir)? {
            fs::remove_file(&patch)
                .map_err(|error| format!("can't remove {}: {error}", patch.display()))?;
        }
        run(Command::new("git")
            .arg("-C")
            .arg(&self.rust_dir)
            .args([
                "format-patch",
                "-q",
                "--no-numbered",
                "--zero-commit",
                "--no-signature",
                "-o",
            ])
            .arg(&patches_dir)
            .arg("upstream..HEAD"))?;
        write(
            &self.rust_dir.join(".patched"),
            &format!("{}\n", git_output(&self.rust_dir, &["rev-parse", "HEAD"])?),
        )?;
        let count = git_output(&self.rust_dir, &["rev-list", "--count", "upstream..HEAD"])?;
        msg(&format!("Exported {count} rust-std patches"));
        Ok(())
    }

    fn llvm_tool(&self, name: &str) -> PathBuf {
        self.llvm.join(format!("{name}{}", env::consts::EXE_SUFFIX))
    }

    /// Windows XP runs on a Pentium 4 or newer, everything is optimized for size like the Rust
    /// programs. clang finds the mingw-w64 headers and libraries in the sysroot and compiler-rt in
    /// the resource directory next to it.
    fn xp_cflags(&self) -> Vec<String> {
        vec![
            "--target=i686-w64-mingw32".to_owned(),
            format!("--sysroot={}", self.sysroot.display()),
            format!("-resource-dir={}", self.build_dir.join("clang").display()),
            "-march=pentium4".to_owned(),
            "-Os".to_owned(),
        ]
    }

    /// The mingw-w64 headers for Windows XP and its C runtime on msvcrt.dll, with the import
    /// libraries of the system DLLs
    fn build_mingw(&self) -> Result {
        // The resource directory of the toolchain has clang's own headers, like its intrinsics
        let resource_dir =
            capture(Command::new(self.llvm_tool("clang")).arg("-print-resource-dir"))?;
        create_dir(&self.build_dir.join("clang"))?;
        link(
            &Path::new(resource_dir.trim()).join("include"),
            &self.build_dir.join("clang/include"),
        )?;
        let built_marker = self.sysroot.join("lib/.mingw-built");
        if self.sysroot.join("lib/crt2.o").is_file()
            && !outdated(&built_marker, &[&self.dir.join("make.rs")])?
        {
            return Ok(());
        }
        msg("Building mingw-w64");
        let objects_dir = self.objects_dir.join("mingw-w64");
        for dir in [
            &objects_dir,
            &self.sysroot.join("include"),
            &self.sysroot.join("lib"),
        ] {
            remove_dir(dir)?;
        }
        let headers_dir = objects_dir.join("headers");
        let crt_dir = objects_dir.join("crt");
        create_dir(&headers_dir)?;
        create_dir(&crt_dir)?;
        let prefix = format!("--prefix={}", self.sysroot.display());

        run(Command::new("sh")
            .current_dir(&headers_dir)
            .arg(self.mingw_dir.join("mingw-w64-headers/configure"))
            .args(["-q", "--host=i686-w64-mingw32", &prefix])
            .args([
                "--with-default-win32-winnt=0x501",
                "--with-default-msvcrt=msvcrt",
            ])
            .stdout(Stdio::null()))
        .and_then(|()| {
            run(Command::new("make")
                .current_dir(&headers_dir)
                .args(["-s", "install"])
                .stdout(Stdio::null()))
        })
        .map_err(|_| "Failed to build the mingw-w64 headers".to_owned())?;

        let log_path = objects_dir.join("crt.log");
        let log = File::create(&log_path)
            .map_err(|error| format!("can't create {}: {error}", log_path.display()))?;
        let cc = format!(
            "{} {}",
            self.llvm_tool("clang").display(),
            self.xp_cflags().join(" ")
        );
        let built = run(Command::new("sh")
            .current_dir(&crt_dir)
            .arg(self.mingw_dir.join("mingw-w64-crt/configure"))
            .args([
                "-q",
                "--host=i686-w64-mingw32",
                &prefix,
                "--with-default-msvcrt=msvcrt",
            ])
            .args([
                "--enable-lib32",
                "--disable-lib64",
                "--disable-libarm32",
                "--disable-libarm64",
            ])
            .arg(format!("CC={cc}"))
            .arg(format!("AR={}", self.llvm_tool("llvm-ar").display()))
            .arg(format!(
                "RANLIB={}",
                self.llvm_tool("llvm-ranlib").display()
            ))
            .arg(format!(
                "DLLTOOL={}",
                self.llvm_tool("llvm-dlltool").display()
            ))
            .arg("CFLAGS=")
            .stdout(clone_file(&log)?)
            .stderr(clone_file(&log)?))
        .and_then(|()| {
            run(Command::new("make")
                .current_dir(&crt_dir)
                .args(["-s", &format!("-j{}", jobs()), "install"])
                .stdout(clone_file(&log)?)
                .stderr(clone_file(&log)?))
        });
        if built.is_err() {
            let log = fs::read_to_string(&log_path).unwrap_or_default();
            let lines = log.lines().collect::<Vec<_>>();
            eprintln!("{}", lines[lines.len().saturating_sub(20)..].join("\n"));
            return Err("Failed to build the mingw-w64 C runtime".to_owned());
        }
        write(&built_marker, "")
    }

    fn build_libraries(&self) -> Result {
        let library = self.sysroot.join("lib/libclang_rt.builtins.a");
        if !outdated(
            &library,
            &[&self.sysroot.join("lib/crt2.o"), &self.dir.join("make.rs")],
        )? {
            return Ok(());
        }
        let builtins = self.llvm_dir.join("compiler-rt/lib/builtins");
        let has_bfloat16 = self.has_bfloat16()?;
        // The generic builtins, the x86 ones replace those with the same name: the assembly ones
        // go after them, the C ones, like fp_mode.c, take their place. Both would compile to the
        // same object.
        let mut sources = Vec::new();
        for source in sorted_files(&builtins, "c")? {
            let name = file_stem(&source);
            if SKIPPED_BUILTINS.contains(&name.as_str())
                || (!has_bfloat16 && BFLOAT16_BUILTINS.contains(&name.as_str()))
                || builtins.join(format!("i386/{name}.S")).exists()
            {
                continue;
            }
            let x86 = builtins.join(format!("i386/{name}.c"));
            sources.push(if x86.exists() { x86 } else { source });
        }
        sources.extend(sorted_files(&builtins.join("i386"), "S")?);
        self.build_archive("libclang_rt.builtins.a", &self.xp_cflags(), &sources)?;
        // clang looks for its runtime library in its resource directory
        let runtime_dir = self.build_dir.join("clang/lib/i686-w64-windows-gnu");
        create_dir(&runtime_dir)?;
        link(
            Path::new("../../../sysroot/lib/libclang_rt.builtins.a"),
            &runtime_dir.join("libclang_rt.builtins.a"),
        )
    }

    /// Whether clang supports the __bf16 type for Windows XP, like compiler-rt checks
    fn has_bfloat16(&self) -> Result<bool> {
        create_dir(&self.objects_dir)?;
        let object = self.objects_dir.join("bfloat16.o");
        let mut child = Command::new(self.llvm_tool("clang"))
            .args(self.xp_cflags())
            .args(["-x", "c", "-c", "-o"])
            .arg(&object)
            .arg("-")
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("can't run clang: {error}"))?;
        child
            .stdin
            .take()
            .expect("stdin is piped")
            .write_all(b"__bf16 identity(__bf16 value) { return value; }\n")
            .map_err(|error| format!("can't write to clang: {error}"))?;
        let status = child
            .wait()
            .map_err(|error| format!("can't run clang: {error}"))?;
        _ = fs::remove_file(&object);
        Ok(status.success())
    }

    /// Compiles sources at the same time and archives them in the sysroot
    fn build_archive(&self, name: &str, flags: &[String], sources: &[PathBuf]) -> Result {
        let library = self.sysroot.join("lib").join(name);
        let objects_dir = self.objects_dir.join(name.trim_end_matches(".a"));
        msg(&format!("Building {name}"));
        remove_dir(&objects_dir)?;
        create_dir(&objects_dir)?;
        let objects = sources
            .iter()
            .map(|source| objects_dir.join(format!("{}.o", file_name(source))))
            .collect::<Vec<_>>();
        let children = sources
            .iter()
            .zip(&objects)
            .map(|(source, object)| {
                Command::new(self.llvm_tool("clang"))
                    .args(flags)
                    .arg("-c")
                    .arg(source)
                    .arg("-o")
                    .arg(object)
                    .spawn()
            })
            .collect::<Vec<_>>();
        let mut failed = false;
        for child in children {
            failed |= !child
                .and_then(|mut child| child.wait())
                .is_ok_and(|status| status.success());
        }
        if failed {
            return Err(format!("Failed to compile {name}"));
        }
        _ = fs::remove_file(&library);
        run(Command::new(self.llvm_tool("llvm-ar"))
            .arg("rcs")
            .arg(&library)
            .args(&objects))
    }
}

// MARK: Helpers

/// Prints progress to stderr, which keeps stdout to the cargo that make.rs cargo runs
fn msg(message: &str) {
    eprintln!("\x1b[1;34m[toolchain]\x1b[0m {message}");
}

fn jobs() -> usize {
    thread::available_parallelism().map_or(1, |jobs| jobs.get())
}

/// Runs a command and returns its exit code
fn status(command: &mut Command) -> Result<i32> {
    command
        .status()
        .map(|status| status.code().unwrap_or(1))
        .map_err(|error| format!("can't run {command:?}: {error}"))
}

/// A --config argument for cargo
fn config(key: &str, value: &str) -> String {
    format!("--config={key}={value}")
}

/// A TOML literal string, which has no escapes, like Windows paths need
fn toml_string(value: impl AsRef<std::ffi::OsStr>) -> String {
    format!("'{}'", value.as_ref().to_string_lossy())
}

fn run(command: &mut Command) -> Result {
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{command:?} failed with {status}")),
        Err(error) => Err(format!("can't run {command:?}: {error}")),
    }
}

fn capture(command: &mut Command) -> Result<String> {
    match command.stderr(Stdio::inherit()).output() {
        Ok(output) if output.status.success() => {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        }
        Ok(output) => Err(format!("{command:?} failed with {}", output.status)),
        Err(error) => Err(format!("can't run {command:?}: {error}")),
    }
}

fn git(dir: &Path, args: &[&str]) -> Result {
    run(Command::new("git").arg("-C").arg(dir).args(args))
}

/// The trimmed output of a git command, its errors are hidden
fn git_output(dir: &Path, args: &[&str]) -> Result<String> {
    match Command::new("git").arg("-C").arg(dir).args(args).output() {
        Ok(output) if output.status.success() => {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        }
        Ok(output) => Err(format!(
            "git {} failed with {}",
            args.join(" "),
            output.status
        )),
        Err(error) => Err(format!("can't run git: {error}")),
    }
}

/// True when target doesn't exist or any file under the paths changed after it
fn outdated(target: &Path, paths: &[&Path]) -> Result<bool> {
    let Ok(built) = fs::metadata(target).and_then(|metadata| metadata.modified()) else {
        return Ok(true);
    };
    for path in paths {
        if newest(path)?.is_some_and(|modified| modified > built) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The newest modification time of a path and everything under it
fn newest(path: &Path) -> Result<Option<SystemTime>> {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return Ok(None);
    };
    let mut newest = metadata.modified().ok();
    if metadata.is_dir() {
        for entry in
            fs::read_dir(path).map_err(|error| format!("can't read {}: {error}", path.display()))?
        {
            let entry = entry.map_err(|error| format!("can't read {}: {error}", path.display()))?;
            newest = newest.max(self::newest(&entry.path())?);
        }
    }
    Ok(newest)
}

/// The files with an extension in a directory, sorted like a shell glob
fn sorted_files(dir: &Path, extension: &str) -> Result<Vec<PathBuf>> {
    let mut files = fs::read_dir(dir)
        .map_err(|error| format!("can't read {}: {error}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == extension))
        .collect::<Vec<_>>();
    files.sort();
    Ok(files)
}

fn patches_in(dir: &Path) -> Result<Vec<PathBuf>> {
    sorted_files(dir, "patch")
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .expect("path has a file name")
        .to_string_lossy()
        .into_owned()
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .expect("path has a file name")
        .to_string_lossy()
        .into_owned()
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    path.with_file_name(format!("{}{suffix}", file_name(path)))
}

fn create_dir(dir: &Path) -> Result {
    fs::create_dir_all(dir).map_err(|error| format!("can't create {}: {error}", dir.display()))
}

fn remove_dir(dir: &Path) -> Result {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(format!("can't remove {}: {error}", dir.display()))
        }
        _ => Ok(()),
    }
}

fn write(path: &Path, contents: &str) -> Result {
    fs::write(path, contents).map_err(|error| format!("can't write {}: {error}", path.display()))
}

fn rename(from: &Path, to: &Path) -> Result {
    fs::rename(from, to)
        .map_err(|error| format!("can't move {} to {}: {error}", from.display(), to.display()))
}

fn clone_file(file: &File) -> Result<File> {
    file.try_clone()
        .map_err(|error| format!("can't share the log: {error}"))
}

/// Copies a directory recursively, with its symbolic links as links
fn copy_dir(from: &Path, to: &Path) -> Result {
    create_dir(to)?;
    for entry in
        fs::read_dir(from).map_err(|error| format!("can't read {}: {error}", from.display()))?
    {
        let entry = entry.map_err(|error| format!("can't read {}: {error}", from.display()))?;
        let (source, dest) = (entry.path(), to.join(entry.file_name()));
        let file_type = entry
            .file_type()
            .map_err(|error| format!("can't read {}: {error}", source.display()))?;
        if file_type.is_symlink() {
            let target = fs::read_link(&source)
                .map_err(|error| format!("can't read {}: {error}", source.display()))?;
            link(&target, &dest)?;
        } else if file_type.is_dir() {
            copy_dir(&source, &dest)?;
        } else {
            fs::copy(&source, &dest).map_err(|error| {
                format!(
                    "can't copy {} to {}: {error}",
                    source.display(),
                    dest.display()
                )
            })?;
        }
    }
    Ok(())
}

/// Makes link point to target, replacing what's there. Windows needs privileges for symbolic links,
/// so it gets a copy there.
fn link(target: &Path, link: &Path) -> Result {
    if fs::symlink_metadata(link).is_ok_and(|metadata| metadata.is_dir() && !metadata.is_symlink())
    {
        remove_dir(link)?;
    } else {
        _ = fs::remove_file(link);
    }
    #[cfg(unix)]
    let result = std::os::unix::fs::symlink(target, link);
    #[cfg(not(unix))]
    let result = {
        let source = link.parent().expect("link has a directory").join(target);
        if source.is_dir() {
            return copy_dir(&source, link);
        }
        fs::copy(&source, link).map(|_| ())
    };
    result.map_err(|error| {
        format!(
            "can't link {} to {}: {error}",
            link.display(),
            target.display()
        )
    })
}
