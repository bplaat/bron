#!/usr/bin/env -S cargo +nightly-2026-11-14 -Zscript
---
[package]
name = "wii-toolchain"
edition = "2024"
---

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Builds the Wii toolchain in the repository target/wii-toolchain/: fetches libogc, picolibc,
//! libdvm, fatfs-mod, gamecube-tools and LLVM's compiler-rt to src/, applies patches/libogc/,
//! patches/picolibc/ and patches/libdvm/ and builds libogc.a with the AESND DSP mixer, libdvm.a for
//! SD card files and libcompiler-rt.a in lib/, picolibc (the C library) in sysroot/ and elf2dol and
//! our crates/gxtexconv in bin/, intermediate files go to build/.
//! The C Makefiles and `make.rs cargo` run this before building a program.
//!
//! Usage: make.rs [command]... [cargo|run|env ...]
//!   (none)          fetch, patch and build
//!   std             prepare the patched Rust sources
//!   export-patches  write the commits in ../../target/wii-toolchain/src/<name>/ back to patches/<name>/
//!   test            build test/c and test/rust and run them headless in dolphin-runner
//!   dolphin         build Dolphin's core with patches/dolphin/ and runner/runner.cpp to
//!                   ../../target/wii-toolchain/bin/dolphin-runner
//!   clean           remove ../../target/wii-toolchain/
//!   cargo <args>    build the toolchain and run Cargo with the patched std for the Wii, the
//!                   remaining arguments go to Cargo
//!   run <program.elf> [Dolphin options]
//!                   convert a program to a .dol and start it in Dolphin, set DOLPHIN to use a
//!                   different Dolphin, the Cargo runner
//!   env             print the LLVM tools and the C compiler for the Wii as sh exports, for
//!                   eval "$(make.rs env)"

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::SystemTime;
use std::{env, thread};

const RUST_TOOLCHAIN: &str = "nightly-2026-11-14";

struct Repo {
    name: &'static str,
    url: &'static str,
    version: &'static str,
    commit: &'static str,
    /// When given, only these paths are checked out
    sparse: &'static [&'static str],
}

const LIBOGC: Repo = Repo {
    name: "libogc",
    url: "https://github.com/devkitPro/libogc.git",
    version: "v2.11.0",
    commit: "7a2c05b8d78cf3a5ae2606874ef3e4a117273bf9",
    sparse: &[],
};
const LIBDVM: Repo = Repo {
    name: "libdvm",
    url: "https://github.com/devkitPro/libdvm.git",
    version: "v2.1.0",
    commit: "3006b93714b2cac7e052dbc44903b3ef29d2965a",
    sparse: &[],
};
const FATFS: Repo = Repo {
    name: "fatfs",
    url: "https://github.com/devkitPro/fatfs-mod.git",
    version: "v0.15.3",
    commit: "6d3e8f89202223bf70e957357dd31405b17d1f95",
    sparse: &[],
};
const PICOLIBC: Repo = Repo {
    name: "picolibc",
    url: "https://github.com/picolibc/picolibc.git",
    version: "1.8.12",
    commit: "2ae376c6cdf4fef90ca2388ecf7a07457fa63cff",
    sparse: &[],
};
const TOOLS: Repo = Repo {
    name: "gamecube-tools",
    url: "https://github.com/devkitPro/gamecube-tools.git",
    version: "v1.0.7",
    commit: "3b7f914df771d4b779d88607ceed2ec9264ff93a",
    sparse: &[],
};
const COMPILER_RT: Repo = Repo {
    name: "compiler-rt",
    url: "https://github.com/llvm/llvm-project.git",
    version: "llvmorg-23.1.3",
    commit: "0d261d1ca552c95a8f007e061c787ac7132fbcbc",
    sparse: &["/compiler-rt/lib/builtins/"],
};
// Dolphin for runner/runner.cpp, cloned by the dolphin and test commands, with only the submodules
// its core needs, all its libraries are built from them. Fetch the pinned commit from master.
const DOLPHIN: Repo = Repo {
    name: "dolphin",
    url: "https://github.com/dolphin-emu/dolphin.git",
    version: "2fe162866282fa2806d62f69aa053315d750ab91",
    commit: "2fe162866282fa2806d62f69aa053315d750ab91",
    sparse: &[],
};
const DOLPHIN_SUBMODULES: &[&str] = &[
    "Externals/SFML/SFML",
    "Externals/bzip2/bzip2",
    "Externals/cpp-ipc/cpp-ipc",
    "Externals/cpp-optparse/cpp-optparse",
    "Externals/curl/curl",
    "Externals/enet/enet",
    "Externals/fmt/fmt",
    "Externals/glslang/glslang",
    "Externals/hidapi/hidapi-src",
    "Externals/imgui/imgui",
    "Externals/implot/implot",
    "Externals/libspng/libspng",
    "Externals/libusb/libusb",
    "Externals/lz4/lz4",
    "Externals/minizip-ng/minizip-ng",
    "Externals/pugixml/pugixml",
    "Externals/spirv_cross/SPIRV-Cross",
    "Externals/tinygltf/tinygltf",
    "Externals/watcher/watcher",
    "Externals/xxhash/xxHash",
    "Externals/zlib-ng/zlib-ng",
    "Externals/zstd/zstd",
];

// The parts of libogc we build, DVD, GameCube memory cards and the console are left out because
// the examples don't use them and most need newlib
const LIBOGC_SOURCES: &[&str] = &[
    // Startup, interrupts, exceptions, caches, the C library locks and file functions
    "libogc/argv.c",
    "libogc/cache.c",
    "libogc/decrementer.c",
    "libogc/exception.c",
    "libogc/getentropy.c",
    "libogc/irq.c",
    "libogc/lock.c",
    "libogc/sbrk.c",
    "libogc/system.c",
    "libogc/sys_report.c",
    "libogc/sys_state.c",
    "libogc/timesupp.c",
    "libogc/iosupport.c",
    "libogc/cache_asm.S",
    "libogc/decrementer_handler.S",
    "libogc/exception_handler.S",
    "libogc/irq_handler.S",
    "libogc/ogc_crt0.S",
    "libogc/system_asm.S",
    // Threads
    "libogc/cond.c",
    "libogc/lwp.c",
    "libogc/lwp_heap.c",
    "libogc/lwp_messages.c",
    "libogc/lwp_mutex.c",
    "libogc/lwp_objmgr.c",
    "libogc/lwp_priority.c",
    "libogc/lwp_queue.c",
    "libogc/lwp_sema.c",
    "libogc/lwp_stack.c",
    "libogc/lwp_threadq.c",
    "libogc/lwp_threads.c",
    "libogc/lwp_watchdog.c",
    "libogc/lwp_wkspace.c",
    "libogc/message.c",
    "libogc/mutex.c",
    "libogc/semaphore.c",
    "libogc/lwp_handler.S",
    // Video, GX graphics, matrix math and TPL textures
    "libogc/video.c",
    "libogc/gx.c",
    "libogc/gu.c",
    "libogc/tpl.c",
    "libogc/video_asm.S",
    "libogc/gu_psasm.S",
    "libogc/gu_ps_concat44.S",
    // IOS, the Wii system software, and serial ports for the GameCube controllers
    "libogc/conf.c",
    "libogc/es.c",
    "libogc/exi.c",
    "libogc/ios.c",
    "libogc/ipc.c",
    "libogc/isfs.c",
    "libogc/pad.c",
    "libogc/si.c",
    "libogc/stm.c",
    "libogc/usb.c",
    "libogc/wiilaunch.c",
    "libogc/network_wii.c",
    "libogc/network_common.c",
    "libogc/wiisd.c",
    // Official USB mouse and boot-keyboard drivers
    "libogc/usbmouse.c",
    "libwiikeyboard/usbkeyboard.c",
    // Audio, the DSP mixes the voices of AESND
    "libogc/audio.c",
    "libogc/dsp.c",
    "libaesnd/aesndlib.c",
    // Bluetooth stack and the Wii Remote library
    "lwbt/bte.c",
    "lwbt/btmemb.c",
    "lwbt/btmemr.c",
    "lwbt/btpbuf.c",
    "lwbt/hci.c",
    "lwbt/l2cap.c",
    "lwbt/physbusif.c",
    "wiiuse/classic.c",
    "wiiuse/dynamics.c",
    "wiiuse/events.c",
    "wiiuse/guitar_hero_3.c",
    "wiiuse/io.c",
    "wiiuse/io_wii.c",
    "wiiuse/ir.c",
    "wiiuse/motion_plus.c",
    "wiiuse/nunchuk.c",
    "wiiuse/speaker.c",
    "wiiuse/wiiboard.c",
    "wiiuse/wiiuse.c",
    "wiiuse/wpad.c",
];

