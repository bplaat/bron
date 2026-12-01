#!/usr/bin/env -S cargo +nightly-2026-11-14 -Zscript
---
[package]
name = "nds-toolchain"
edition = "2024"
---

/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Builds the Nintendo DS toolchain in ../../target/nds-toolchain/: fetches calico, libnds, libdvm,
//! FatFs, the default ARM7 program, picolibc, ndstool and LLVM's compiler-rt to src/, applies the
//! patches in patches/<name>/ and builds the libraries and the ARM7 program to lib/, picolibc (the C
//! library) in sysroot-arm9/ and sysroot-arm7/ and ndstool to bin/, with the intermediates in
//! build/. The port build scripts run this before they build.
//!
//! Usage: make.rs [command]...
//!   (none)          fetch, patch and build
//!   export-patches  write the commits in target/src/<name>/ back to patches/<name>/
//!   test            build test/c/ and run it headless in melonDS, as a DS and as a DSi
//!   melonds         build melonDS's core library and runner/runner.cpp to target/bin/melonds-runner
//!   clean           remove target/
//!   env             print the LLVM, LLD, CC and AR shell exports, for `eval "$(make.rs env)"`
//!   run <program.nds> [args]...  start a program in melonDS, set MELONDS to use a different one

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::SystemTime;
use std::{env, thread};

/// A repository with a tag (or a commit as version, which fetches that commit), and when given
/// only these paths checked out. Every repo with a patches/<name>/ directory gets patched.
struct Repo {
    name: &'static str,
    url: &'static str,
    version: &'static str,
    commit: &'static str,
    sparse: &'static [&'static str],
}

const REPOS: &[Repo] = &[
    Repo {
        name: "calico",
        url: "https://github.com/devkitPro/calico.git",
        version: "v1.2.0",
        commit: "741ca15cdb7e72de879c20d8f7877633caf92eaf",
        sparse: &[],
    },
    Repo {
        name: "libnds",
        url: "https://github.com/devkitPro/libnds.git",
        version: "v2.0.2",
        commit: "84e6082ce27c87ed218fb369a9944644aa2243a6",
        sparse: &[],
    },
    Repo {
        name: "libdvm",
        url: "https://github.com/devkitPro/libdvm.git",
        version: "v2.1.0",
        commit: "3006b93714b2cac7e052dbc44903b3ef29d2965a",
        sparse: &[],
    },
    Repo {
        name: "fatfs",
        url: "https://github.com/devkitPro/fatfs-mod.git",
        version: "v0.15.3",
        commit: "6d3e8f89202223bf70e957357dd31405b17d1f95",
        sparse: &[],
    },
    Repo {
        name: "default-arm7",
        url: "https://github.com/devkitPro/default-arm7.git",
        version: "v0.8.4",
        commit: "90736cff9026e8f45b87c1b2edd59e197a09828a",
        sparse: &[],
    },
    Repo {
        name: "picolibc",
        url: "https://github.com/picolibc/picolibc.git",
        version: "1.8.12",
        commit: "2ae376c6cdf4fef90ca2388ecf7a07457fa63cff",
        sparse: &[],
    },
    Repo {
        name: "ndstool",
        url: "https://github.com/devkitPro/ndstool.git",
        version: "v2.3.1",
        commit: "76e8b681bb225d945a48852821e03114e6c7ce1c",
        sparse: &[],
    },
    Repo {
        name: "compiler-rt",
        url: "https://github.com/llvm/llvm-project.git",
        version: "llvmorg-23.1.3",
        commit: "0d261d1ca552c95a8f007e061c787ac7132fbcbc",
        sparse: &["/compiler-rt/lib/builtins/"],
    },
];

/// melonDS for runner/runner.cpp, cloned by the melonds and test commands. Its free DSi BIOS,
/// which runs DSi mode without dumps, is newer than its last release, so it's a commit of master.
const MELONDS_REPO: Repo = Repo {
    name: "melonds",
    url: "https://github.com/melonDS-emu/melonDS.git",
    version: "361ffa9501b631d53d7150fe57dec40a8341f664",
    commit: "361ffa9501b631d53d7150fe57dec40a8341f664",
    sparse: &[],
};

// The ARM9 is an ARM946E-S (ARMv5TE) and the ARM7 an ARM7TDMI (ARMv4T), both without floating
// point unit. There is no OS, so no standard library from the host. Code is Thumb unless the file
// is named *.32.c (calico's convention for ARM code), the linker script puts those in fast memory.
// ARMv4T can't switch between ARM and Thumb code in a direct call, so ARM7 calls are long calls
// through a register: lld's stubs for them can end up in the DSi only memory. Each CPU has its own
// picolibc build, _DEFAULT_SOURCE makes it also declare its POSIX and BSD functions.
const ARM9_TARGET: &[&str] = &["--target=armv5te-none-eabi", "-mcpu=arm946e-s", "-mthumb"];
const ARM7_TARGET: &[&str] = &[
    "--target=armv4t-none-eabi",
    "-mcpu=arm7tdmi",
    "-mthumb",
    "-mlong-calls",
];
const COMMON_CFLAGS: &[&str] = &["-ffunction-sections", "-fdata-sections", "-g", "-D__NDS__"];

