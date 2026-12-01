#!/usr/bin/env -S cargo +nightly-2026-11-14 -Zscript
---
[package]
name = "wiiu-toolchain"
edition = "2024"
---

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Builds the Wii U toolchain in the repository target/wiiu-toolchain/: fetches wut, wut-tools,
//! picolibc, libogc's matrix math, LLVM's compiler-rt and decaf-emu's latte-assembler to src/,
//! applies patches/<name>/ and builds libwut.a with the import stubs of the system libraries, libwhb
//! and wutpicolibc, picolibc (the C library) in sysroot/, libogc's paired single matrix math in
//! libgu.a and libcompiler-rt.a to lib/ and the host tools elf2rpl, rplimportgen, latte-assembler
//! and our crates/gtxconv/ and crates/wuhbtool/ to bin/, with the intermediate files in build/.
//! wiiu.mk and the cargo command run this before building a program.
//!
//! Usage: make.rs [command]...
//!   (none)          fetch, patch and build
//!   std             prepare the patched Rust std sources in src/rust-std/
//!   export-patches  write the commits in ../../target/wiiu-toolchain/src/<name>/ back to patches/<name>/
//!   test            build test/c and test/rust and run them in cemu-runner
//!   cemu            build Cemu's interpreter and Cafe OS with patches/cemu/ and runner/ to
//!                   ../../target/wiiu-toolchain/bin/cemu-runner
//!   env             print the LLVM tools and the Wii U C compiler as sh exports, for
//!                   eval "$(make.rs env)"
//!   clean           remove ../../target/wiiu-toolchain/
//!
//! These commands take all arguments after them:
//!   cargo <args>... build the toolchain, then run the nightly cargo for the Wii U with the
//!                   patched std, for example: make.rs cargo build --release
//!   run <program.elf> [Cemu options]...
//!                   convert a program to an RPX file with elf2rpl and start it in Cemu, set CEMU
//!                   to use a different Cemu
//!   bundle <program.rpx> <meta folder> <output.wuhb>
//!                   pack a program with its metadata into a .wuhb for the Wii U Menu with
//!                   wuhbtool. The metadata folder has meta.ini with the [menu] longname,
//!                   shortname and author like in a .wuhb, and optionally icon.png (128x128),
//!                   tv.png (1280x720) and drc.png (854x480) splash screens

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, ExitCode, ExitStatus, Stdio};
use std::time::SystemTime;
use std::{env, io, thread};

const RUST_TOOLCHAIN: &str = "nightly-2026-11-14";

struct Repo {
    name: &'static str,
    url: &'static str,
    version: &'static str,
    commit: &'static str,
    /// The only paths checked out, all when empty
    sparse: &'static [&'static str],
    submodules: &'static [&'static str],
}

const WUT: Repo = Repo {
    name: "wut",
    url: "https://github.com/devkitPro/wut.git",
    version: "v1.9.1",
    commit: "2016e429c16dab366d902455b43f21ccb520e23d",
    sparse: &[],
    submodules: &[],
};
const WUT_TOOLS: Repo = Repo {
    name: "wut-tools",
    url: "https://github.com/devkitPro/wut-tools.git",
    version: "v1.3.5",
    commit: "07bc2575c5dc018d45e1af8800d00f12b67cb385",
    sparse: &[],
    submodules: &["libraries/fmt", "libraries/excmd"],
};
const PICOLIBC: Repo = Repo {
    name: "picolibc",
    url: "https://github.com/picolibc/picolibc.git",
    version: "1.8.12",
    commit: "2ae376c6cdf4fef90ca2388ecf7a07457fa63cff",
    sparse: &[],
    submodules: &[],
};
const LIBOGC: Repo = Repo {
    name: "libogc",
    url: "https://github.com/devkitPro/libogc.git",
    version: "v2.11.0",
    commit: "7a2c05b8d78cf3a5ae2606874ef3e4a117273bf9",
    sparse: &[
        "/gc/gctypes.h",
        "/gc/ogc/gu.h",
        "/gc/ogc/machine/",
        "/libogc/gu.c",
        "/libogc/gu_psasm.S",
        "/libogc/gu_ps_concat44.S",
    ],
    submodules: &[],
};
const COMPILER_RT: Repo = Repo {
    name: "compiler-rt",
    url: "https://github.com/llvm/llvm-project.git",
    version: "llvmorg-23.1.3",
    commit: "0d261d1ca552c95a8f007e061c787ac7132fbcbc",
    sparse: &["/compiler-rt/lib/builtins/"],
    submodules: &[],
};
// decaf-emu has no releases, its last commit has the latte-assembler we use
const DECAF_EMU: Repo = Repo {
    name: "decaf-emu",
    url: "https://github.com/decaf-emu/decaf-emu.git",
    version: "master",
    commit: "e6c528a20a41c34e0f9eb91dd3da40f119db2dee",
    sparse: &[
        "/tools/latte-assembler/",
        "/src/libgfd/",
        "/src/libgpu/",
        "/src/libcpu/",
        "/src/common/",
        "/src/libdecaf/src/cafe/libraries/gx2/",
        "/libraries/",
    ],
    submodules: &[
        "libraries/cnl",
        "libraries/fmt",
        "libraries/excmd",
        "libraries/cpp-peglib",
    ],
};
// Cemu, fmt and pugixml for runner/runner.cpp, cloned by the cemu and test commands, only Cemu's
// interpreter and Cafe OS are built
const CEMU: Repo = Repo {
    name: "cemu",
    url: "https://github.com/cemu-project/Cemu.git",
    version: "main",
    commit: "ac8379ba66e8d149564f003569d9441464e7b228",
    sparse: &["/src/"],
    submodules: &[],
};
const FMT: Repo = Repo {
    name: "fmt",
    url: "https://github.com/fmtlib/fmt.git",
    version: "12.0.0",
    commit: "e424e3f2e607da02742f73db84873b8084fc714c",
    sparse: &["/include/"],
    submodules: &[],
};
const PUGIXML: Repo = Repo {
    name: "pugixml",
    url: "https://github.com/zeux/pugixml.git",
    version: "v1.15",
    commit: "ee86beb30e4973f5feffe3ce63bfa4fbadf72f38",
    sparse: &["/src/"],
    submodules: &[],
};

/// Source files as directories with the files in them
type Sources = &'static [(&'static str, &'static [&'static str])];

// The parts of wut we build besides the import stubs: wutpicolibc starts the program and gives
// picolibc its heap, console, clock, sleep, locks and SD card files, libwhb sets up the graphics
// and the process lifecycle and loads the shaders with libgfd
const WUT_SOURCES: Sources = &[
    (
        "libraries/wutpicolibc",
        &["wut_picolibc.c", "wut_files.c", "wut_entropy.c"],
    ),
    (
        "libraries/libwhb/src",
        &[
            "gfx.c",
            "gfx_heap.c",
            "gfx_shader.c",
            "gfx_texture.c",
            "proc.c",
            "log.c",
            "log_cafe.c",
        ],
    ),
    ("libraries/libgfd/src", &["gfd.c"]),
];

// libogc's matrix and vector math, its ps_ functions use the paired single instructions that the
// Espresso CPU has like the Wii's Broadway. Espresso is Gekko compatible, so GEKKO declares the ps_
// functions in gu.h.
const GU_SOURCES: Sources = &[("libogc", &["gu.c", "gu_psasm.S", "gu_ps_concat44.S"])];
const GU_HEADERS: Sources = &[
    ("gc", &["gctypes.h"]),
    ("gc/ogc", &["gu.h"]),
    ("gc/ogc/machine", &["paired_single.inc"]),
];