// The compiler-rt builtins for what the PowerPC 750 can't do in instructions: 64-bit integer math
// and conversions between 64-bit integers and floats. C needs these, Rust has its own.
const COMPILER_RT_SOURCES: &[&str] = &[
    "ashldi3",
    "ashrdi3",
    "lshrdi3",
    "muldi3",
    "negdi2",
    "cmpdi2",
    "ucmpdi2",
    "mulodi4",
    "mulosi4",
    "divdi3",
    "moddi3",
    "divmoddi4",
    "udivdi3",
    "umoddi3",
    "udivmoddi4",
    "clzsi2",
    "clzdi2",
    "ctzsi2",
    "ctzdi2",
    "ffssi2",
    "ffsdi2",
    "popcountsi2",
    "popcountdi2",
    "paritysi2",
    "paritydi2",
    "bswapsi2",
    "bswapdi2",
    "fixsfdi",
    "fixunssfdi",
    "fixdfdi",
    "fixunsdfdi",
    "fixunssfsi",
    "fixunsdfsi",
    "floatdisf",
    "floatundisf",
    "floatdidf",
    "floatundidf",
    "floatunsisf",
    "floatunsidf",
    "powisf2",
    "powidf2",
];

const LIBDVM_SOURCES: &[&str] = &[
    "dvm_disc",
    "dvm_cache",
    "dvm_volume",
    "dvm_prober",
    "dvm_libogc",
    "fat_wrappers",
    "fat_driver",
];

type Result<T = ()> = std::result::Result<T, String>;

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match Toolchain::new().and_then(|mut toolchain| toolchain.run_args(&args)) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("\x1b[1;31m[toolchain]\x1b[0m {error}");
            ExitCode::FAILURE
        }
    }
}

struct Toolchain {
    dir: PathBuf,
    root_dir: PathBuf,
    build_dir: PathBuf,
    src_dir: PathBuf,
    obj_dir: PathBuf,
    lib_dir: PathBuf,
    bin_dir: PathBuf,
    sysroot: PathBuf,
    /// The directory of the LLVM tools with a trailing slash, or empty for the ones on the PATH
    llvm: String,
    /// ld.lld, a path or the one on the PATH
    lld: String,
    lock: Option<File>,
}

impl Toolchain {
    fn new() -> Result<Self> {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let root_dir = dir
            .ancestors()
            .nth(2)
            .ok_or("can't find the repository root")?
            .to_owned();
        let build_dir = root_dir.join("target/wii-toolchain");
        let (llvm, lld) = find_llvm();
        Ok(Self {
            src_dir: build_dir.join("src"),
            obj_dir: build_dir.join("build"),
            lib_dir: build_dir.join("lib"),
            bin_dir: build_dir.join("bin"),
            sysroot: build_dir.join("sysroot"),
            build_dir,
            root_dir,
            dir,
            llvm,
            lld,
            lock: None,
        })
    }

    /// Runs the commands, cargo, run and env take the remaining arguments
    fn run_args(&mut self, args: &[String]) -> Result<ExitCode> {
        if args.is_empty() {
            self.run("all")?;
        }
        for (index, arg) in args.iter().enumerate() {
            let rest = &args[index + 1..];
            match arg.as_str() {
                "cargo" => {
                    self.run("all")?;
                    self.run("std")?;
                    self.lock = None;
                    return status_code(self.cargo(rest).status());
                }
                "run" => return self.run_program(rest),
                "env" => {
                    self.print_env();
                    return Ok(ExitCode::SUCCESS);
                }
                command => self.run(command)?,
            }
        }
        Ok(ExitCode::SUCCESS)
    }

    fn run(&mut self, command: &str) -> Result {
        match command {
            "all" => {
                self.lock()?;
                self.fetch("all")?;
                self.patch(LIBOGC.name, LIBOGC.commit)?;
                self.patch(PICOLIBC.name, PICOLIBC.commit)?;
                self.patch(LIBDVM.name, LIBDVM.commit)?;
                self.build_picolibc()?;
                self.build_dsp_mixer()?;
                self.build_libraries()?;
                self.build_tools()?;
                self.write_env_mk()
            }
            "std" => {
                self.lock()?;
                self.copy_rust()?;
                self.patch("rust-std", "upstream")
            }
            "export-patches" => {
                self.lock()?;
                self.export_patches()
            }
            "test" => {
                self.lock = None;
                self.run_test()
            }
            "dolphin" => {
                self.lock()?;
                self.fetch("dolphin")?;
                self.build_dolphin()
            }
            "clean" => {
                self.lock()?;
                remove_dir(&self.build_dir)
            }
            _ => Err(format!("Unknown command: {command}")),
        }
    }

    fn repo_dir(&self, repo: &Repo) -> PathBuf {
        self.src_dir.join(repo.name)
    }

    fn llvm(&self, tool: &str) -> String {
        format!("{}{tool}", self.llvm)
    }

    // MARK: Cargo, run and env

    /// The C compiler flags for cc-rs build scripts and `make.rs env`: the Wii flags and picolibc
    fn cc_flags(&self) -> Vec<String> {
        let mut flags = [
            "--target=powerpc-none-eabi",
            "-mcpu=750",
            "-ffreestanding",
            "-nostdlibinc",
            "-ffunction-sections",
            "-fdata-sections",
            "-DGEKKO",
            "-DHW_RVL",
            "-D_DEFAULT_SOURCE",
            "-Os",
        ]
        .map(String::from)
        .to_vec();
        flags.push(include(&self.sysroot.join("include")));
        flags
    }