const CALICO_SOURCES: &[&str] = &[
    "system/{irq,tick,thread_cold,thread_hot.32,mutex,mailbox,dietprint,newlib_syscalls,iosupport,getentropy}.c",
    "arm/{arm-copy-fill.32,arm-context.32,arm-readtp.32}.s",
    "arm/arm-shims.32.c",
    "dev/fugu.32.c",
    "nds/{startup.crt0,tlnc.twl,pxi,smutex.32,keypad,pm,netbuf,gbacart,ntrcard,nitrorom}.c",
    "nds/{utils.crt0,bios,bios.twl,irq_handler.32}.s",
    "dev/wlan.c",
];
const CALICO9_SOURCES: &[&str] = &[
    "arm/arm-cache.32.s",
    "arm/arm-shims-mpu.32.c",
    "nds/arm9/{bootstub_arm9,mpu_setup.crt0,excpt_handler.32}.s",
    "dev/dldi_stub.s",
    "nds/arm9/{sys_startup,arm7_debug,pm_arm9,touch,sound,mic,blk,wlmgr,nitrorom,ovl}.c",
];
const CALICO7_SOURCES: &[&str] = &[
    "nds/arm7/bootstub_arm7.s",
    "nds/arm7/{debug,rtc,spi,pmic,nvram,tsc,env,pm_arm7,touch,mic.32,blk}.c",
    "nds/arm7/{scfg,i2c,mcu,codec,gpio}.twl.c",
    "nds/arm7/{tmio,sdmmc,sdio,blk}.twl.32.c",
    "nds/arm7/sound/{sound,sound_pxi}.c",
];

// libnds without the on-screen keyboard, its graphics need grit
const LIBNDS_SOURCES: &[&str] = &[
    "arm9/{background,boxtest,console,decompress,dynamicArray,exceptionDefault,gl2d,guitarGrip}.c",
    "arm9/{gurumeditation,heapfuncs,image,keys,linkedlist,paddle,pcx,piano,rampak,rumble,sassert}.c",
    "arm9/{shadowRegs,sound,sprite,sprite_alloc,system,trig,video,videoGL,videoGL_base,window}.c",
    "arm9/exceptionEntry.s",
    "arm9/system/cpu_clock.s",
    "common/{card,cardEeprom,dldi,rsa,sha1,timers}.c",
];
const LIBDVM_SOURCES: &[&str] = &[
    "libdvm/source/{dvm_disc,dvm_cache,dvm_volume,dvm_prober,fat_wrappers,fat_driver}.c",
    "libdvm/source/{dvm_calico,nitrofs}.c",
    "fatfs/source/{ff,ffunicode}.c",
];

// The compiler-rt builtins for what the ARM CPUs can't do in instructions: 64-bit integer math,
// division (the ports use the DS divider where it matters) and software floating point. The
// optimized ARM assembly floating point is used where it runs on ARMv5TE (see the patches).
const BUILTINS_SOURCES: &[&str] = &[
    "{ashldi3,ashrdi3,lshrdi3,muldi3,negdi2,cmpdi2,ucmpdi2,mulodi4,mulosi4}.c",
    "{divdi3,moddi3,divmoddi4,udivdi3,umoddi3,udivmoddi4,ctzsi2,ctzdi2,clzdi2,popcountsi2}.c",
    "arm/{divsi3,udivsi3,modsi3,umodsi3,divmodsi4,udivmodsi4,clzsi2}.S",
    "arm/{aeabi_idivmod,aeabi_uidivmod,aeabi_ldivmod,aeabi_uldivmod}.S",
    "arm/aeabi_div0.c",
];
const FLOAT_SOURCES: &[&str] = &[
    "arm/{addsf3,mulsf3,divsf3,adddf3,cmpsf2,cmpdf2,gesf2,gedf2,unordsf2,unorddf2}.S",
    "arm/{extendsfdf2,truncdfsf2,fixsfsi,fixdfsi,fixunssfsi,fixunsdfsi,fixsfdi,fixdfdi}.S",
    "arm/{fixunssfdi,fixunsdfdi,floatsisf,floatsidf,floatunsisf,floatunsidf,floatdisf}.S",
    "arm/{floatdidf,floatundidf}.S",
    "arm/{aeabi_fcmp,aeabi_dcmp,aeabi_cfcmp,aeabi_cdcmp}.S",
    "arm/{aeabi_cfcmpeq_check_nan,aeabi_cdcmpeq_check_nan,aeabi_frsub,aeabi_drsub}.c",
    "arm/{fnan2,fnorm2,funder,dnan2,dnorm2,dunder}.c",
    "muldf3.c",
    "divdf3.c",
    "floatundisf.c",
];

type Result<T = ()> = std::result::Result<T, String>;

fn main() -> ExitCode {
    match make() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("\x1b[1;31m[toolchain]\x1b[0m {error}");
            ExitCode::FAILURE
        }
    }
}

fn make() -> Result {
    let toolchain = Toolchain::new()?;
    let mut commands = env::args().skip(1).collect::<Vec<_>>();
    if commands.is_empty() {
        commands.push("all".to_owned());
    }
    // Held until the script ends, also when a command fails
    let mut lock = None;
    let mut commands = commands.into_iter();
    while let Some(command) = commands.next() {
        match command.as_str() {
            "all" => {
                toolchain.lock(&mut lock)?;
                toolchain.fetch(REPOS.iter().collect())?;
                toolchain.build()?;
            }
            "export-patches" => {
                toolchain.lock(&mut lock)?;
                toolchain.export_patches()?;
            }
            "test" => {
                toolchain.lock(&mut lock)?;
                toolchain.fetch(REPOS.iter().chain([&MELONDS_REPO]).collect())?;
                toolchain.build()?;
                toolchain.run_test()?;
            }
            "melonds" => {
                toolchain.lock(&mut lock)?;
                toolchain.fetch(vec![&MELONDS_REPO])?;
                toolchain.build_melonds()?;
            }
            "clean" => {
                toolchain.lock(&mut lock)?;
                remove_dir(&toolchain.build_dir)?;
            }
            "env" => print!("{}", toolchain.env()),
            // Takes the rest of the arguments
            "run" => return toolchain.run_program(&commands.collect::<Vec<_>>()),
            _ => return Err(format!("Unknown command: {command}")),
        }
    }
    Ok(())
}