// The compiler-rt builtins for what the PowerPC 750 can't do in instructions: 64-bit integer
// math and conversions between 64-bit integers and floats. C needs these, Rust has its own.
const COMPILER_RT_SOURCES: Sources = &[(
    "compiler-rt/lib/builtins",
    &[
        "ashldi3.c",
        "ashrdi3.c",
        "lshrdi3.c",
        "muldi3.c",
        "negdi2.c",
        "cmpdi2.c",
        "ucmpdi2.c",
        "mulodi4.c",
        "mulosi4.c",
        "divdi3.c",
        "moddi3.c",
        "divmoddi4.c",
        "udivdi3.c",
        "umoddi3.c",
        "udivmoddi4.c",
        "clzsi2.c",
        "clzdi2.c",
        "ctzsi2.c",
        "ctzdi2.c",
        "ffssi2.c",
        "ffsdi2.c",
        "popcountsi2.c",
        "popcountdi2.c",
        "paritysi2.c",
        "paritydi2.c",
        "bswapsi2.c",
        "bswapdi2.c",
        "fixsfdi.c",
        "fixunssfdi.c",
        "fixdfdi.c",
        "fixunsdfdi.c",
        "fixunssfsi.c",
        "fixunsdfsi.c",
        "floatdisf.c",
        "floatundisf.c",
        "floatdidf.c",
        "floatundidf.c",
        "floatunsisf.c",
        "floatunsidf.c",
        "powisf2.c",
        "powidf2.c",
    ],
)];

// The decaf-emu sources latte-assembler needs
const LATTE_ASSEMBLER_SOURCES: Sources = &[
    (
        "tools/latte-assembler/src",
        &[
            "assembler_alu.cpp",
            "assembler_cf.cpp",
            "assembler_common.cpp",
            "assembler_exp.cpp",
            "assembler_instructions.cpp",
            "assembler_latte.cpp",
            "assembler_parse.cpp",
            "assembler_tex.cpp",
            "gfd.cpp",
            "gfd_psh_comment_parser.cpp",
            "gfd_vsh_comment_parser.cpp",
            "main.cpp",
        ],
    ),
    ("src/libgfd/src", &["gfd_read.cpp", "gfd_write.cpp"]),
];

// The Cemu sources runner/runner.cpp runs programs with besides coreinit: the interpreter, the RPL
// loader, the FSA of IOSU on host folders, memory and the scheduler's fibers, without the GPU,
// audio, input, JIT or GUI
const CEMU_SOURCES: Sources = &[
    (
        "Cafe/HW/Espresso/Interpreter",
        &[
            "PPCInterpreterFPU.cpp",
            "PPCInterpreterHLE.cpp",
            "PPCInterpreterImpl.cpp",
            "PPCInterpreterMain.cpp",
            "PPCInterpreterOPC.cpp",
            "PPCInterpreterPS.cpp",
        ],
    ),
    ("Cafe/HW/Espresso", &["PPCScheduler.cpp", "PPCTimer.cpp"]),
    ("Cafe/HW/Espresso/Debugger", &["GDBBreakpoints.cpp"]),
    ("Cafe/HW/MMU", &["MMU.cpp"]),
    ("Cafe/OS/common", &["OSCommon.cpp"]),
    (
        "Cafe/OS/RPL",
        &[
            "elf.cpp",
            "rpl.cpp",
            "rpl_debug_symbols.cpp",
            "rpl_symbol_storage.cpp",
        ],
    ),
    ("Cafe/OS/libs/nlibnss", &["nlibnss.cpp"]),
    ("Cafe/OS/libs/nsysnet", &["nsysnet.cpp"]),
    ("Cafe/IOSU/fsa", &["iosu_fsa.cpp"]),
    ("Cafe/IOSU/kernel", &["iosu_kernel.cpp"]),
    (
        "Cafe/Filesystem",
        &["fsc.cpp", "fscDeviceHostFS.cpp", "fscDeviceRedirect.cpp"],
    ),
    (
        "Common",
        &["CafeStaticVar.cpp", "SysAllocator.cpp", "cpu_features.cpp"],
    ),
    ("Common/unix", &["FileStream_unix.cpp", "platform.cpp"]),
    ("util/Fiber", &["FiberUnix.cpp"]),
    ("util/MemMapper", &["MemMapperUnix.cpp"]),
    ("util/highresolutiontimer", &["HighResolutionTimer.cpp"]),
    ("util/crypto", &["crc32.cpp"]),
];

/// The variables of the cargo that runs this script with the nightly, or of a Wii U cargo build,
/// which the workspace builds of the tools mustn't get
const CARGO_BUILD_VARIABLES: &[&str] = &[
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
];

type Result<T = ()> = std::result::Result<T, String>;

#[derive(Clone, Copy, PartialEq)]
enum Fetch {
    All,
    Cemu,
    Test,
}

struct Toolchain {
    toolchain_dir: PathBuf,
    root_dir: PathBuf,
    build_dir: PathBuf,
    src_dir: PathBuf,
    obj_dir: PathBuf,
    lib_dir: PathBuf,
    bin_dir: PathBuf,
    sysroot: PathBuf,
    rust_dir: PathBuf,
    /// The directory the script was started in, for the arguments of cargo, run and bundle
    cwd: PathBuf,
    /// The directory of the LLVM tools with a trailing separator, or empty to use the PATH
    llvm: String,
    /// ld.lld, a full path or the one on the PATH
    lld: String,
}

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match Toolchain::new().and_then(|toolchain| toolchain.main(&args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("\x1b[1;31m[toolchain]\x1b[0m {error}");
            ExitCode::FAILURE
        }
    }
}

impl Toolchain {
    fn new() -> Result<Self> {
        let toolchain_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let cwd = env::current_dir()
            .map_err(|error| format!("can't read the current directory: {error}"))?;
        // Like the old build.sh, everything runs in the toolchain directory, which the compilers
        // also record in the debug info
        env::set_current_dir(&toolchain_dir)
            .map_err(|error| format!("can't enter {}: {error}", toolchain_dir.display()))?;
        let root_dir = fs::canonicalize(toolchain_dir.join("../.."))
            .map_err(|error| format!("can't find the repository: {error}"))?;
        let build_dir = root_dir.join("target/wiiu-toolchain");
        let src_dir = build_dir.join("src");
        let (llvm, lld) = find_llvm();
        Ok(Self {
            obj_dir: build_dir.join("build"),
            lib_dir: build_dir.join("lib"),
            bin_dir: build_dir.join("bin"),
            sysroot: build_dir.join("sysroot"),
            rust_dir: src_dir.join("rust-std"),
            toolchain_dir,
            root_dir,
            build_dir,
            src_dir,
            cwd,
            llvm,
            lld,
        })
    }

    /// Runs the commands, cargo, run and bundle take all arguments after them
    fn main(&self, args: &[String]) -> Result {
        // Builds only one at a time, the C and Rust examples can start one at the same time
        let mut lock = None;
        if args.is_empty() {
            return self.run("all", &mut lock);
        }
        for (index, command) in args.iter().enumerate() {
            let rest = &args[index + 1..];
            match command.as_str() {
                "cargo" => {
                    drop(lock);
                    return self.cargo(rest);
                }
                "run" => return self.run_program(rest),
                "bundle" => return self.bundle(rest),
                _ => self.run(command, &mut lock)?,
            }
        }
        Ok(())
    }