    /// Cargo with the patched std for the Wii: the target, the Wii's build profile, the linker
    /// script and native archives, the C compiler for cc-rs and make.rs run as the runner. The
    /// settings are --config arguments, so they don't reach other Cargo processes, like the runner.
    fn cargo(&self, args: &[impl AsRef<std::ffi::OsStr>]) -> Command {
        let toml_path = |path: &Path| format!("'{}'", path.display());
        let rust_std = self.src_dir.join("rust-std");
        // Cargo does not otherwise track edits to rust-src or these native link inputs
        let native_inputs = [
            self.dir.join("wii.ld"),
            self.lib_dir.join("libogc.a"),
            self.lib_dir.join("libdvm.a"),
            self.sysroot.join("lib/libc.a"),
            self.lib_dir.join("libcompiler-rt.a"),
        ];
        let native_hash = native_inputs.iter().fold(FNV_OFFSET, |hash, input| {
            fnv(hash, &fs::read(input).unwrap_or_default())
        });
        let patched = fs::read_to_string(rust_std.join(".patched")).unwrap_or_default();
        let mut rustflags = vec![
            format!("-Cmetadata={}-{native_hash:016x}", patched.trim()),
            format!("-Clink-arg=-T{}", self.dir.join("wii.ld").display()),
            "-Clink-arg=--undefined=_start".to_owned(),
            "-Clink-arg=--start-group".to_owned(),
        ];
        rustflags.extend(
            native_inputs[1..]
                .iter()
                .map(|input| format!("-Clink-arg={}", input.display())),
        );
        rustflags.push("-Clink-arg=--end-group".to_owned());
        let runner = [
            "cargo".to_owned(),
            format!("+{RUST_TOOLCHAIN}"),
            "-Zscript".to_owned(),
            self.dir.join("make.rs").display().to_string(),
            "run".to_owned(),
        ];
        let array = |items: &[String]| {
            let items = items
                .iter()
                .map(|item| format!("'{item}'"))
                .collect::<Vec<_>>();
            format!("[{}]", items.join(", "))
        };

        let mut configs = vec![
            format!(
                "build.target={}",
                toml_path(&self.dir.join("powerpc-nintendo-wii.json"))
            ),
            "unstable.build-std=['std', 'panic_abort']".to_owned(),
            "unstable.json-target-spec=true".to_owned(),
            // Unoptimized code is too slow for the console, optimize for size without LTO over
            // the workspace's profiles, its per-package opt-level overrides still apply. The build
            // scripts convert every texture, optimized that takes seconds instead of half a minute.
            "profile.dev.opt-level='s'".to_owned(),
            "profile.dev.panic='abort'".to_owned(),
            "profile.dev.build-override.opt-level=3".to_owned(),
            "profile.release.opt-level='s'".to_owned(),
            "profile.release.panic='abort'".to_owned(),
            "profile.release.lto=false".to_owned(),
            "profile.release.codegen-units=1".to_owned(),
            "profile.release.strip=false".to_owned(),
            "profile.release.build-override.opt-level=3".to_owned(),
            format!(
                "target.powerpc-nintendo-wii.rustflags={}",
                array(&rustflags)
            ),
            format!("target.powerpc-nintendo-wii.runner={}", array(&runner)),
        ];
        if env::var_os("CARGO_BUILD_BUILD_DIR").is_none() {
            configs.push(format!(
                "build.build-dir={}",
                toml_path(&self.root_dir.join("target/cargo-build/wii"))
            ));
        }

        let mut command = Command::new("cargo");
        let end = args
            .iter()
            .position(|arg| arg.as_ref() == "--")
            .unwrap_or(args.len());
        command.arg(format!("+{RUST_TOOLCHAIN}")).args(&args[..end]);
        for config in configs {
            command.arg("--config").arg(config);
        }
        command
            .args(&args[end..])
            // Flags from the environment would replace the Wii's
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env("__CARGO_TESTS_ONLY_SRC_ROOT", rust_std.join("library"))
            .env("CC_powerpc_nintendo_wii", self.llvm("clang"))
            .env("CFLAGS_powerpc_nintendo_wii", self.cc_flags().join(" "))
            .env("AR_powerpc_nintendo_wii", self.llvm("llvm-ar"));
        command
    }

    /// Converts a program to a .dol and starts it in Dolphin
    fn run_program(&self, args: &[String]) -> Result<ExitCode> {
        let Some((program, options)) = args.split_first() else {
            return Err("Usage: make.rs run <program.elf> [Dolphin options]...".to_owned());
        };
        let elf =
            fs::canonicalize(program).map_err(|error| format!("can't find {program}: {error}"))?;
        let dol = elf.with_extension("dol");
        run(Command::new(self.host_tool("elf2dol")).arg(&elf).arg(&dol))?;
        let dolphin = env::var_os("DOLPHIN").map_or_else(default_dolphin, PathBuf::from);
        status_code(
            Command::new(dolphin)
                .args(options)
                .arg(format!("--exec={}", dol.display()))
                .status(),
        )
    }

    fn print_env(&self) {
        let cc = format!("{}clang {}", self.llvm, self.cc_flags().join(" "));
        for (name, value) in [
            ("LLVM", self.llvm.as_str()),
            ("LLD", self.lld.as_str()),
            ("CC", cc.as_str()),
            ("AR", &self.llvm("llvm-ar")),
        ] {
            println!("export {name}='{value}'");
        }
    }

    fn host_tool(&self, name: &str) -> PathBuf {
        self.bin_dir
            .join(format!("{name}{}", env::consts::EXE_SUFFIX))
    }

    /// The LLVM tools for wii.mk, only written when they change
    fn write_env_mk(&self) -> Result {
        let env_mk = self.build_dir.join("env.mk");
        let contents = format!("LLVM := {}\nLLD := {}\n", self.llvm, self.lld);
        if fs::read_to_string(&env_mk).ok().as_deref() == Some(contents.as_str()) {
            return Ok(());
        }
        write(&env_mk, &contents)
    }

    /// The flags for code that runs on the Wii, which has a PowerPC 750 CPU and no OS, so no
    /// standard library from the host. All code is optimized for size, like the Rust examples
    /// (opt-level = "s").
    fn wii_cflags(&self) -> Vec<String> {
        let libogc = self.repo_dir(&LIBOGC);
        let mut flags = [
            "--target=powerpc-none-eabi",
            "-mcpu=750",
            "-ffreestanding",
            "-nostdlibinc",
            "-ffunction-sections",
            "-fdata-sections",
            "-DGEKKO",
            "-DHW_RVL",
            "-D_DEFAULT_SOURCE",
            "-Os",
            "-g",
        ]
        .map(String::from)
        .to_vec();
        flags.push(include(&self.sysroot.join("include")));
        for dir in [
            "gc",
            "gc/ogc",
            "gc/ipv4",
            "gc/netif",
            "gc/ogc/machine",
            "gc/bte",
            "gc/wiiuse",
        ] {
            flags.push(include(&libogc.join(dir)));
        }
        flags
    }

    // MARK: Fetch

    /// Fetches only the dependencies needed by this command, before any builds start
    fn fetch(&self, mode: &str) -> Result {
        let mut repos = Vec::new();
        if mode != "dolphin" {
            repos.extend([&LIBOGC, &PICOLIBC, &LIBDVM, &FATFS, &TOOLS, &COMPILER_RT]);
        }
        let results = thread::scope(|scope| {
            let mut handles = repos
                .into_iter()
                .map(|repo| scope.spawn(move || clone(repo, &self.repo_dir(repo))))
                .collect::<Vec<_>>();
            if mode != "all" {
                handles.push(scope.spawn(|| self.fetch_dolphin()));
            }
            handles
                .into_iter()
                .map(|handle| handle.join().expect("clone thread panicked"))
                .collect::<Vec<_>>()
        });
        let mut failed = false;
        for error in results.into_iter().filter_map(Result::err) {
            eprintln!("\x1b[1;31m[toolchain]\x1b[0m {error}");
            failed = true;
        }
        if failed {
            return Err("Failed to clone Wii toolchain dependencies".to_owned());
        }
        Ok(())
    }