struct Toolchain {
    /// This directory, with the patches, runner and tests
    dir: PathBuf,
    build_dir: PathBuf,
    src_dir: PathBuf,
    objects_dir: PathBuf,
    lib_dir: PathBuf,
    bin_dir: PathBuf,
    /// The directory of the LLVM tools with a trailing slash, or empty to use the PATH
    llvm: String,
    /// ld.lld, a full path or the one on the PATH
    lld: String,
}

impl Toolchain {
    fn new() -> Result<Self> {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let root = dir
            .ancestors()
            .nth(2)
            .ok_or("can't find the repository root")?
            .to_owned();
        let build_dir = root.join("target/nds-toolchain");
        let (llvm, lld) = find_llvm();
        Ok(Self {
            src_dir: build_dir.join("src"),
            objects_dir: build_dir.join("build"),
            lib_dir: build_dir.join("lib"),
            bin_dir: build_dir.join("bin"),
            build_dir,
            dir,
            llvm,
            lld,
        })
    }

    /// The shell exports of the LLVM tools, for C programs built with them
    fn env(&self) -> String {
        let llvm = &self.llvm;
        format!(
            "export LLVM='{llvm}'\nexport LLD='{}'\nexport CC='{llvm}clang'\nexport AR='{llvm}llvm-ar'\n",
            self.lld
        )
    }

    fn host_tool(&self, name: &str) -> PathBuf {
        self.bin_dir
            .join(format!("{name}{}", env::consts::EXE_SUFFIX))
    }

    /// Writes target/nds-toolchain/env.mk with the LLVM tools for nds.mk, when they changed
    fn write_env_mk(&self) -> Result {
        let path = self.build_dir.join("env.mk");
        let contents = format!("LLVM := {}\nLLD := {}\n", self.llvm, self.lld);
        if fs::read_to_string(&path).is_ok_and(|current| current == contents) {
            return Ok(());
        }
        create_dir(&self.build_dir)?;
        fs::write(&path, contents)
            .map_err(|error| format!("can't write {}: {error}", path.display()))
    }

    /// Starts a program in melonDS, MELONDS or the installed one
    fn run_program(&self, args: &[String]) -> Result {
        let Some((program, args)) = args.split_first() else {
            return Err("Usage: make.rs run <program.nds> [args]...".to_owned());
        };
        let melonds = env::var("MELONDS").unwrap_or_else(|_| {
            if cfg!(target_os = "macos") {
                "/Applications/melonDS.app/Contents/MacOS/melonDS".to_owned()
            } else {
                "melonDS".to_owned()
            }
        });
        let program =
            fs::canonicalize(program).map_err(|error| format!("can't find {program}: {error}"))?;
        run(Command::new(melonds).arg(program).args(args))
    }