    fn run(&self, command: &str, lock: &mut Option<File>) -> Result {
        match command {
            "all" => {
                self.lock(lock)?;
                self.fetch(Fetch::All)?;
                for repo in [&WUT, &WUT_TOOLS, &PICOLIBC, &LIBOGC, &DECAF_EMU] {
                    self.patch(repo.name, repo.commit)?;
                }
                self.build_picolibc()?;
                self.build_tools()?;
                self.build_imports()?;
                self.build_libraries()?;
                self.write_env_mk()
            }
            "std" => {
                self.lock(lock)?;
                self.copy_rust()?;
                self.patch("rust-std", "upstream")
            }
            "test" => {
                // make and the cargo command run the toolchain build, which takes the lock
                *lock = None;
                self.run_test()
            }
            "cemu" => {
                self.lock(lock)?;
                self.fetch(Fetch::Cemu)?;
                self.build_cemu()
            }
            "export-patches" => {
                self.lock(lock)?;
                self.export_patches()
            }
            "env" => {
                for (name, value) in self.env() {
                    println!("export {name}={}", sh_quote(&value));
                }
                Ok(())
            }
            "clean" => {
                self.lock(lock)?;
                match fs::remove_dir_all(&self.build_dir) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => Err(format!(
                        "can't remove {}: {error}",
                        self.build_dir.display()
                    )),
                    _ => Ok(()),
                }
            }
            _ => Err(format!("Unknown command: {command}")),
        }
    }

    fn script(&self) -> PathBuf {
        self.toolchain_dir.join("make.rs")
    }

    fn src(&self, repo: &Repo) -> PathBuf {
        self.src_dir.join(repo.name)
    }

    fn tool(&self, name: &str) -> Command {
        Command::new(format!("{}{name}", self.llvm))
    }

    /// The flags of C code for the Wii U outside the toolchain, for cc-rs build scripts and the
    /// env command, with the picolibc, wut and libogc matrix headers. Espresso has the paired
    /// singles of the Wii's Gekko compatible CPU, so GEKKO makes gu.h declare the ps_ functions.
    fn c_flags(&self) -> Vec<String> {
        let wut = self.src(&WUT);
        let mut flags = [
            "--target=powerpc-none-eabi",
            "-mcpu=750",
            "-ffreestanding",
            "-nostdlibinc",
            "-ffunction-sections",
            "-fdata-sections",
            "-DESPRESSO",
            "-DGEKKO",
            "-D__WIIU__",
            "-D__WUT__",
            "-D_DEFAULT_SOURCE",
            "-Os",
        ]
        .map(String::from)
        .to_vec();
        flags.extend(include_flags(&[
            self.sysroot.join("include"),
            wut.join("include"),
            wut.join("libraries/libwhb/include"),
            wut.join("libraries/libgfd/include"),
            self.build_dir.join("include"),
        ]));
        flags
    }

    /// The LLVM tools and the Wii U C compiler, for the env command
    fn env(&self) -> [(&str, String); 4] {
        [
            ("LLVM", self.llvm.clone()),
            ("LLD", self.lld.clone()),
            (
                "CC",
                format!("{}clang {}", self.llvm, self.c_flags().join(" ")),
            ),
            ("AR", format!("{}llvm-ar", self.llvm)),
        ]
    }

    /// Writes the LLVM tools for wiiu.mk, only when they changed
    fn write_env_mk(&self) -> Result {
        let path = self.build_dir.join("env.mk");
        let contents = format!("LLVM := {}\nLLD := {}\n", self.llvm, self.lld);
        if fs::read_to_string(&path).is_ok_and(|current| current == contents) {
            return Ok(());
        }
        write(&path, &contents)
    }

    /// The flags of code that runs on the Wii U, which has a PowerPC 750 compatible Espresso CPU and
    /// Cafe OS, which only loads RPX files that elf2rpl makes from static ELF files. All code is
    /// optimized for size, like the Rust examples.
    fn wiiu_cflags(&self) -> Vec<String> {
        let wut = self.src(&WUT);
        let mut flags = [
            "--target=powerpc-none-eabi",
            "-mcpu=750",
            "-ffreestanding",
            "-nostdlibinc",
            "-ffunction-sections",
            "-fdata-sections",
            "-DESPRESSO",
            "-D__WIIU__",
            "-D__WUT__",
            "-D_DEFAULT_SOURCE",
            "-Os",
            "-g",
        ]
        .map(String::from)
        .to_vec();
        flags.extend(include_flags(&[
            self.sysroot.join("include"),
            wut.join("include"),
            wut.join("libraries/libwhb/include"),
            wut.join("libraries/libgfd/include"),
        ]));
        flags
    }

    // MARK: Lock

    /// Takes the lock of target/wiiu-toolchain/ unless this build has it, which the system
    /// releases when the build stops, also when it's killed
    fn lock(&self, lock: &mut Option<File>) -> Result {
        if lock.is_none() {
            *lock = Some(lock_build(&self.build_dir)?);
        }
        Ok(())
    }

    // MARK: Sources

    /// Fetches only the dependencies needed by this command, before any builds start
    fn fetch(&self, mode: Fetch) -> Result {
        create_dir(&self.src_dir)?;
        let mut repos = Vec::new();
        if mode != Fetch::Cemu {
            repos.extend([
                &WUT,
                &WUT_TOOLS,
                &PICOLIBC,
                &LIBOGC,
                &COMPILER_RT,
                &DECAF_EMU,
            ]);
        }
        if mode != Fetch::All {
            repos.extend([&CEMU, &FMT, &PUGIXML]);
        }
        let failed = thread::scope(|scope| {
            let clones = repos
                .iter()
                .map(|repo| scope.spawn(|| self.clone_repo(repo)))
                .collect::<Vec<_>>();
            let mut failed = false;
            for clone in clones {
                if let Err(error) = clone.join().expect("clone thread panicked") {
                    eprintln!("\x1b[1;31m[toolchain]\x1b[0m {error}");
                    failed = true;
                }
            }
            failed
        });
        if failed {
            return Err("Failed to clone Wii U toolchain dependencies".to_owned());
        }
        Ok(())
    }

    /// Fetches one commit of a repo (unless present), with only its sparse paths and submodules
    fn clone_repo(&self, repo: &Repo) -> Result {
        let dir = self.src(repo);
        if dir.is_dir() {
            return Ok(());
        }
        msg(&format!("Cloning {} {}", repo.url, repo.version));
        let part = with_suffix(&dir, ".part");
        _ = fs::remove_dir_all(&part);
        run(Command::new("git").args(["init", "-q"]).arg(&part))?;
        let git = |args: &[&str]| run(Command::new("git").arg("-C").arg(&part).args(args));
        git(&["config", "core.autocrlf", "false"])?;
        git(&["remote", "add", "origin", repo.url])?;
        if repo.sparse.is_empty() {
            git(&["fetch", "-q", "--depth", "1", "origin", repo.commit])?;
        } else {
            git(&[
                "fetch",
                "-q",
                "--depth",
                "1",
                "--filter=blob:none",
                "origin",
                repo.commit,
            ])?;
            git(&[&["sparse-checkout", "set", "--no-cone"], repo.sparse].concat())?;
        }
        git(&[
            "-c",
            "advice.detachedHead=false",
            "checkout",
            "-q",
            "FETCH_HEAD",
        ])?;
        if !repo.submodules.is_empty() {
            // Without auto maintenance, which would keep writing to the .part directory in the
            // background
            git(&[
                &[
                    "-c",
                    "gc.auto=0",
                    "-c",
                    "maintenance.auto=false",
                    "submodule",
                    "update",
                    "-q",
                    "--init",
                    "--depth",
                    "1",
                    "--jobs",
                    "8",
                ],
                repo.submodules,
            ]
            .concat())?;
        }
        rename(&part, &dir)
    }

    /// Copies the std sources, which must match the compiler that builds them
    fn copy_rust(&self) -> Result {
        // The cargo command runs this nightly, also when the Rust sources come from a cache
        let installed = capture(Command::new("rustup").args(["toolchain", "list"]))?;
        if !installed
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
        if self.rust_dir.is_dir() {
            let copied = fs::read_to_string(self.rust_dir.join(".toolchain")).unwrap_or_default();
            if copied.trim_end() != RUST_TOOLCHAIN {
                return Err(format!(
                    "Rust nightly changed, export any local Rust patches and remove {}",
                    self.rust_dir.display()
                ));
            }
            return Ok(());
        }
        msg(&format!("Copying the std sources of Rust {RUST_TOOLCHAIN}"));
        let part = with_suffix(&self.rust_dir, ".part");
        _ = fs::remove_dir_all(&part);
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
        let git = |args: &[&str]| run(Command::new("git").arg("-C").arg(&part).args(args));
        git(&["init", "-q"])?;
        git(&["add", "library"])?;
        git(&[
            "-c",
            "commit.gpgsign=false",
            "-c",
            "user.name=wiiu-toolchain",
            "-c",
            "user.email=wiiu-toolchain@localhost",
            "commit",
            "-q",
            "-m",
            &format!("Rust {RUST_TOOLCHAIN} std sources"),
        ])?;
        git(&["tag", "upstream"])?;
        write(&part.join(".toolchain"), &format!("{RUST_TOOLCHAIN}\n"))?;
        rename(&part, &self.rust_dir)
    }

    /// Applies the patches of a repo as commits on top of its upstream commit, again when they
    /// changed
    fn patch(&self, name: &str, commit: &str) -> Result {
        let dir = self.src_dir.join(name);
        let patches_dir = self.toolchain_dir.join("patches").join(name);
        let patched_file = dir.join(".patched");
        if !outdated(&patched_file, std::slice::from_ref(&patches_dir)) {
            return Ok(());
        }
        let git = |args: &[&str]| {
            let mut command = Command::new("git");
            command.arg("-C").arg(&dir).args(args);
            command
        };
        // Applying resets ../../target/wiiu-toolchain/src/<name>/, so stop when it has work that
        // isn't exported yet
        let patched = fs::read_to_string(&patched_file).unwrap_or_default();
        if !patched.is_empty()
            && (!capture(&mut git(&["status", "--porcelain", "--untracked-files=no"]))?.is_empty()
                || capture(&mut git(&["rev-parse", "HEAD"]))?.trim_end() != patched.trim_end())
        {
            return Err(format!(
                "../../target/wiiu-toolchain/src/{name}/ has changes that aren't in patches/{name}/, run ./make.rs export-patches or remove ../../target/wiiu-toolchain/src/{name}/"
            ));
        }
        msg(&format!("Applying {name} patches"));
        // git am keeps the authors of the patches, but needs a committer identity
        if capture(&mut git(&["config", "user.email"]))
            .unwrap_or_default()
            .is_empty()
        {
            run(&mut git(&["config", "user.name", "wiiu-toolchain"]))?;
            run(&mut git(&[
                "config",
                "user.email",
                "wiiu-toolchain@localhost",
            ]))?;
        }
        run(&mut git(&["config", "commit.gpgsign", "false"]))?;
        run(git(&["tag", "-f", "upstream", commit]).stdout(Stdio::null()))?;
        // A patch that failed to apply leaves git am half done, start over
        _ = git(&["am", "--abort"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        run(&mut git(&["reset", "-q", "--hard", "upstream"]))?;
        let patches = files_with_extension(&patches_dir, "patch")?;
        if !patches.is_empty()
            && run(git(&["am", "-q", "--keep-cr", "--whitespace=nowarn"]).args(&patches)).is_err()
        {
            run(&mut git(&["am", "--abort"]))?;
            _ = fs::remove_file(&patched_file);
            return Err(format!("Failed to apply the {name} patches"));
        }
        // Remembers the applied commit, so the check above sees new work
        write(&patched_file, &capture(&mut git(&["rev-parse", "HEAD"]))?)
    }

    /// Writes the commits on top of upstream back to patches/<name>/ for every patched repo
    fn export_patches(&self) -> Result {
        for name in [
            "wut",
            "wut-tools",
            "picolibc",
            "libogc",
            "decaf-emu",
            "cemu",
            "rust-std",
        ] {
            let dir = self.src_dir.join(name);
            // Cemu and Rust are only there once the cemu or std command ran
            if matches!(name, "cemu" | "rust-std") && !dir.is_dir() {
                continue;
            }
            if !dir.join(".git").is_dir() {
                return Err(format!("No patched {name}, run ./make.rs first"));
            }
            let patches_dir = self.toolchain_dir.join("patches").join(name);
            for patch in files_with_extension(&patches_dir, "patch")? {
                fs::remove_file(&patch)
                    .map_err(|error| format!("can't remove {}: {error}", patch.display()))?;
            }
            let git = |args: &[&str]| {
                let mut command = Command::new("git");
                command.arg("-C").arg(&dir).args(args);
                command
            };
            run(git(&[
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
                &capture(&mut git(&["rev-parse", "HEAD"]))?,
            )?;
            let count = capture(&mut git(&["rev-list", "--count", "upstream..HEAD"]))?;
            msg(&format!("Exported {} {name} patches", count.trim_end()));
        }
        Ok(())
    }

    // MARK: Builds

    /// Builds picolibc with meson and installs its headers and libc.a, which includes the math
    /// library, in ../../target/wiiu-toolchain/sysroot/
    fn build_picolibc(&self) -> Result {
        let picolibc = self.src(&PICOLIBC);
        // The sources are checked too, so edits in dev mode get built
        if !outdated(
            &self.sysroot.join("lib/libc.a"),
            &[
                picolibc.join(".patched"),
                picolibc.join("libc"),
                picolibc.join("libm"),
                picolibc.join("meson.build"),
                self.script(),
            ],
        ) {
            return Ok(());
        }
        msg("Building picolibc");
        create_dir(&self.obj_dir)?;
        // Meson calls the 32-bit PowerPC CPU family ppc
        let llvm = &self.llvm;
        let cross_file = self.obj_dir.join("picolibc-cross.txt");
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
        _ = fs::remove_dir_all(&objects_dir);
        _ = fs::remove_dir_all(&self.sysroot);
        // Cafe OS starts the program, wutpicolibc gives picolibc its console, heap, locks and
        // files. wutpicolibc supplies per-thread errno, and the streams lock and are flushed at
        // exit.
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
                "-Dc_args=['-ffunction-sections', '-fdata-sections', '-DESPRESSO', '-Os', '-g']",
                "-Dmultilib=false",
                "-Dpicocrt=false",
                "-Dsemihost=false",
                "-Dtests=false",
                "-Dspecsdir=none",
                "-Dthread-local-storage=false",
                "-Derrno-function=__errno",
                "-Dposix-console=false",
                "-Dstdio-locking=true",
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
        _ = fs::remove_dir_all(&objects_dir);
        create_dir(&objects_dir)?;
        create_dir(&self.lib_dir)?;
        let objects = sources
            .iter()
            .map(|source| objects_dir.join(object_name(source)))
            .collect::<Vec<_>>();
        let compiles = sources.iter().zip(&objects).map(|(source, object)| {
            let mut command = self.tool("clang");
            command.args(flags);
            if source.extension().is_some_and(|extension| extension == "S") {
                command.arg("-D_LANGUAGE_ASSEMBLY");
            }
            command.arg("-c").arg(source).arg("-o").arg(object).spawn()
        });
        if !wait_all(compiles.collect()) {
            return Err(format!("Failed to compile {library}"));
        }
        let archive = objects_dir.join("archive.a");
        run(self.tool("llvm-ar").arg("rcs").arg(&archive).args(&objects))?;
        rename(&archive, &self.lib_dir.join(library))
    }

    /// Compiles host C++ sources, as many at the same time as there are CPUs, and links them to a
    /// program in bin/
    fn build_host(
        &self,
        program: &str,
        flags: &[String],
        sources: &[PathBuf],
        link_flags: &[&str],
    ) -> Result {
        let objects_dir = self.obj_dir.join(program);
        let jobs = thread::available_parallelism().map_or(1, |jobs| jobs.get());
        msg(&format!("Building {program}"));
        create_dir(&objects_dir)?;
        create_dir(&self.bin_dir)?;
        let objects = sources
            .iter()
            .map(|source| objects_dir.join(object_name(source)))
            .collect::<Vec<_>>();
        let mut failed = false;
        // Waits for a batch to finish before starting the next
        for batch in sources
            .iter()
            .zip(&objects)
            .collect::<Vec<_>>()
            .chunks(jobs)
        {
            let compiles = batch.iter().map(|(source, object)| {
                Command::new("c++")
                    .args(flags)
                    .arg("-c")
                    .arg(source)
                    .arg("-o")
                    .arg(object)
                    .spawn()
            });
            failed |= !wait_all(compiles.collect());
        }
        if failed {
            return Err(format!("Failed to compile {program}"));
        }
        run(Command::new("c++")
            .args(&objects)
            .args(link_flags)
            .arg("-o")
            .arg(self.bin_dir.join(program)))
        .map_err(|_| format!("Failed to link {program}"))
    }

    /// rplimportgen writes the import stubs of every system library in wut's cafe/*.def files, the
    /// linker script includes lib/imports.ld, which puts each library's stubs in its own import
    /// section
    fn build_imports(&self) -> Result {
        let cafe = self.src(&WUT).join("cafe");
        if !outdated(
            &self.lib_dir.join("imports.ld"),
            &[
                self.bin_dir.join("rplimportgen"),
                cafe.clone(),
                self.script(),
            ],
        ) {
            return Ok(());
        }
        msg("Generating the import stubs");
        let imports_dir = self.obj_dir.join("imports");
        _ = fs::remove_dir_all(&imports_dir);
        create_dir(&imports_dir)?;
        create_dir(&self.lib_dir)?;
        for def in files_with_extension(&cafe, "def")? {
            let name = def
                .file_stem()
                .expect("def file has a name")
                .to_string_lossy();
            run(Command::new(self.bin_dir.join("rplimportgen"))
                .arg(&def)
                .arg(imports_dir.join(format!("{name}.S")))
                .arg(imports_dir.join(format!("{name}.ld")))
                .stdout(Stdio::null()))
            .map_err(|_| format!("Failed to generate the {name} import stubs"))?;
        }
        let mut imports = Vec::new();
        for ld in files_with_extension(&imports_dir, "ld")? {
            imports.extend(read(&ld)?);
        }
        fs::write(self.lib_dir.join("imports.ld"), imports)
            .map_err(|error| format!("can't write imports.ld: {error}"))
    }

    fn build_libraries(&self) -> Result {
        let wut = self.src(&WUT);
        let libogc = self.src(&LIBOGC);
        let libc = self.sysroot.join("lib/libc.a");
        // The wut sources are checked too, so edits in dev mode get built
        if outdated(
            &self.lib_dir.join("libwut.a"),
            &[
                wut.join(".patched"),
                wut.join("include"),
                wut.join("libraries"),
                self.lib_dir.join("imports.ld"),
                libc.clone(),
                self.script(),
            ],
        ) {
            let mut flags = self.wiiu_cflags();
            flags.extend(
                ["-std=gnu17", "-Wall", "-Wno-unused", "-Wno-format-security"].map(String::from),
            );
            let mut sources = files_with_extension(&self.obj_dir.join("imports"), "S")?;
            sources.extend(source_paths(&wut, WUT_SOURCES));
            self.build_archive("libwut.a", &flags, &sources)?;
        }
        // The programs include gu.h from include/, with the two files it needs
        if outdated(
            &self.lib_dir.join("libgu.a"),
            &[
                libogc.join(".patched"),
                libogc.join("gc"),
                libogc.join("libogc"),
                libc,
                self.script(),
            ],
        ) {
            let mut flags = self.wiiu_cflags();
            flags.extend(["-DGEKKO", "-std=gnu17"].map(String::from));
            flags.extend(include_flags(&[
                libogc.join("gc"),
                libogc.join("gc/ogc"),
                libogc.join("gc/ogc/machine"),
            ]));
            flags.extend(["-Wall", "-Wno-unused"].map(String::from));
            self.build_archive("libgu.a", &flags, &source_paths(&libogc, GU_SOURCES))?;
            let include_dir = self.build_dir.join("include");
            _ = fs::remove_dir_all(&include_dir);
            create_dir(&include_dir)?;
            for header in source_paths(&libogc, GU_HEADERS) {
                copy(&header, &include_dir.join(file_name(&header)))?;
            }
        }
        if outdated(&self.lib_dir.join("libcompiler-rt.a"), &[self.script()]) {
            let mut flags = self.wiiu_cflags();
            flags.push("-std=gnu11".to_owned());
            self.build_archive(
                "libcompiler-rt.a",
                &flags,
                &source_paths(&self.src(&COMPILER_RT), COMPILER_RT_SOURCES),
            )?;
        }
        Ok(())
    }

    /// elf2rpl and rplimportgen from wut-tools, latte-assembler from decaf-emu and our
    /// crates/gtxconv/ and crates/wuhbtool/ run on the host
    fn build_tools(&self) -> Result {
        create_dir(&self.bin_dir)?;
        for tool in ["gtxconv", "wuhbtool"] {
            let root = &self.root_dir;
            if !outdated(
                &self.bin_dir.join(tool),
                &[
                    self.toolchain_dir.join("crates").join(tool),
                    root.join("lib/graphics/image"),
                    root.join("lib/data/deflate"),
                    root.join("lib/data/gzip"),
                    root.join("Cargo.toml"),
                    root.join("Cargo.lock"),
                    root.join("rust-toolchain.toml"),
                    root.join(".cargo/config.toml"),
                ],
            ) {
                continue;
            }
            msg(&format!("Building {tool}"));
            // The tools build with the workspace's toolchain, not the nightly this script runs with
            let mut cargo = Command::new("cargo");
            for variable in CARGO_BUILD_VARIABLES {
                cargo.env_remove(variable);
            }
            run(cargo
                .args(["build", "-q", "--release", "-p", tool, "--manifest-path"])
                .arg(root.join("Cargo.toml"))
                .arg("--target-dir")
                .arg(root.join("target")))
            .map_err(|_| format!("Failed to build {tool}"))?;
            let program = self.bin_dir.join(tool);
            _ = fs::remove_file(&program);
            copy(&root.join("target/release").join(tool), &program)?;
        }

        let tools = self.src(&WUT_TOOLS);
        let tools_inputs = [tools.join(".patched"), tools.join("src")];
        if outdated(&self.bin_dir.join("elf2rpl"), &tools_inputs) {
            msg("Building elf2rpl");
            run(Command::new("c++")
                .args(["-std=c++17", "-O2", "-w", "-DFMT_HEADER_ONLY"])
                .args(include_flags(&[
                    tools.join("src/common"),
                    tools.join("libraries/excmd/src"),
                    tools.join("libraries/fmt/include"),
                ]))
                .arg(tools.join("src/elf2rpl/main.cpp"))
                .arg("-lz")
                .arg("-o")
                .arg(self.bin_dir.join("elf2rpl")))
            .map_err(|_| "Failed to build elf2rpl".to_owned())?;
        }
        if outdated(&self.bin_dir.join("rplimportgen"), &tools_inputs) {
            msg("Building rplimportgen");
            run(Command::new("c++")
                .args(["-std=c++17", "-O2", "-w"])
                .args(include_flags(&[tools.join("src/common")]))
                .arg(tools.join("src/rplimportgen/rplimportgen.cpp"))
                .arg("-o")
                .arg(self.bin_dir.join("rplimportgen")))
            .map_err(|_| "Failed to build rplimportgen".to_owned())?;
        }

        let decaf = self.src(&DECAF_EMU);
        if !outdated(
            &self.bin_dir.join("latte-assembler"),
            &[decaf.join(".patched"), decaf.join("tools"), self.script()],
        ) {
            return Ok(());
        }
        // The assembler parses with this PEG grammar, upstream CMake generates the same header
        let objects_dir = self.obj_dir.join("latte-assembler");
        _ = fs::remove_dir_all(&objects_dir);
        create_dir(&objects_dir)?;
        let grammar = read_to_string(&decaf.join("tools/latte-assembler/resources/grammar.txt"))?;
        write(
            &objects_dir.join("grammar.h"),
            &format!("const char *LatteGrammar = R\"(\n{grammar})\";\n"),
        )?;
        let mut flags = ["-std=c++17", "-O2", "-w", "-DFMT_HEADER_ONLY"]
            .map(String::from)
            .to_vec();
        flags.extend(include_flags(&[
            objects_dir,
            decaf.join("src"),
            decaf.join("src/libgpu"),
            decaf.join("src/libgfd"),
            decaf.join("tools/latte-assembler/src"),
            decaf.join("libraries/fmt/include"),
            decaf.join("libraries/excmd/src"),
            decaf.join("libraries/cpp-peglib"),
            decaf.join("libraries/cnl/include"),
        ]));
        self.build_host(
            "latte-assembler",
            &flags,
            &source_paths(&decaf, LATTE_ASSEMBLER_SOURCES),
            &[],
        )
    }

    /// Builds runner/runner.cpp with Cemu's interpreter and Cafe OS. Cemu's headers include boost,
    /// glm and wxWidgets for things the OS emulation doesn't use, runner/shim/ has the few parts it
    /// does. ENABLE_OPENGL only gives the unused graphics API setting a default.
    fn build_cemu(&self) -> Result {
        self.patch(CEMU.name, CEMU.commit)?;
        let cemu_src = self.src(&CEMU).join("src");
        let runner_dir = self.toolchain_dir.join("runner");
        if !outdated(
            &self.bin_dir.join("cemu-runner"),
            &[
                runner_dir.clone(),
                self.src(&CEMU).join(".patched"),
                cemu_src.clone(),
                self.script(),
            ],
        ) {
            return Ok(());
        }
        let mut flags = [
            "-std=c++20",
            "-O2",
            "-w",
            "-fno-strict-aliasing",
            "-DFMT_HEADER_ONLY",
            "-DEMULATOR_VERSION_MAJOR=2",
            "-DEMULATOR_VERSION_MINOR=6",
            "-DEMULATOR_VERSION_PATCH=0",
        ]
        .map(String::from)
        .to_vec();
        flags.push(format!("-DEMULATOR_HASH={}", CEMU.version));
        // macOS only declares the ucontext functions of Cemu's fibers for X/Open sources
        if cfg!(target_os = "macos") {
            flags.push("-D_XOPEN_SOURCE".to_owned());
        }
        flags.push("-DENABLE_OPENGL".to_owned());
        flags.extend(include_flags(&[
            cemu_src.clone(),
            cemu_src.join("Cafe"),
            runner_dir.join("shim"),
            self.src(&FMT).join("include"),
            self.src(&PUGIXML).join("src"),
        ]));
        flags.push("-include".to_owned());
        flags.push(path_string(&cemu_src.join("Common/precompiled.h")));
        let mut sources = source_paths(&cemu_src, CEMU_SOURCES);
        sources.extend(files_with_extension(
            &cemu_src.join("Cafe/OS/libs/coreinit"),
            "cpp",
        )?);
        sources.push(self.src(&PUGIXML).join("src/pugixml.cpp"));
        sources.push(runner_dir.join("runner.cpp"));
        self.build_host("cemu-runner", &flags, &sources, &["-lz", "-pthread"])
    }

    // MARK: Programs

    /// Runs the nightly cargo for the Wii U with the patched std, after building the toolchain
    fn cargo(&self, args: &[String]) -> Result {
        // The toolchain build reports on stderr, cargo's output stays on stdout
        run(Command::new(current_exe()?)
            .args(["all", "std"])
            .stdout(io::stderr()))?;

        let target = self.root_dir.join("target");
        let lib = |name: &str| self.lib_dir.join(name);
        // Cargo does not otherwise track edits to rust-src or these native link inputs, the hash
        // is like cksum of the cksums of the inputs
        let mut cksums = String::new();
        for input in [
            self.toolchain_dir.join("wiiu.ld"),
            lib("imports.ld"),
            lib("libwut.a"),
            lib("libgu.a"),
            self.sysroot.join("lib/libc.a"),
            lib("libcompiler-rt.a"),
        ] {
            let data = read(&input)?;
            cksums.push_str(&format!("{} {}\n", cksum(&data), data.len()));
        }
        let patched = read_to_string(&self.rust_dir.join(".patched"))?;
        let mut rustflags = vec![
            format!(
                "-Cmetadata={}-{}",
                patched.trim_end(),
                cksum(cksums.as_bytes())
            ),
            format!(
                "-Clink-arg=-T{}",
                path_string(&self.toolchain_dir.join("wiiu.ld"))
            ),
            "-Clink-arg=--undefined=__rpx_start".to_owned(),
            "-Clink-arg=--emit-relocs".to_owned(),
            "-Clink-arg=-znocopyreloc".to_owned(),
            format!("-Clink-arg=-L{}", path_string(&self.lib_dir)),
            "-Clink-arg=--start-group".to_owned(),
        ];
        for library in [
            lib("libwut.a"),
            lib("libgu.a"),
            self.sysroot.join("lib/libc.a"),
            lib("libcompiler-rt.a"),
        ] {
            rustflags.push(format!("-Clink-arg={}", path_string(&library)));
        }
        rustflags.push("-Clink-arg=--end-group".to_owned());

        let array = |items: &[String]| {
            let items = items
                .iter()
                .map(|item| toml_string(item))
                .collect::<Vec<_>>();
            format!("[{}]", items.join(", "))
        };
        let runner = [
            "cargo".to_owned(),
            format!("+{RUST_TOOLCHAIN}"),
            "-Zscript".to_owned(),
            path_string(&self.toolchain_dir.join("make.rs")),
            "run".to_owned(),
        ];
        // Settings go in as command line config, which the runner and build scripts don't inherit
        // like environment variables
        let mut configs = vec![
            format!(
                "build.target={}",
                toml_string(&path_string(
                    &self.toolchain_dir.join("powerpc-nintendo-wiiu.json")
                ))
            ),
            "unstable.build-std=['std', 'panic_abort']".to_owned(),
            "unstable.json-target-spec=true".to_owned(),
            // Unoptimized code is too slow for the console, optimize for size without LTO over the
            // workspace's profiles, its per-package opt-level overrides still apply. The build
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
                "target.powerpc-nintendo-wiiu.rustflags={}",
                array(&rustflags)
            ),
            format!("target.powerpc-nintendo-wiiu.runner={}", array(&runner)),
        ];
        if env::var_os("CARGO_BUILD_BUILD_DIR").is_none() {
            configs.push(format!(
                "build.build-dir={}",
                toml_string(&path_string(&target.join("cargo-build/wiiu")))
            ));
        }

        let end = args
            .iter()
            .position(|arg| arg == "--")
            .unwrap_or(args.len());
        let mut cargo = Command::new("cargo");
        cargo
            .current_dir(&self.cwd)
            .arg(format!("+{RUST_TOOLCHAIN}"))
            .args(&args[..end]);
        for config in configs {
            cargo.arg("--config").arg(config);
        }
        exit_with(
            cargo
                .args(&args[end..])
                // Flags from the environment would replace the Wii U's
                .env_remove("RUSTFLAGS")
                .env_remove("CARGO_ENCODED_RUSTFLAGS")
                .env("__CARGO_TESTS_ONLY_SRC_ROOT", self.rust_dir.join("library"))
                // cc-rs build scripts compile with clang and the Wii U flags
                .env("CC_powerpc_nintendo_wiiu", format!("{}clang", self.llvm))
                .env("CFLAGS_powerpc_nintendo_wiiu", self.c_flags().join(" "))
                .env("AR_powerpc_nintendo_wiiu", format!("{}llvm-ar", self.llvm)),
        )
    }

    /// Converts a program to an RPX file with elf2rpl and starts it in Cemu
    fn run_program(&self, args: &[String]) -> Result {
        let [elf, cemu_args @ ..] = args else {
            return Err("Usage: make.rs run <program.elf> [Cemu options]...".to_owned());
        };
        let elf = fs::canonicalize(self.cwd.join(elf))
            .map_err(|error| format!("can't find {elf}: {error}"))?;
        let elf_path = path_string(&elf);
        let rpx = PathBuf::from(format!(
            "{}.rpx",
            elf_path.strip_suffix(".elf").unwrap_or(&elf_path)
        ));
        run(Command::new(self.bin_dir.join("elf2rpl"))
            .arg(&elf)
            .arg(&rpx)
            .stdout(Stdio::null()))?;
        let cemu = env::var_os("CEMU").map_or_else(
            || {
                PathBuf::from(if cfg!(target_os = "macos") {
                    "/Applications/Cemu.app/Contents/MacOS/Cemu"
                } else {
                    "cemu"
                })
            },
            PathBuf::from,
        );
        exit_with(
            Command::new(cemu)
                .current_dir(&self.cwd)
                .args(cemu_args)
                .arg("-g")
                .arg(&rpx),
        )
    }

    /// Packs a program with the names and images of a metadata folder into a .wuhb
    fn bundle(&self, args: &[String]) -> Result {
        let [rpx, meta, output] = args else {
            return Err(
                "Usage: make.rs bundle <program.rpx> <meta folder> <output.wuhb>".to_owned(),
            );
        };
        let meta = Path::new(meta);
        let ini = read_to_string(&self.cwd.join(meta).join("meta.ini"))?;
        let value = |key: &str| {
            ini.lines()
                .find_map(|line| line.trim_end_matches('\r').strip_prefix(&format!("{key}=")))
                .unwrap_or_default()
                .to_owned()
        };
        let mut wuhbtool = Command::new(self.bin_dir.join("wuhbtool"));
        wuhbtool
            .current_dir(&self.cwd)
            .arg(rpx)
            .arg(output)
            .arg(format!("--name={}", value("longname")))
            .arg(format!("--short-name={}", value("shortname")))
            .arg(format!("--author={}", value("author")));
        for (image, flag) in [
            ("icon.png", "--icon"),
            ("tv.png", "--tv-image"),
            ("drc.png", "--drc-image"),
        ] {
            if self.cwd.join(meta).join(image).is_file() {
                wuhbtool.arg(format!("{flag}={}", path_string(&meta.join(image))));
            }
        }
        exit_with(&mut wuhbtool)
    }

    // MARK: Test

    /// Each guest reports through OSReport and gets its own user folder with an SD card
    fn run_test(&self) -> Result {
        {
            let mut lock = None;
            self.lock(&mut lock)?;
            self.fetch(Fetch::Test)?;
            self.build_cemu()?;
        }
        let cemu_runner = self.bin_dir.join("cemu-runner");
        run(Command::new("make")
            .arg("-C")
            .arg(self.toolchain_dir.join("test/c"))
            .arg("--no-print-directory"))?;
        let user = TempDir::new()?;
        msg("Running the C suite in cemu-runner");
        run(Command::new(&cemu_runner)
            .arg(self.toolchain_dir.join("test/c/target/test.rpx"))
            .args(["test", "60"])
            .arg(user.0.join("c")))?;

        run(Command::new(current_exe()?)
            .args(["cargo", "build", "--locked", "--release", "--manifest-path"])
            .arg(self.toolchain_dir.join("test/rust/Cargo.toml")))?;
        let sdcard = user.0.join("rust/sdcard");
        create_dir(&sdcard)?;
        let rpx = sdcard.join("boot.rpx");
        run(Command::new(self.bin_dir.join("elf2rpl"))
            .arg(
                self.toolchain_dir
                    .join("test/rust/target/powerpc-nintendo-wiiu/release/wiiu-std-test.elf"),
            )
            .arg(&rpx)
            .stdout(Stdio::null()))?;
        msg("Running the Rust suite in cemu-runner");
        run(Command::new(&cemu_runner)
            .arg(&rpx)
            .args(["test", "60"])
            .arg(user.0.join("rust"))
            .arg("suite words"))?;

        msg("Checking panic output and abort in cemu-runner");
        let log_path = user.0.join("panic.log");
        let log = File::create(&log_path)
            .map_err(|error| format!("can't create {}: {error}", log_path.display()))?;
        let log_err = log
            .try_clone()
            .map_err(|error| format!("can't open {}: {error}", log_path.display()))?;
        let status = Command::new(&cemu_runner)
            .arg(&rpx)
            .args(["run", "10"])
            .arg(user.0.join("panic"))
            .arg("panic")
            .stdout(log)
            .stderr(log_err)
            .status()
            .map_err(|error| format!("can't run cemu-runner: {error}"))?;
        let log = read_to_string(&log_path)?;
        print!("{log}");
        if !aborted(status) || !log.contains("wiiu-std-panic-marker") {
            return Err("Rust panic did not print its message and exit with status 134".to_owned());
        }
        msg("All tests passed");
        Ok(())
    }
}

/// Whether a process exited with status 134 like a shell reports an abort
fn aborted(status: ExitStatus) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if status.signal() == Some(6) {
            return true;
        }
    }
    status.code() == Some(134)
}