    /// Publishes Dolphin only after its required submodules have finished cloning
    fn fetch_dolphin(&self) -> Result {
        let dir = self.repo_dir(&DOLPHIN);
        if dir.is_dir() {
            return Ok(());
        }
        let clone_dir = self.src_dir.join("dolphin.clone");
        clone(&DOLPHIN, &clone_dir)?;
        msg("Cloning Dolphin's submodules");
        run(git(&clone_dir)
            .args([
                "submodule",
                "update",
                "-q",
                "--init",
                "--depth",
                "1",
                "--jobs",
                "8",
            ])
            .args(DOLPHIN_SUBMODULES))
        .map_err(|_| "Failed to clone Dolphin's submodules".to_owned())?;
        rename(&clone_dir, &dir)
    }

    /// The standard library sources must match the compiler that builds them
    fn copy_rust(&self) -> Result {
        let rust_dir = self.src_dir.join("rust-std");
        // make.rs cargo runs this nightly, also when the Rust sources come from a cache
        let toolchains = capture(Command::new("rustup").args(["toolchain", "list"]))?;
        if !toolchains
            .lines()
            .any(|line| line.starts_with(&format!("{RUST_TOOLCHAIN}-")))
        {
            run(Command::new("rustup").args([
                "-q",
                "toolchain",
                "install",
                "--profile",
                "minimal",
                "-c",
                "rust-src",
                RUST_TOOLCHAIN,
            ]))?;
        }
        if rust_dir.is_dir() {
            let installed = fs::read_to_string(rust_dir.join(".toolchain")).unwrap_or_default();
            if installed.trim_end() != RUST_TOOLCHAIN {
                return Err(format!(
                    "Rust nightly changed, export any local Rust patches and remove {}",
                    rust_dir.display()
                ));
            }
            return Ok(());
        }
        msg(&format!("Copying the std sources of Rust {RUST_TOOLCHAIN}"));
        let part = self.src_dir.join("rust-std.part");
        remove_dir(&part)?;
        create_dir(&part)?;
        let sysroot = capture(Command::new("rustc").args([
            &format!("+{RUST_TOOLCHAIN}"),
            "--print",
            "sysroot",
        ]))?;
        copy_dir(
            &Path::new(sysroot.trim_end()).join("lib/rustlib/src/rust/library"),
            &part.join("library"),
        )?;
        run(git(&part).args(["init", "-q"]))?;
        run(git(&part).args(["add", "library"]))?;
        run(git(&part).args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "user.name=wii-toolchain",
            "-c",
            "user.email=wii-toolchain@localhost",
            "commit",
            "-q",
            "-m",
            &format!("Rust {RUST_TOOLCHAIN} std sources"),
        ]))?;
        run(git(&part).args(["tag", "upstream"]))?;
        write(&part.join(".toolchain"), &format!("{RUST_TOOLCHAIN}\n"))?;
        rename(&part, &rust_dir)
    }

    // MARK: Patches

    /// Applies the patches of a repo as commits on top of its upstream tag, again when they changed
    fn patch(&self, name: &str, commit: &str) -> Result {
        let dir = self.src_dir.join(name);
        let patches_dir = self.dir.join("patches").join(name);
        let patched = dir.join(".patched");
        if !outdated(&patched, &[&patches_dir]) {
            return Ok(());
        }
        // Applying resets ../../target/wii-toolchain/src/<name>/, so stop when it has work that
        // isn't exported yet
        let applied = fs::read_to_string(&patched).unwrap_or_default();
        if !applied.is_empty() {
            let status =
                capture(git(&dir).args(["status", "--porcelain", "--untracked-files=no"]))?;
            let head = capture(git(&dir).args(["rev-parse", "HEAD"]))?;
            if !status.is_empty() || head.trim_end() != applied.trim_end() {
                return Err(format!(
                    "../../target/wii-toolchain/src/{name}/ has changes that aren't in \
                     patches/{name}/, run ./make.rs export-patches or remove \
                     ../../target/wii-toolchain/src/{name}/"
                ));
            }
        }
        msg(&format!("Applying {name} patches"));
        // git am keeps the authors of the patches, but needs a committer identity
        let email = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["config", "user.email"])
            .output()
            .map(|output| output.stdout)
            .unwrap_or_default();
        if email.is_empty() {
            run(git(&dir).args(["config", "user.name", "wii-toolchain"]))?;
            run(git(&dir).args(["config", "user.email", "wii-toolchain@localhost"]))?;
        }
        run(git(&dir).args(["config", "commit.gpgsign", "false"]))?;
        run(git(&dir)
            .args(["tag", "-f", "upstream", commit])
            .stdout(Stdio::null()))?;
        // A patch that failed to apply leaves git am half done, start over
        _ = git(&dir)
            .args(["am", "--abort"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        run(git(&dir).args(["reset", "-q", "--hard", "upstream"]))?;
        let mut patches = files_in(&patches_dir)?
            .into_iter()
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "patch")
            })
            .collect::<Vec<_>>();
        patches.sort();
        if run(git(&dir)
            .args(["am", "-q", "--keep-cr", "--whitespace=nowarn"])
            .args(&patches))
        .is_err()
        {
            _ = git(&dir).args(["am", "--abort"]).status();
            _ = fs::remove_file(&patched);
            return Err(format!("Failed to apply the {name} patches"));
        }
        // Remembers the applied commit, so the check above sees new work
        write(&patched, &capture(git(&dir).args(["rev-parse", "HEAD"]))?)
    }

    /// Writes the commits on top of upstream back to patches/<name>/ for every patched repo
    fn export_patches(&self) -> Result {
        for name in ["libogc", "picolibc", "libdvm", "dolphin", "rust-std"] {
            let dir = self.src_dir.join(name);
            // Dolphin and the patched Rust sources are prepared on demand
            if matches!(name, "dolphin" | "rust-std") && !dir.is_dir() {
                continue;
            }
            if !dir.join(".git").is_dir() {
                return Err(format!("No patched {name}, run ./make.rs first"));
            }
            let patches_dir = self.dir.join("patches").join(name);
            for patch in files_in(&patches_dir)? {
                if patch
                    .extension()
                    .is_some_and(|extension| extension == "patch")
                {
                    remove_file(&patch)?;
                }
            }
            run(git(&dir)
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
                &dir.join(".patched"),
                &capture(git(&dir).args(["rev-parse", "HEAD"]))?,
            )?;
            let count = capture(git(&dir).args(["rev-list", "--count", "upstream..HEAD"]))?;
            msg(&format!("Exported {} {name} patches", count.trim_end()));
        }
        Ok(())
    }

    // MARK: Build

    /// Builds picolibc with meson and installs its headers and libc.a, which includes the math
    /// library, in ../../target/wii-toolchain/sysroot/
    fn build_picolibc(&self) -> Result {
        let picolibc = self.repo_dir(&PICOLIBC);
        // The sources are checked too, so edits in dev mode get built
        if !outdated(
            &self.sysroot.join("lib/libc.a"),
            &[
                &picolibc.join(".patched"),
                &picolibc.join("libc"),
                &picolibc.join("libm"),
                &picolibc.join("meson.build"),
                &self.dir.join("make.rs"),
            ],
        ) {
            return Ok(());
        }
        msg("Building picolibc");
        create_dir(&self.obj_dir)?;
        // Meson calls the 32-bit PowerPC CPU family ppc
        let cross_file = self.obj_dir.join("picolibc-cross.txt");
        let llvm = &self.llvm;
        write(
            &cross_file,
            &format!(
                "[binaries]
c = ['{llvm}clang', '--target=powerpc-none-eabi', '-mcpu=750', '-nostdlib']
c_ld = 'lld'
ar = '{llvm}llvm-ar'
nm = '{llvm}llvm-nm'
strip = '{llvm}llvm-strip'

[host_machine]
system = 'none'
cpu_family = 'ppc'
cpu = '750'
endian = 'big'

[properties]
skip_sanity_check = true
"
            ),
        )?;
        let objects_dir = self.obj_dir.join("picolibc");
        remove_dir(&objects_dir)?;
        remove_dir(&self.sysroot)?;
        // libogc starts the program and supplies errno from its own thread control block. The
        // minsize build type means -Oz with clang, -Os like everything else unrolls the copy loops.
        run(Command::new("meson")
            .arg("setup")
            .arg(&objects_dir)
            .arg(&picolibc)
            .arg("--cross-file")
            .arg(&cross_file)
            .arg("--prefix")
            .arg(&self.sysroot)
            .args([
                "--includedir",
                "include",
                "--libdir",
                "lib",
                "--buildtype",
                "plain",
                "-Dc_args=['-ffunction-sections', '-fdata-sections', '-DHW_RVL', '-Os', '-g']",
                "-Dmultilib=false",
                "-Dpicocrt=false",
                "-Dsemihost=false",
                "-Dtests=false",
                "-Dspecsdir=none",
                "-Dthread-local-storage=false",
                "-Derrno-function=__errno",
                "-Dposix-console=true",
                "-Dfast-bufio=true",
                "-Dstdio-exit-flush=true",
            ])
            .stdout(Stdio::null()))
        .map_err(|_| "Failed to configure picolibc".to_owned())?;
        run(Command::new("meson")
            .args(["install", "-C"])
            .arg(&objects_dir)
            .stdout(Stdio::null()))
        .map_err(|_| "Failed to build picolibc".to_owned())
    }

    /// Compiles sources at the same time and archives them to lib/
    fn build_archive(&self, library: &str, flags: &[String], sources: &[PathBuf]) -> Result {
        let objects_dir = self
            .obj_dir
            .join(library.strip_suffix(".a").unwrap_or(library));
        msg(&format!("Building {library}"));
        remove_dir(&objects_dir)?;
        create_dir(&objects_dir)?;
        create_dir(&self.lib_dir)?;
        let mut objects = Vec::new();
        let mut children = Vec::new();
        for source in sources {
            let parent = file_name(source.parent().expect("source has a directory"));
            let object = objects_dir.join(format!("{parent}_{}.o", file_name(source)));
            // Debug info has the working directory, the toolchain's like a build from its directory
            let mut command = Command::new(self.llvm("clang"));
            command.current_dir(&self.dir).args(flags);
            if source.extension().is_some_and(|extension| extension == "S") {
                command.arg("-D_LANGUAGE_ASSEMBLY");
            }
            children.push(spawn(command.arg("-c").arg(source).arg("-o").arg(&object)));
            objects.push(object);
        }
        if !wait_all(children) {
            return Err(format!("Failed to compile {library}"));
        }
        let archive = objects_dir.join("archive.a");
        run(Command::new(self.llvm("llvm-ar"))
            .arg("rcs")
            .arg(&archive)
            .args(&objects))?;
        rename(&archive, &self.lib_dir.join(library))
    }

    /// Assembles the AESND mixer for the DSP with gcdsptool from gamecube-tools, aesndlib.c
    /// includes it as a C array that the DSP loads its code from
    fn build_dsp_mixer(&self) -> Result {
        let tools = self.repo_dir(&TOOLS);
        let gcdsptool = self.host_tool("gcdsptool");
        let header = self.build_dir.join("include/aesnd_dsp_mixer_bin.h");
        let mixer = self.repo_dir(&LIBOGC).join("libaesnd/dspcode/dspmixer.s");
        if outdated(
            &gcdsptool,
            &[&tools.join("gdtool"), &tools.join("gdopcode")],
        ) {
            msg("Building gcdsptool");
            create_dir(&self.bin_dir)?;
            run(host_cxx()
                .current_dir(&self.dir)
                .args(["-O2", "-w"])
                .arg(format!("-DPACKAGE_VERSION=\"{}\"", TOOLS.version))
                .arg(include(&tools.join("gdopcode")))
                .arg(include(&tools.join("gdtool")))
                .arg(tools.join("gdtool/gdtool.cpp"))
                .args(
                    ["assemble", "disassemble", "opcodes"]
                        .map(|name| tools.join(format!("gdopcode/{name}.cpp"))),
                )
                .arg("-o")
                .arg(&gcdsptool))
            .map_err(|_| "Failed to build gcdsptool".to_owned())?;
        }
        if !outdated(&header, &[&gcdsptool, &mixer, &self.dir.join("make.rs")]) {
            return Ok(());
        }
        msg("Assembling the AESND DSP mixer");
        create_dir(header.parent().expect("header has a directory"))?;
        create_dir(&self.obj_dir)?;
        let binary = self.obj_dir.join("aesnd_dsp_mixer.bin");
        run(Command::new(&gcdsptool)
            .arg("-c")
            .arg(&mixer)
            .arg("-o")
            .arg(&binary)
            .stdout(Stdio::null()))
        .map_err(|_| "Failed to assemble the AESND DSP mixer".to_owned())?;
        // The DSP copies its code with DMA, which needs 32 byte alignment
        let mut source = String::from(
            "#include <gctypes.h>\nstatic const u8 aesnd_dsp_mixer_bin[] __attribute__((aligned(32))) = {\n",
        );
        for line in read(&binary)?.chunks(16) {
            let bytes = line
                .iter()
                .map(|byte| format!("0x{byte:02x},"))
                .collect::<Vec<_>>();
            source.push_str(&format!("    {}\n", bytes.join(" ")));
        }
        source.push_str(
            "};\nstatic const u32 aesnd_dsp_mixer_bin_size = sizeof(aesnd_dsp_mixer_bin);\n",
        );
        write(&header, &source)
    }

    fn build_libraries(&self) -> Result {
        let libogc = self.repo_dir(&LIBOGC);
        let libdvm = self.repo_dir(&LIBDVM);
        let fatfs = self.repo_dir(&FATFS);
        let make_rs = self.dir.join("make.rs");
        let libogc_a = self.lib_dir.join("libogc.a");
        // The libogc sources are checked too, so edits in dev mode get built
        if outdated(
            &libogc_a,
            &[
                &libogc.join(".patched"),
                &libogc.join("gc"),
                &libogc.join("libogc"),
                &libogc.join("libaesnd"),
                &libogc.join("libwiikeyboard"),
                &libogc.join("lwbt"),
                &libogc.join("wiiuse"),
                &self.build_dir.join("include"),
                &self.sysroot.join("lib/libc.a"),
                &make_rs,
            ],
        ) {
            let mut flags = self.wii_cflags();
            flags.extend(["-std=gnu17".to_owned(), "-fno-strict-aliasing".to_owned()]);
            flags.push(include(&libogc.join("libogc")));
            flags.push(include(&self.build_dir.join("include")));
            flags.extend(["-Wall", "-Wno-parentheses", "-Wno-unused"].map(String::from));
            let sources = LIBOGC_SOURCES
                .iter()
                .map(|source| libogc.join(source))
                .collect::<Vec<_>>();
            self.build_archive("libogc.a", &flags, &sources)?;
        }
        if outdated(&self.lib_dir.join("libcompiler-rt.a"), &[&make_rs]) {
            let mut flags = self.wii_cflags();
            flags.push("-std=gnu11".to_owned());
            let builtins = self.repo_dir(&COMPILER_RT).join("compiler-rt/lib/builtins");
            let sources = COMPILER_RT_SOURCES
                .iter()
                .map(|source| builtins.join(format!("{source}.c")))
                .collect::<Vec<_>>();
            self.build_archive("libcompiler-rt.a", &flags, &sources)?;
        }
        if outdated(
            &self.lib_dir.join("libdvm.a"),
            &[
                &libdvm.join(".patched"),
                &libdvm.join("source"),
                &libdvm.join("include"),
                &fatfs.join("source"),
                &libogc_a,
                &make_rs,
            ],
        ) {
            let mut flags = self.wii_cflags();
            flags.extend(["-std=gnu23", "-D__wii__", "-DLIBDVM_BUFFER_ALIGN=32"].map(String::from));
            flags.push(include(&libdvm.join("include")));
            flags.push(include(&fatfs.join("source")));
            flags.push(include(&libdvm.join("source")));
            let mut sources = LIBDVM_SOURCES
                .iter()
                .map(|source| libdvm.join(format!("source/{source}.c")))
                .collect::<Vec<_>>();
            sources
                .extend(["ff", "ffunicode"].map(|source| fatfs.join(format!("source/{source}.c"))));
            self.build_archive("libdvm.a", &flags, &sources)?;
        }
        Ok(())
    }

    /// Builds and stages the Cargo tools that run on the host.
    fn build_tools(&self) -> Result {
        let root = &self.root_dir;
        let tools = ["elf2dol", "gxtexconv"];
        let inputs = [
            self.dir.join("crates/elf2dol"),
            self.dir.join("crates/gxtexconv"),
            root.join("lib/graphics/image"),
            root.join("lib/data/deflate"),
            root.join("Cargo.toml"),
            root.join("Cargo.lock"),
            root.join("rust-toolchain.toml"),
            root.join(".cargo/config.toml"),
        ];
        let inputs = inputs.iter().map(PathBuf::as_path).collect::<Vec<_>>();
        if tools
            .iter()
            .all(|tool| !outdated(&self.host_tool(tool), &inputs))
        {
            return Ok(());
        }
        msg("Building elf2dol and gxtexconv");
        create_dir(&self.bin_dir)?;
        // Use the workspace toolchain and host target even when called from a cross build.
        let mut command = Command::new("cargo");
        for variable in [
            "RUSTUP_TOOLCHAIN",
            "RUSTC",
            "RUSTC_WRAPPER",
            "RUSTC_WORKSPACE_WRAPPER",
            "CARGO_ENCODED_RUSTFLAGS",
            "CARGO_BUILD_TARGET",
            "CARGO_BUILD_BUILD_DIR",
            "CARGO_UNSTABLE_BUILD_STD",
            "CARGO_UNSTABLE_JSON_TARGET_SPEC",
            "__CARGO_TESTS_ONLY_SRC_ROOT",
            "CARGO_PROFILE_RELEASE_OPT_LEVEL",
            "CARGO_PROFILE_RELEASE_PANIC",
            "CARGO_PROFILE_RELEASE_LTO",
            "CARGO_PROFILE_RELEASE_CODEGEN_UNITS",
            "CARGO_PROFILE_RELEASE_STRIP",
            "CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_OPT_LEVEL",
        ] {
            command.env_remove(variable);
        }
        run(command
            .args([
                "build",
                "-q",
                "--release",
                "--locked",
                "-p",
                "elf2dol",
                "-p",
                "gxtexconv",
                "--manifest-path",
            ])
            .arg(root.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(root.join("target")))?;
        for tool in tools {
            let program = self.host_tool(tool);
            let staged = program.with_extension("part");
            copy(
                &root
                    .join("target/release")
                    .join(program.file_name().expect("tool has a name")),
                &staged,
            )?;
            // Cargo may reuse an executable older than one of the checked inputs.
            File::options()
                .write(true)
                .open(&staged)
                .and_then(|file| file.set_modified(SystemTime::now()))
                .map_err(|error| format!("can't update {}: {error}", staged.display()))?;
            rename(&staged, &program)?;
        }
        Ok(())
    }

    /// Builds Dolphin's core without its user interfaces, JIT (a generic build has only the
    /// interpreters), GPU video backends, sound output, controllers and network services, and
    /// runner/runner.cpp on it, which plays a program headless and takes screenshots
    fn build_dolphin(&self) -> Result {
        if Command::new("cmake")
            .arg("--version")
            .stdout(Stdio::null())
            .status()
            .is_err()
        {
            return Err("Install cmake and ninja to build Dolphin".to_owned());
        }
        self.patch(DOLPHIN.name, DOLPHIN.commit)?;
        let objects_dir = self.obj_dir.join("dolphin");
        let log = self.obj_dir.join("dolphin.log");
        // Their output goes to a log, which is shown when they fail
        create_dir(&self.obj_dir)?;
        if !objects_dir.join("build.ninja").is_file() {
            let mut command = Command::new("cmake");
            command
                .arg("-S")
                .arg(self.repo_dir(&DOLPHIN))
                .arg("-B")
                .arg(&objects_dir)
                .args(["-G", "Ninja"])
                .args(
                    [
                        "CMAKE_BUILD_TYPE=Release",
                        "USE_SYSTEM_LIBS=OFF",
                        "ENABLE_GENERIC=ON",
                        "ENABLE_HEADLESS=ON",
                        "ENABLE_QT=OFF",
                        "ENABLE_NOGUI=OFF",
                        "ENABLE_CLI_TOOL=OFF",
                        "ENABLE_TESTS=OFF",
                        "ENABLE_VULKAN=OFF",
                        "ENABLE_X11=OFF",
                        "ENABLE_EGL=OFF",
                        "ENABLE_EVDEV=OFF",
                        "ENABLE_HWDB=OFF",
                        "ENABLE_SDL=OFF",
                        "ENABLE_CUBEB=OFF",
                        "ENABLE_ALSA=OFF",
                        "ENABLE_PULSEAUDIO=OFF",
                        "ENABLE_LLVM=OFF",
                        "USE_UPNP=OFF",
                        "USE_DISCORD_PRESENCE=OFF",
                        "USE_MGBA=OFF",
                        "USE_RETRO_ACHIEVEMENTS=OFF",
                        "ENABLE_AUTOUPDATE=OFF",
                        "ENABLE_ANALYTICS=OFF",
                        "ENCODE_FRAMEDUMPS=OFF",
                        "MACOS_CODE_SIGNING=OFF",
                        "USE_BUNDLED_MOLTENVK=OFF",
                    ]
                    .map(|option| format!("-D{option}")),
                )
                .arg(format!(
                    "-DDOLPHIN_RUNNER_SOURCE={}",
                    self.dir.join("runner/runner.cpp").display()
                ));
            // Its bundled curl uses functions of the current macOS SDK, the runner only runs here
            if cfg!(target_os = "macos") {
                let version = capture(Command::new("sw_vers").arg("-productVersion"))?;
                command.arg(format!(
                    "-DCMAKE_OSX_DEPLOYMENT_TARGET={}",
                    version.trim_end()
                ));
            }
            run_logged(&mut command, &log, None)
                .map_err(|_| "Failed to configure Dolphin".to_owned())?;
        }
        msg("Building Dolphin");
        run_logged(
            Command::new("ninja")
                .arg("-C")
                .arg(&objects_dir)
                .arg("dolphin-runner"),
            &log,
            Some(50),
        )
        .map_err(|_| "Failed to build Dolphin".to_owned())?;
        create_dir(&self.bin_dir)?;
        let runner = self.bin_dir.join("dolphin-runner");
        _ = fs::remove_file(&runner);
        copy(&objects_dir.join("Binaries/dolphin-runner"), &runner)
    }

    // MARK: Test

    /// Builds the C and Rust guest suites and uses the debug UART to report their results.
    /// Releases the lock before make and make.rs cargo build the toolchain.
    fn run_test(&mut self) -> Result {
        self.lock()?;
        self.fetch("test")?;
        self.build_dolphin()?;
        self.run("all")?;
        self.lock = None;

        let test_dir = self.dir.join("test");
        run(Command::new("make")
            .arg("-C")
            .arg(test_dir.join("c"))
            .arg("--no-print-directory"))?;
        let sd_dir = TempDir::new("wii-toolchain-test")?;
        create_dir(&sd_dir.0.join("c"))?;
        create_dir(&sd_dir.0.join("rust"))?;
        let runner = self.bin_dir.join("dolphin-runner");
        msg("Running the C suite in Dolphin");
        run(Command::new(&runner)
            .arg("--sd")
            .arg(sd_dir.0.join("c"))
            .arg(test_dir.join("c/target/test.dol"))
            .args(["test-title", "test 3600"]))?;

        self.run("std")?;
        self.lock = None;
        let manifest = test_dir.join("rust/Cargo.toml");
        run(&mut self.cargo(&[
            "build".as_ref(),
            "--locked".as_ref(),
            "--release".as_ref(),
            "--manifest-path".as_ref(),
            manifest.as_os_str(),
        ]))?;
        let elf = test_dir.join("rust/target/powerpc-nintendo-wii/release/wii-std-test.elf");
        let dol = sd_dir.0.join("rust/boot.dol");
        run(Command::new(self.host_tool("elf2dol")).arg(&elf).arg(&dol))?;
        msg("Running the Rust suite in Dolphin");
        run(Command::new(&runner)
            .arg("--sd")
            .arg(sd_dir.0.join("rust"))
            .arg(&dol)
            .args(["test-title", "test-args suite", "test 3600"]))?;
        let symbols = capture(
            Command::new(self.llvm("llvm-nm"))
                .arg("--defined-only")
                .arg(&elf),
        )?;
        let abort = symbols
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>())
            .find(|fields| fields.get(2) == Some(&"_exit"))
            .map(|fields| format!("0x{}", fields[0]))
            .ok_or("Missing _exit in the Rust test program")?;
        msg("Checking panic output and abort in Dolphin");
        run(Command::new(&runner)
            .arg("--sd")
            .arg(sd_dir.0.join("rust"))
            .arg(&dol)
            .args(["test-args panic", &format!("hook {abort}")])
            .args(["await wii-std-panic-marker 600", "wait 2", "expect-hook 1"]))?;
        msg("All tests passed");
        Ok(())
    }

    /// Only one build at a time, the C and Rust examples can start one at the same time
    fn lock(&mut self) -> Result {
        if self.lock.is_none() {
            self.lock = Some(lock_build(&self.build_dir)?);
        }
        Ok(())
    }
}