    /// A command run in this directory, like the build steps always were
    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(program);
        command.current_dir(&self.dir);
        command
    }

    fn llvm_command(&self, tool: &str) -> Command {
        self.command(format!("{}{tool}", self.llvm))
    }

    fn src(&self, path: &str) -> PathBuf {
        self.src_dir.join(path)
    }

    fn script(&self) -> PathBuf {
        self.dir.join("make.rs")
    }

    fn sysroot(&self, cpu: u8) -> PathBuf {
        self.build_dir.join(format!("sysroot-arm{cpu}"))
    }

    fn libc_cflags(cpu: u8) -> Vec<String> {
        let mut flags = strings(COMMON_CFLAGS);
        flags.extend(if cpu == 9 {
            strings(&["-DARM9", "-O2"])
        } else {
            strings(&["-DARM7", "-Os"])
        });
        flags
    }

    fn target(cpu: u8) -> Vec<String> {
        strings(if cpu == 9 { ARM9_TARGET } else { ARM7_TARGET })
    }

    /// The flags for code that runs on a CPU (9 or 7)
    fn cflags(&self, cpu: u8) -> Vec<String> {
        let mut flags = Self::target(cpu);
        flags.extend(Self::libc_cflags(cpu));
        flags.extend(strings(&["-nostdlibinc", "-D_DEFAULT_SOURCE"]));
        flags.push(format!("-I{}", self.sysroot(cpu).join("include").display()));
        flags.push(format!("-I{}", self.src("calico/include").display()));
        flags
    }

    fn lib_cflags(&self) -> Vec<String> {
        vec![
            "-std=gnu17".to_owned(),
            "-w".to_owned(),
            format!("-I{}", self.src("libnds/include").display()),
            format!("-I{}", self.src("libdvm/include").display()),
            format!("-I{}", self.src("fatfs/source").display()),
        ]
    }

    /// Only one build at a time, the ports can start one at the same time
    fn lock(&self, lock: &mut Option<File>) -> Result {
        if lock.is_none() {
            *lock = Some(lock_build(&self.build_dir)?);
        }
        Ok(())
    }

    // MARK: Sources

    /// Fetches only the dependencies needed by this command at the same time, before any builds
    /// start
    fn fetch(&self, repos: Vec<&Repo>) -> Result {
        let failed = thread::scope(|scope| {
            let clones = repos
                .into_iter()
                .map(|repo| scope.spawn(move || self.clone(repo)))
                .collect::<Vec<_>>();
            clones.into_iter().fold(false, |failed, clone| {
                match clone.join().expect("clone thread panicked") {
                    Ok(()) => failed,
                    Err(error) => {
                        eprintln!("\x1b[1;31m[toolchain]\x1b[0m {error}");
                        true
                    }
                }
            })
        });
        if failed {
            return Err("Failed to clone Nintendo DS toolchain dependencies".to_owned());
        }
        Ok(())
    }

    /// Clones a tag of a repo to src/ (unless present) and verifies its commit, when sparse
    /// paths are given only those are checked out
    fn clone(&self, repo: &Repo) -> Result {
        let dir = self.src(repo.name);
        if dir.is_dir() {
            return Ok(());
        }
        msg(&format!("Cloning {} {}", repo.name, repo.version));
        let part = dir.with_file_name(format!("{}.part", repo.name));
        remove_dir(&part)?;
        let git = |args: &[&str]| run(Command::new("git").arg("-C").arg(&part).args(args));
        if repo.version == repo.commit {
            run(Command::new("git").args(["init", "-q"]).arg(&part))?;
            git(&["config", "core.autocrlf", "false"])?;
            git(&["fetch", "-q", "--depth", "1", repo.url, repo.commit])?;
            git(&[
                "-c",
                "advice.detachedHead=false",
                "checkout",
                "-q",
                "FETCH_HEAD",
            ])?;
        } else {
            let mut clone = Command::new("git");
            clone.args([
                "-c",
                "advice.detachedHead=false",
                "clone",
                "--config",
                "core.autocrlf=false",
                "-q",
                "--depth",
                "1",
            ]);
            clone.args(["--branch", repo.version]);
            if !repo.sparse.is_empty() {
                clone.args(["--filter=blob:none", "--sparse"]);
            }
            // LLVM's annotated release tags make git warn that the tag "is not a commit", which
            // it is, a failed clone shows in the commit check
            if let Ok(output) = clone
                .arg(repo.url)
                .arg(&part)
                .stderr(Stdio::piped())
                .output()
            {
                for line in String::from_utf8_lossy(&output.stderr).lines() {
                    if !line.contains("is not a commit") {
                        eprintln!("{line}");
                    }
                }
            }
            if !repo.sparse.is_empty() {
                let mut args = vec!["sparse-checkout", "set", "--no-cone"];
                args.extend(repo.sparse);
                git(&args)?;
            }
        }
        if capture(
            Command::new("git")
                .arg("-C")
                .arg(&part)
                .args(["rev-parse", "HEAD"]),
        )
        .is_ok_and(|head| head.trim() == repo.commit)
        {
            rename(&part, &dir)
        } else {
            Err(format!(
                "Unexpected commit for {} {}",
                repo.name, repo.version
            ))
        }
    }

    /// Applies the patches of a repo as commits on top of the upstream tag, again when they changed
    fn patch(&self, repo: &Repo) -> Result {
        let dir = self.src(repo.name);
        let patched = dir.join(".patched");
        let patches_dir = self.dir.join("patches").join(repo.name);
        if !outdated(&patched, &[&patches_dir]) {
            return Ok(());
        }
        let git = |args: &[&str]| self.command("git").arg("-C").arg(&dir).args(args).output();
        let output = |args: &[&str]| {
            git(args).map_or_else(
                |_| String::new(),
                |output| String::from_utf8_lossy(&output.stdout).into_owned(),
            )
        };
        // Applying resets target/src/<name>/, so stop when it has work that isn't exported yet
        let applied = fs::read_to_string(&patched).unwrap_or_default();
        if !applied.is_empty()
            && (!output(&["status", "--porcelain", "--untracked-files=no"]).is_empty()
                || output(&["rev-parse", "HEAD"]).trim() != applied.trim())
        {
            return Err(format!(
                "target/src/{0}/ has changes that aren't in patches/{0}/, run ./make.rs \
                 export-patches or remove target/src/{0}/",
                repo.name
            ));
        }
        msg(&format!("Applying {} patches", repo.name));
        let run_git = |args: &[&str]| run(self.command("git").arg("-C").arg(&dir).args(args));
        // git am keeps the authors of the patches, but needs a committer identity
        if output(&["config", "user.email"]).trim().is_empty() {
            run_git(&["config", "user.name", "Bastiaan van der Plaat"])?;
            run_git(&["config", "user.email", "bastiaan.v.d.plaat@gmail.com"])?;
        }
        run_git(&["config", "commit.gpgsign", "false"])?;
        run(self
            .command("git")
            .arg("-C")
            .arg(&dir)
            .args(["tag", "-f", "upstream", repo.commit])
            .stdout(Stdio::null()))?;
        // A patch that failed to apply leaves git am half done, start over
        _ = git(&["am", "--abort"]);
        run_git(&["reset", "-q", "--hard", "upstream"])?;
        // Preserve intentional CRLF in MIME-encoded patches without warning about it
        let patches = files_with_extension(&patches_dir, "patch")?;
        let applied = run(self
            .command("git")
            .arg("-C")
            .arg(&dir)
            .args([
                "am",
                "-q",
                "--keep-cr",
                "--quoted-cr=nowarn",
                "--whitespace=nowarn",
            ])
            .args(&patches));
        if applied.is_err() {
            _ = run_git(&["am", "--abort"]);
            _ = fs::remove_file(&patched);
            return Err(format!("Failed to apply the {} patches", repo.name));
        }
        // Remembers the applied commit, so the check above sees new work
        write(&patched, &output(&["rev-parse", "HEAD"]))
    }

    fn patch_all(&self) -> Result {
        for repo in REPOS {
            if self.dir.join("patches").join(repo.name).is_dir() {
                self.patch(repo)?;
            }
        }
        Ok(())
    }

    /// Writes the commits on top of upstream back to patches/<name>/
    fn export_patches(&self) -> Result {
        for repo in REPOS.iter().chain([&MELONDS_REPO]) {
            let dir = self.src(repo.name);
            let patches_dir = self.dir.join("patches").join(repo.name);
            if !patches_dir.is_dir() {
                continue;
            }
            // melonDS is only there once the melonds command ran
            if repo.name == MELONDS_REPO.name && !dir.is_dir() {
                continue;
            }
            if !dir.join(".git").is_dir() {
                return Err(format!("No patched {}, run ./make.rs first", repo.name));
            }
            for patch in files_with_extension(&patches_dir, "patch")? {
                remove_file(&patch)?;
            }
            let git = || {
                let mut command = Command::new("git");
                command.arg("-C").arg(&dir);
                command
            };
            run(git()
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
                &capture(git().args(["rev-parse", "HEAD"]))?,
            )?;
            let count = capture(git().args(["rev-list", "--count", "upstream..HEAD"]))?;
            msg(&format!("Exported {} {} patches", count.trim(), repo.name));
        }
        Ok(())
    }

    // MARK: Libraries

    fn build(&self) -> Result {
        self.write_env_mk()?;
        self.patch_all()?;
        self.build_libraries()?;
        self.build_arm7()?;
        self.build_ndstool()
    }

    /// Builds picolibc with meson for a CPU (9 or 7) and installs its headers and libc.a, which
    /// includes the math library, in target/nds-toolchain/sysroot-arm<cpu>/
    fn build_picolibc(&self, cpu: u8) -> Result {
        let sysroot = self.sysroot(cpu);
        let build = self.objects_dir.join(format!("picolibc{cpu}"));
        let picolibc = self.src("picolibc");
        // The sources are checked too, so edits in target/src/ get built
        let inputs = [".patched", "libc", "libm", "meson.build"].map(|path| picolibc.join(path));
        let mut inputs = inputs.iter().map(PathBuf::as_path).collect::<Vec<_>>();
        let script = self.script();
        inputs.push(&script);
        if !outdated(&sysroot.join("lib/libc.a"), &inputs) {
            return Ok(());
        }
        msg(&format!("Building picolibc for the ARM{cpu}"));
        create_dir(&self.objects_dir)?;
        let mut compiler = vec![format!("{}clang", self.llvm)];
        compiler.extend(Self::target(cpu));
        compiler.push("-nostdlib".to_owned());
        let cross_file = build.with_file_name(format!("picolibc{cpu}.txt"));
        let llvm = &self.llvm;
        write(
            &cross_file,
            &format!(
                "[binaries]\nc = {}\nc_ld = 'lld'\nar = '{llvm}llvm-ar'\nnm = '{llvm}llvm-nm'\n\
                 strip = '{llvm}llvm-strip'\n\n[host_machine]\nsystem = 'none'\ncpu_family = 'arm'\n\
                 cpu = '{}'\nendian = 'little'\n\n[properties]\nskip_sanity_check = true\n",
                meson_array(&compiler),
                if cpu == 9 { "arm946e-s" } else { "arm7tdmi" },
            ),
        )?;
        remove_dir(&build)?;
        remove_dir(&sysroot)?;
        // calico starts the program and runs threads without thread-local storage, so picolibc gets a
        // global errno and calico's locks. stdin, stdout and stderr are the file descriptors 0 to 2 of
        // the devoptab devices.
        run(self
            .command("meson")
            .arg("setup")
            .arg(&build)
            .arg(&picolibc)
            .arg("--cross-file")
            .arg(&cross_file)
            .arg("--prefix")
            .arg(&sysroot)
            .args([
                "--includedir",
                "include",
                "--libdir",
                "lib",
                "--buildtype",
                "plain",
            ])
            .arg(format!("-Dc_args={}", meson_array(&Self::libc_cflags(cpu))))
            .args([
                "-Dmultilib=false",
                "-Dpicocrt=false",
                "-Dsemihost=false",
                "-Dtests=false",
                "-Dspecsdir=none",
                "-Dthread-local-storage=false",
                "-Dposix-console=true",
                "-Dfast-bufio=true",
                "-Dstdio-exit-flush=true",
                "-Dformat-default=double",
                "-Dio-long-long=true",
            ])
            .stdout(Stdio::null()))
        .map_err(|error| format!("Failed to configure picolibc: {error}"))?;
        run(self
            .command("meson")
            .arg("install")
            .arg("-C")
            .arg(&build)
            .stdout(Stdio::null()))
        .map_err(|error| format!("Failed to build picolibc: {error}"))
    }

    /// Compiles sources at the same time and archives them to target/lib/<library>, objects keep
    /// the suffixes of their source (like .32 and .twl) the linker scripts look for
    fn build_archive(&self, library: &str, flags: &[String], sources: &[PathBuf]) -> Result {
        let archive = self.lib_dir.join(library);
        let objects_dir = self.objects_dir.join(library.trim_end_matches(".a"));
        msg(&format!("Building {library}"));
        remove_dir(&objects_dir)?;
        create_dir(&objects_dir)?;
        let mut compiles = Vec::<(Option<Child>, PathBuf)>::new();
        for source in sources {
            let parent = file_name(source.parent().expect("source has a directory"));
            let stem = source
                .file_stem()
                .expect("source has a name")
                .to_string_lossy();
            let object = objects_dir.join(format!("{parent}_{stem}.o"));
            let mut command = self.llvm_command("clang");
            command.args(flags);
            // clang can't inline calico's Thumb functions into its MK_CODE32 ARM functions, so
            // files with those are ARM code
            let name = file_name(source);
            if name.ends_with(".s") || name.ends_with(".S") {
                command.args(["-x", "assembler-with-cpp"]);
            } else if name.ends_with(".32.c")
                || fs::read(source)
                    .is_ok_and(|code| code.windows(9).any(|part| part == b"MK_CODE32"))
            {
                command.arg("-marm");
            }
            let child = command
                .arg("-c")
                .arg(source)
                .arg("-o")
                .arg(&object)
                .spawn()
                .ok();
            compiles.push((child, object));
        }
        let mut failed = false;
        for (child, _) in &mut compiles {
            failed |= !child
                .as_mut()
                .is_some_and(|child| child.wait().is_ok_and(|status| status.success()));
        }
        if failed {
            return Err(format!("Failed to compile {library}"));
        }
        remove_file(&archive)?;
        create_dir(&self.lib_dir)?;
        run(self
            .llvm_command("llvm-ar")
            .arg("rcs")
            .arg(&archive)
            .args(compiles.iter().map(|(_, object)| object)))
    }

    fn build_libraries(&self) -> Result {
        self.build_picolibc(9)?;
        self.build_picolibc(7)?;
        let script = self.script();
        let calico_dir = self.src("calico");
        let calico = |extra: &[&str]| {
            let mut patterns = CALICO_SOURCES.to_vec();
            patterns.extend(extra);
            prefixed(&calico_dir.join("source"), &patterns)
        };
        let libc = |cpu: u8| self.sysroot(cpu).join("lib/libc.a");
        let lib_flags = |cpu: u8, extra: &[&str]| {
            let mut flags = self.cflags(cpu);
            flags.extend(self.lib_cflags());
            flags.extend(strings(extra));
            flags
        };
        // The library sources are checked too, so edits in target/src/ get built
        let calico_inputs = [calico_dir.join("source"), calico_dir.join("include")];
        for (cpu, sources) in [(9, CALICO9_SOURCES), (7, CALICO7_SOURCES)] {
            let library = format!("libcalico{cpu}.a");
            let libc = libc(cpu);
            if outdated(
                &self.lib_dir.join(&library),
                &[&calico_inputs[0], &calico_inputs[1], &libc, &script],
            ) {
                self.build_archive(&library, &lib_flags(cpu, &[]), &calico(sources))?;
            }
        }

        let libnds = self.src("libnds");
        if outdated(
            &self.lib_dir.join("libnds9.a"),
            &[
                &libnds.join("source"),
                &libnds.join("include"),
                &libc(9),
                &script,
            ],
        ) {
            // The console font is embedded as it is
            let generated = self.objects_dir.join("generated");
            create_dir(&generated)?;
            write(
                &generated.join("default_font_bin.h"),
                "extern const unsigned char default_font_bin[];\n",
            )?;
            let font = generated.join("default_font.s");
            write(
                &font,
                &format!(
                    ".section .rodata.default_font_bin, \"a\"\n.global default_font_bin\n.balign 4\n\
                     default_font_bin:\n.incbin \"{}\"\n",
                    libnds.join("source/arm9/default_font.bin").display()
                ),
            )?;
            let mut sources = prefixed(&libnds.join("source"), LIBNDS_SOURCES);
            sources.push(font);
            let include = format!("-I{}", generated.display());
            self.build_archive(
                "libnds9.a",
                &lib_flags(9, &["-DNDEBUG", &include]),
                &sources,
            )?;
        }

        let libdvm = self.src("libdvm");
        if outdated(
            &self.lib_dir.join("libdvm.a"),
            &[
                &libdvm.join("source"),
                &libdvm.join("include"),
                &self.src("fatfs/source"),
                &libc(9),
                &script,
            ],
        ) {
            let flags = lib_flags(
                9,
                &[
                    "-DLIBDVM_BUFFER_ALIGN=32",
                    "-DLIBDVM_WITH_CACHE_COPY",
                    "-DLIBDVM_WITH_ALIGNED_ACCESS",
                ],
            );
            self.build_archive("libdvm.a", &flags, &prefixed(&self.src_dir, LIBDVM_SOURCES))?;
        }

        let builtins_dir = self.src("compiler-rt/compiler-rt/lib/builtins");
        for cpu in [9, 7] {
            let library = format!("libcompiler-rt{cpu}.a");
            if outdated(&self.lib_dir.join(&library), &[&builtins_dir, &script]) {
                let mut flags = self.cflags(cpu);
                flags.extend(strings(&["-marm", "-std=gnu11", "-w"]));
                let mut sources = prefixed(&builtins_dir, BUILTINS_SOURCES);
                if cpu == 9 {
                    sources.extend(prefixed(&builtins_dir, FLOAT_SOURCES));
                }
                self.build_archive(&library, &flags, &sources)?;
            }
        }
        Ok(())
    }

    /// The default ARM7 program with the SD card (DSi) and DLDI storage and sound drivers, the
    /// ARM9 runs the ports and talks to it through calico
    fn build_arm7(&self) -> Result {
        let objects_dir = self.objects_dir.join("ds7");
        let elf = self.lib_dir.join("ds7.elf");
        let libraries = [
            self.lib_dir.join("libcalico7.a"),
            self.sysroot(7).join("lib/libc.a"),
            self.lib_dir.join("libcompiler-rt7.a"),
        ];
        let default_arm7 = self.src("default-arm7");
        let linker_script = self.src("calico/share/ds7.ld");
        let mut inputs = libraries.iter().map(PathBuf::as_path).collect::<Vec<_>>();
        inputs.extend([default_arm7.as_path(), &linker_script]);
        if !outdated(&elf, &inputs) {
            return Ok(());
        }
        msg("Building ds7.elf");
        create_dir(&objects_dir)?;
        let object = objects_dir.join("arm7_main.o");
        run(self
            .llvm_command("clang")
            .args(self.cflags(7))
            .args(["-Wall", "-DENABLE_BLKDEV", "-DENABLE_SOUND", "-c"])
            .arg(default_arm7.join("arm7_main.c"))
            .arg("-o")
            .arg(&object))?;
        run(self
            .command(&self.lld)
            .arg("-T")
            .arg(&linker_script)
            .args([
                "--gc-sections",
                "--nmagic",
                "--section-start=.main=0x02ff0000",
            ])
            .arg(&object)
            .arg("--start-group")
            .args(&libraries)
            .arg("--end-group")
            .arg("-o")
            .arg(&elf))
    }

    /// ndstool runs on the host, it puts the ARM9 and ARM7 programs, the icon and NitroFS in a .nds
    fn build_ndstool(&self) -> Result {
        let ndstool = self.host_tool("ndstool");
        let source_dir = self.src("ndstool/source");
        if !outdated(&ndstool, &[&source_dir, &self.script()]) {
            return Ok(());
        }
        msg("Building ndstool");
        let objects_dir = self.objects_dir.join("ndstool");
        create_dir(&self.bin_dir)?;
        create_dir(&objects_dir)?;
        for source in files_with_extension(&source_dir, "c")? {
            let stem = source
                .file_stem()
                .expect("source has a name")
                .to_string_lossy();
            run(self
                .command(host_compiler("cc", "clang"))
                .args(["-O2", "-w", "-c"])
                .arg(&source)
                .arg("-o")
                .arg(objects_dir.join(format!("{stem}.o"))))?;
        }
        let version = REPOS
            .iter()
            .find(|repo| repo.name == "ndstool")
            .expect("ndstool is a repo")
            .version
            .trim_start_matches('v');
        run(self
            .command(host_compiler("c++", "clang++"))
            .args(["-O2", "-w"])
            .arg(format!("-DPACKAGE_VERSION=\"{version}\""))
            .args(files_with_extension(&source_dir, "cpp")?)
            .args(files_with_extension(&objects_dir, "o")?)
            .arg("-o")
            .arg(&ndstool))
    }

    // MARK: Test

    /// Builds test/c/ with the toolchain and runs it headless in melonds-runner, as a DS with an
    /// R4 card and as a DSi with an SD card, both holding the ROM in test/c/target/sd/, the runner
    /// reads the results from RAM and fails when a check fails
    fn run_test(&self) -> Result {
        let target = self.dir.join("test/c/target");
        self.build_melonds()?;
        run(self
            .command("make")
            .arg("-C")
            .arg(self.dir.join("test/c"))
            .arg("--no-print-directory"))?;
        let symbols = capture(self.llvm_command("llvm-nm").arg(target.join("test.elf")))?;
        let address = symbols
            .lines()
            .find_map(
                |line| match line.split_whitespace().collect::<Vec<_>>()[..] {
                    [address, _, "test_results"] => Some(address.to_owned()),
                    _ => None,
                },
            )
            .ok_or("Missing test results symbol")?;
        let sd = target.join("sd");
        remove_dir(&sd)?;
        create_dir(&sd)?;
        let rom = sd.join("test.nds");
        fs::copy(target.join("test.nds"), &rom)
            .map_err(|error| format!("can't copy test.nds: {error}"))?;
        for (name, options) in [
            ("a DS", &[][..]),
            ("a DSi", &["--dsi"][..]),
            ("a DS with synthetic microphone noise", &["--mic-noise"][..]),
            (
                "a DSi with synthetic microphone noise",
                &["--dsi", "--mic-noise"][..],
            ),
        ] {
            msg(&format!("Running the test in melonDS as {name}"));
            run(self
                .command(self.bin_dir.join("melonds-runner"))
                .args(options)
                .arg("--fat")
                .arg(&sd)
                .arg(&rom)
                .arg(format!("test {address} 3600")))?;
        }
        msg("All tests passed");
        Ok(())
    }

    /// Builds melonDS's core library, without its frontend, JIT, OpenGL renderer and GDB stub, and
    /// the runner on it, which plays a program headless and takes screenshots
    fn build_melonds(&self) -> Result {
        let objects_dir = self.objects_dir.join("melonds");
        if Command::new("cmake").arg("--version").output().is_err() {
            return Err("Install cmake and ninja to build melonDS".to_owned());
        }
        self.patch(&MELONDS_REPO)?;
        if !objects_dir.join("build.ninja").is_file() {
            run(self
                .command("cmake")
                .arg("-S")
                .arg(self.src("melonds"))
                .arg("-B")
                .arg(&objects_dir)
                .args(["-G", "Ninja", "-Wno-dev", "-DCMAKE_BUILD_TYPE=Release"])
                .args([
                    "-DBUILD_QT_SDL=OFF",
                    "-DENABLE_JIT=OFF",
                    "-DENABLE_OGLRENDERER=OFF",
                ])
                .args(["-DENABLE_GDBSTUB=OFF", "-DENABLE_LTO_RELEASE=OFF"])
                .stdout(Stdio::null()))?;
        }
        msg("Building melonDS");
        run(self
            .command("ninja")
            .arg("-C")
            .arg(&objects_dir)
            .args(["core", "teakra"])
            .stdout(Stdio::null()))?;
        let runner = self.bin_dir.join("melonds-runner");
        let runner_source = self.dir.join("runner/runner.cpp");
        let core = objects_dir.join("src/libcore.a");
        if !outdated(&runner, &[&runner_source, &core]) {
            return Ok(());
        }
        msg("Building melonds-runner");
        create_dir(&self.bin_dir)?;
        run(self
            .command("c++")
            .args([
                "-std=c++17",
                "-O2",
                "-Wall",
                "-Wextra",
                "-fwrapv",
                "-isystem",
            ])
            .arg(self.src("melonds/src"))
            .arg("-isystem")
            .arg(objects_dir.join("src"))
            .arg(&runner_source)
            .arg(&core)
            .arg(objects_dir.join("src/teakra/src/libteakra.a"))
            .args(["-lz", "-lpthread", "-o"])
            .arg(&runner))
    }
}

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