/// A temporary directory, removed when dropped
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<Self> {
        let dir = env::temp_dir().join(format!("wiiu-toolchain-test.{}", std::process::id()));
        _ = fs::remove_dir_all(&dir);
        create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

// MARK: LLVM

/// Finds LLVM, Apple's clang can't target PowerPC: Homebrew's on macOS, the newest
/// /usr/lib/llvm-* on Linux, else the tools on the PATH. Returns the directory of the LLVM tools
/// with a trailing separator or empty, and ld.lld.
fn find_llvm() -> (String, String) {
    let has = |dir: &Path, tool: &str| {
        dir.join(format!("{tool}{}", env::consts::EXE_SUFFIX))
            .is_file()
    };
    let llvm = if cfg!(target_os = "macos") {
        brew_prefix("llvm")
            .map(|prefix| prefix.join("bin"))
            .filter(|bin| has(bin, "clang"))
    } else if cfg!(target_os = "linux") {
        fs::read_dir("/usr/lib")
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let name = entry.ok()?.file_name();
                let version = name.to_str()?.strip_prefix("llvm-")?.parse::<u32>().ok()?;
                let bin = Path::new("/usr/lib").join(&name).join("bin");
                has(&bin, "clang").then_some((version, bin))
            })
            .max()
            .map(|(_, bin)| bin)
    } else {
        None
    };
    let lld_dirs = llvm.iter().cloned().chain(
        cfg!(target_os = "macos")
            .then(|| brew_prefix("lld").map(|prefix| prefix.join("bin")))
            .flatten(),
    );
    let lld = lld_dirs
        .filter(|dir| has(dir, "ld.lld"))
        .map(|dir| path_string(&dir.join(format!("ld.lld{}", env::consts::EXE_SUFFIX))))
        .next()
        .unwrap_or_else(|| "ld.lld".to_owned());
    let llvm = llvm.map_or_else(String::new, |bin| {
        format!("{}{}", path_string(&bin), std::path::MAIN_SEPARATOR)
    });
    (llvm, lld)
}