// MARK: LLVM and Dolphin

/// Finds LLVM, Apple's clang can't target PowerPC: Homebrew's on macOS, the newest
/// /usr/lib/llvm-<version> on Linux, else the tools on the PATH. Returns the directory of the tools
/// with a trailing separator or empty, and ld.lld.
fn find_llvm() -> (String, String) {
    let has = |dir: &Path, tool: &str| {
        dir.join(format!("{tool}{}", env::consts::EXE_SUFFIX))
            .is_file()
    };
    let brew_bin = |formula: &str| {
        let output = Command::new("brew")
            .args(["--prefix", formula])
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| PathBuf::from(String::from_utf8_lossy(&output.stdout).trim()).join("bin"))
    };
    let mut dirs = Vec::new();
    if cfg!(target_os = "macos") {
        dirs.extend(brew_bin("llvm"));
    } else if cfg!(target_os = "linux") {
        let mut versions = fs::read_dir("/usr/lib")
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let name = entry.ok()?.file_name().into_string().ok()?;
                name.strip_prefix("llvm-")?.parse::<u32>().ok()
            })
            .collect::<Vec<_>>();
        versions.sort_unstable_by(|a, b| b.cmp(a));
        dirs.extend(
            versions
                .into_iter()
                .map(|version| PathBuf::from(format!("/usr/lib/llvm-{version}/bin"))),
        );
    }
    let llvm_dir = dirs.into_iter().find(|dir| has(dir, "clang"));
    let lld_dirs = if cfg!(target_os = "macos") {
        brew_bin("lld")
            .into_iter()
            .chain(llvm_dir.clone())
            .collect()
    } else {
        llvm_dir.clone().into_iter().collect::<Vec<_>>()
    };
    let lld = lld_dirs
        .into_iter()
        .find(|dir| has(dir, "ld.lld"))
        .map_or_else(
            || format!("ld.lld{}", env::consts::EXE_SUFFIX),
            |dir| {
                dir.join(format!("ld.lld{}", env::consts::EXE_SUFFIX))
                    .to_string_lossy()
                    .replace('\\', "/")
            },
        );
    let llvm = llvm_dir.map_or_else(String::new, |dir| {
        format!("{}/", dir.to_string_lossy().replace('\\', "/"))
    });
    (llvm, lld)
}