// MARK: Helpers

fn host_compiler(unix: &str, windows: &str) -> std::ffi::OsString {
    env::var_os(if windows == "clang" {
        "HOST_CC"
    } else {
        "HOST_CXX"
    })
    .unwrap_or_else(|| if cfg!(windows) { windows } else { unix }.into())
}

/// Finds LLVM: Homebrew's on macOS, as Apple's clang can't target ARM bare metal, the newest
/// /usr/lib/llvm-* on Linux, else the tools on the PATH. Returns the directory of the LLVM tools
/// with a trailing separator or empty, and ld.lld
fn find_llvm() -> (String, String) {
    let has = |dir: &Path, tool: &str| {
        dir.join(format!("{tool}{}", env::consts::EXE_SUFFIX))
            .is_file()
    };
    let brew_bin = |formula: &str| {
        capture(Command::new("brew").args(["--prefix", formula]))
            .ok()
            .map(|prefix| Path::new(prefix.trim()).join("bin"))
    };
    let mut dirs = Vec::new();
    if cfg!(target_os = "macos") {
        dirs.extend(brew_bin("llvm"));
    } else if cfg!(target_os = "linux") {
        let mut versions = fs::read_dir("/usr/lib")
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let version = entry
                    .file_name()
                    .to_str()?
                    .strip_prefix("llvm-")?
                    .parse::<u32>()
                    .ok()?;
                Some((version, entry.path().join("bin")))
            })
            .collect::<Vec<_>>();
        versions.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
        dirs.extend(versions.into_iter().map(|(_, dir)| dir));
    }
    let llvm = dirs.into_iter().find(|dir| has(dir, "clang"));
    let mut lld_dirs = llvm.iter().cloned().collect::<Vec<_>>();
    if cfg!(target_os = "macos") {
        lld_dirs.extend(brew_bin("lld"));
    }
    let lld = lld_dirs.iter().find(|dir| has(dir, "ld.lld")).map_or_else(
        || format!("ld.lld{}", env::consts::EXE_SUFFIX),
        |dir| {
            dir.join(format!("ld.lld{}", env::consts::EXE_SUFFIX))
                .to_string_lossy()
                .replace('\\', "/")
        },
    );
    let llvm = llvm.map_or_else(String::new, |dir| {
        format!("{}/", dir.to_string_lossy().replace('\\', "/"))
    });
    (llvm, lld)
}