/// The prefix of a Homebrew formula, when Homebrew is installed
fn brew_prefix(formula: &str) -> Option<PathBuf> {
    let output = Command::new("brew")
        .args(["--prefix", formula])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let prefix = String::from_utf8(output.stdout).ok()?;
    output
        .status
        .success()
        .then(|| PathBuf::from(prefix.trim()))
}

// MARK: Helpers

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

/// Reports on stderr, the cargo command keeps stdout for cargo
fn msg(message: &str) {
    eprintln!("\x1b[1;34m[toolchain]\x1b[0m {message}");
}

/// The compiled script, to run its commands in a new process
fn current_exe() -> Result<PathBuf> {
    env::current_exe().map_err(|error| format!("can't find this script: {error}"))
}

/// Runs a command in place of this script, exiting with its exit code
fn exit_with(command: &mut Command) -> Result {
    let status = command
        .status()
        .map_err(|error| format!("can't run {command:?}: {error}"))?;
    process::exit(status.code().unwrap_or(1))
}

/// The POSIX cksum CRC of data
fn cksum(data: &[u8]) -> u32 {
    fn update(crc: u32, byte: u8) -> u32 {
        (0..8).fold(crc ^ (u32::from(byte) << 24), |crc, _| {
            if crc & 0x8000_0000 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x04c1_1db7
            }
        })
    }
    let mut crc = data.iter().fold(0, |crc, &byte| update(crc, byte));
    let mut length = data.len();
    while length > 0 {
        crc = update(crc, (length & 0xff) as u8);
        length >>= 8;
    }
    !crc
}

fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn toml_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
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

/// Waits for all started processes, returns whether all started and succeeded
fn wait_all(children: Vec<std::io::Result<Child>>) -> bool {
    let mut succeeded = true;
    for child in children {
        succeeded &= child
            .and_then(|mut child| child.wait())
            .is_ok_and(|status| status.success());
    }
    succeeded
}

/// True when target doesn't exist or any of the inputs, or anything in them, changed after it
fn outdated(target: &Path, inputs: &[PathBuf]) -> bool {
    let Ok(time) = fs::metadata(target).and_then(|metadata| metadata.modified()) else {
        return true;
    };
    inputs.iter().any(|input| newer(input, time))
}

fn newer(path: &Path, time: SystemTime) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    metadata.modified().is_ok_and(|modified| modified > time)
        || metadata.is_dir()
            && fs::read_dir(path)
                .is_ok_and(|entries| entries.flatten().any(|entry| newer(&entry.path(), time)))
}

/// The object file name of a source, with its directory name so equal names don't collide
fn object_name(source: &Path) -> String {
    let dir = source
        .parent()
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy();
    format!("{dir}_{}.o", file_name(source))
}

fn source_paths(base: &Path, sources: Sources) -> Vec<PathBuf> {
    sources
        .iter()
        .flat_map(|(dir, files)| files.iter().map(move |file| base.join(dir).join(file)))
        .collect()
}