/// Dolphin's app on macOS, else dolphin-emu, which Debian and Ubuntu install in /usr/games, which
/// isn't always in PATH
fn default_dolphin() -> PathBuf {
    if cfg!(target_os = "macos") {
        return PathBuf::from("/Applications/Dolphin.app/Contents/MacOS/Dolphin");
    }
    let on_path = env::var_os("PATH")
        .is_some_and(|path| env::split_paths(&path).any(|dir| dir.join("dolphin-emu").is_file()));
    PathBuf::from(if on_path {
        "dolphin-emu"
    } else {
        "/usr/games/dolphin-emu"
    })
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a, a stable hash of file contents
fn fnv(hash: u64, data: &[u8]) -> u64 {
    data.iter().fold(hash, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The exit code of a program the script ran for the user, like cargo and Dolphin
fn status_code(status: std::io::Result<std::process::ExitStatus>) -> Result<ExitCode> {
    let status = status.map_err(|error| format!("can't run: {error}"))?;
    Ok(status.code().map_or(ExitCode::FAILURE, |code| {
        ExitCode::from(u8::try_from(code).unwrap_or(1))
    }))
}

// MARK: Lock

/// Keeps the lock outside the build directory so it also protects clean.
fn lock_build(build_dir: &Path) -> Result<File> {
    let path = build_dir.with_extension("lock");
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
        Err(TryLockError::Error(error)) => Err(format!("can't lock {}: {error}", path.display())),
    }
}

/// A temporary directory, removed when dropped
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Result<Self> {
        let dir = env::temp_dir().join(format!("{name}.{}", std::process::id()));
        remove_dir(&dir)?;
        create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

// MARK: Helpers

fn host_cxx() -> Command {
    Command::new(
        env::var_os("HOST_CXX")
            .unwrap_or_else(|| if cfg!(windows) { "clang++" } else { "c++" }.into()),
    )
}

fn msg(message: &str) {
    println!("\x1b[1;34m[toolchain]\x1b[0m {message}");
}

/// Clones a tag or commit of a repo to dir (unless present) and verifies its commit
fn clone(repo: &Repo, dir: &Path) -> Result {
    if dir.is_dir() {
        return Ok(());
    }
    msg(&format!("Cloning {} {}", repo.url, repo.version));
    let part = dir.with_file_name(format!("{}.part", file_name(dir)));
    remove_dir(&part)?;
    create_dir(dir.parent().expect("dir has a parent"))?;
    if repo.version == repo.commit {
        run(Command::new("git").args(["init", "-q"]).arg(&part))?;
        run(git(&part).args(["config", "core.autocrlf", "false"]))?;
        run(git(&part).args(["fetch", "-q", "--depth", "1", repo.url, repo.commit]))?;
        run(git(&part).args([
            "-c",
            "advice.detachedHead=false",
            "checkout",
            "-q",
            "FETCH_HEAD",
        ]))?;
    } else {
        let mut command = Command::new("git");
        command.args([
            "-c",
            "advice.detachedHead=false",
            "clone",
            "--config",
            "core.autocrlf=false",
            "-q",
            "--depth",
            "1",
        ]);
        command.args(["--branch", repo.version]);
        if !repo.sparse.is_empty() {
            command.args(["--filter=blob:none", "--sparse"]);
        }
        // Annotated release tags make git warn that the tag "is not a commit", which it is
        let output = command
            .arg(repo.url)
            .arg(&part)
            .stdout(Stdio::inherit())
            .output()
            .map_err(|error| format!("can't run git: {error}"))?;
        for line in String::from_utf8_lossy(&output.stderr).lines() {
            if !line.contains("is not a commit") {
                eprintln!("{line}");
            }
        }
        if !repo.sparse.is_empty() {
            run(git(&part)
                .args(["sparse-checkout", "set", "--no-cone"])
                .args(repo.sparse))?;
        }
    }
    let head = capture(git(&part).args(["rev-parse", "HEAD"])).unwrap_or_default();
    if head.trim_end() != repo.commit {
        return Err(format!(
            "Unexpected commit for {} {}",
            repo.url, repo.version
        ));
    }
    rename(&part, dir)
}

fn git(dir: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir);
    command
}

fn include(dir: &Path) -> String {
    format!("-I{}", dir.display())
}

/// True when target doesn't exist or any of the paths, or a file in them, changed after it
fn outdated(target: &Path, paths: &[&Path]) -> bool {
    let Some(built) = modified(target) else {
        return true;
    };
    fn newer(path: &Path, built: SystemTime) -> bool {
        if modified(path).is_some_and(|time| time > built) {
            return true;
        }
        path.is_dir()
            && fs::read_dir(path).is_ok_and(|entries| {
                entries
                    .filter_map(|entry| entry.ok())
                    .any(|entry| newer(&entry.path(), built))
            })
    }
    paths.iter().any(|path| newer(path, built))
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::symlink_metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
}

fn run(command: &mut Command) -> Result {
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{command:?} failed with {status}")),
        Err(error) => Err(format!("can't run {command:?}: {error}")),
    }
}

/// Runs a command with its output in a log file, which is shown when it fails, all of it or its
/// last lines
fn run_logged(command: &mut Command, log: &Path, tail: Option<usize>) -> Result {
    let file =
        File::create(log).map_err(|error| format!("can't create {}: {error}", log.display()))?;
    let stderr = file
        .try_clone()
        .map_err(|error| format!("can't open {}: {error}", log.display()))?;
    let result = run(command.stdout(file).stderr(stderr));
    if result.is_err() {
        let output = fs::read_to_string(log).unwrap_or_default();
        let lines = output.lines().collect::<Vec<_>>();
        let start = tail.map_or(0, |tail| lines.len().saturating_sub(tail));
        for line in &lines[start..] {
            eprintln!("{line}");
        }
    }
    result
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

fn spawn(command: &mut Command) -> Option<Child> {
    command
        .spawn()
        .inspect_err(|error| eprintln!("can't run {command:?}: {error}"))
        .ok()
}

/// Waits for all children, true when they all succeeded
fn wait_all(children: Vec<Option<Child>>) -> bool {
    children.into_iter().fold(true, |success, child| {
        let succeeded =
            child.is_some_and(|mut child| child.wait().is_ok_and(|status| status.success()));
        success && succeeded
    })
}

/// The regular files in a directory, not recursive
fn files_in(dir: &Path) -> Result<Vec<PathBuf>> {
    match fs::read_dir(dir) {
        Ok(entries) => Ok(entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_file())
            .collect()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(format!("can't read {}: {error}", dir.display())),
    }
}

/// Copies a directory recursively, keeping symlinks
fn copy_dir(from: &Path, to: &Path) -> Result {
    create_dir(to)?;
    let entries =
        fs::read_dir(from).map_err(|error| format!("can't read {}: {error}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("can't read {}: {error}", from.display()))?;
        let (source, dest) = (entry.path(), to.join(entry.file_name()));
        let file_type = entry
            .file_type()
            .map_err(|error| format!("can't read {}: {error}", source.display()))?;
        if file_type.is_dir() {
            copy_dir(&source, &dest)?;
        } else if file_type.is_symlink() {
            symlink(&source, &dest)?;
        } else {
            copy(&source, &dest)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn symlink(source: &Path, dest: &Path) -> Result {
    let target = fs::read_link(source)
        .map_err(|error| format!("can't read {}: {error}", source.display()))?;
    std::os::unix::fs::symlink(target, dest)
        .map_err(|error| format!("can't create {}: {error}", dest.display()))
}

#[cfg(not(unix))]
fn symlink(source: &Path, dest: &Path) -> Result {
    copy(source, dest)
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

fn write(path: &Path, contents: &str) -> Result {
    fs::write(path, contents).map_err(|error| format!("can't write {}: {error}", path.display()))
}

fn create_dir(dir: &Path) -> Result {
    fs::create_dir_all(dir).map_err(|error| format!("can't create {}: {error}", dir.display()))
}

fn remove_dir(dir: &Path) -> Result {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(format!("can't remove {}: {error}", dir.display()))
        }
        _ => Ok(()),
    }
}

fn remove_file(path: &Path) -> Result {
    fs::remove_file(path).map_err(|error| format!("can't remove {}: {error}", path.display()))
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