fn msg(message: &str) {
    println!("\x1b[1;34m[toolchain]\x1b[0m {message}");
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

/// True when target doesn't exist or any of the paths, or a file in them, changed after it
fn outdated(target: &Path, paths: &[&Path]) -> bool {
    let Ok(built) = fs::metadata(target).and_then(|metadata| metadata.modified()) else {
        return true;
    };
    paths.iter().any(|path| newer(path, built))
}

fn newer(path: &Path, time: SystemTime) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    metadata.modified().is_ok_and(|modified| modified > time)
        || (metadata.is_dir()
            && fs::read_dir(path).is_ok_and(|entries| {
                entries
                    .filter_map(|entry| entry.ok())
                    .any(|entry| newer(&entry.path(), time))
            }))
}

/// Expands one shell brace group: a/{b,c}.s is a/b.s and a/c.s
fn brace(pattern: &str) -> Vec<String> {
    match (pattern.find('{'), pattern.find('}')) {
        (Some(start), Some(end)) => pattern[start + 1..end]
            .split(',')
            .map(|part| format!("{}{part}{}", &pattern[..start], &pattern[end + 1..]))
            .collect(),
        _ => vec![pattern.to_owned()],
    }
}

/// The sources of brace patterns in a directory
fn prefixed(dir: &Path, patterns: &[&str]) -> Vec<PathBuf> {
    patterns
        .iter()
        .flat_map(|pattern| brace(pattern))
        .map(|source| dir.join(source))
        .collect()
}