fn include_flags(dirs: &[PathBuf]) -> Vec<String> {
    dirs.iter()
        .map(|dir| format!("-I{}", dir.display()))
        .collect()
}

/// The files with an extension in a directory, sorted like a shell glob
fn files_with_extension(dir: &Path, extension: &str) -> Result<Vec<PathBuf>> {
    let mut files = fs::read_dir(dir)
        .map_err(|error| format!("can't read {}: {error}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && !file_name(path).starts_with('.')
                && path.extension().is_some_and(|found| found == extension)
        })
        .collect::<Vec<_>>();
    files.sort();
    Ok(files)
}

fn copy_dir(from: &Path, to: &Path) -> Result {
    create_dir(to)?;
    for entry in
        fs::read_dir(from).map_err(|error| format!("can't read {}: {error}", from.display()))?
    {
        let path = entry
            .map_err(|error| format!("can't read {}: {error}", from.display()))?
            .path();
        let dest = to.join(file_name(&path));
        if path.is_dir() {
            copy_dir(&path, &dest)?;
        } else {
            copy(&path, &dest)?;
        }
    }
    Ok(())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", path.display()))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .expect("path has a file name")
        .to_string_lossy()
        .into_owned()
}

fn path_string(path: &Path) -> String {
    path.display().to_string()
}

fn create_dir(dir: &Path) -> Result {
    fs::create_dir_all(dir).map_err(|error| format!("can't create {}: {error}", dir.display()))
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|error| format!("can't read {}: {error}", path.display()))
}

fn read_to_string(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|error| format!("can't read {}: {error}", path.display()))
}

fn write(path: &Path, contents: &str) -> Result {
    fs::write(path, contents).map_err(|error| format!("can't write {}: {error}", path.display()))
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