/// Quotes the arguments as a meson array
fn meson_array(args: &[String]) -> String {
    let args = args
        .iter()
        .map(|arg| format!("'{arg}'"))
        .collect::<Vec<_>>();
    format!("[{}]", args.join(", "))
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

/// The files with an extension in a directory, sorted like a shell glob
fn files_with_extension(dir: &Path, extension: &str) -> Result<Vec<PathBuf>> {
    let mut files = fs::read_dir(dir)
        .map_err(|error| format!("can't read {}: {error}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && !file_name(path).starts_with('.')
                && path.extension().is_some_and(|ext| ext == extension)
        })
        .collect::<Vec<_>>();
    files.sort();
    Ok(files)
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

fn remove_dir(dir: &Path) -> Result {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("can't remove {}: {error}", dir.display()))
        }
        _ => Ok(()),
    }
}

fn remove_file(file: &Path) -> Result {
    match fs::remove_file(file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("can't remove {}: {error}", file.display()))
        }
        _ => Ok(()),
    }
}

fn write(path: &Path, contents: &str) -> Result {
    File::create(path)
        .and_then(|mut file| std::io::Write::write_all(&mut file, contents.as_bytes()))
        .map_err(|error| format!("can't write {}: {error}", path.display()))
}

fn rename(from: &Path, to: &Path) -> Result {
    fs::rename(from, to)
        .map_err(|error| format!("can't move {} to {}: {error}", from.display(), to.display()))
}
