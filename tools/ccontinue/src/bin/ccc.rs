/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../../README.md")]

use std::collections::HashMap;
use std::process::{Command, ExitCode};

use ccontinue::{Transpiler, c_build};

use crate::args::Args;
use crate::temp::TempFileManager;

mod args {
    use small_args::{Cli, Command};

    pub(super) struct Args {
        pub(super) files: Vec<String>,
        pub(super) output: Option<String>,
        pub(super) include_paths: Vec<String>,
        pub(super) flag_source: bool,
        pub(super) flag_compile: bool,
        pub(super) flag_run: bool,
    }

    /// The command line of ccc, which runs `run` with the arguments
    pub(super) fn cli(run: fn(&Args) -> Result<i32, String>) -> Cli<String> {
        let command = Command::new(
            "ccc",
            "Transpile and compile cContinue source files.

Environment:
  CC         Override the platform C compiler
  LD         Linker used by GNU-like compilers
  CFLAGS     Additional C compiler flags
  LDFLAGS    Additional linker flags",
        )
        .args("file", "cContinue or C source files")
        .option("output", "file", "Write output to <file>")
        .short('o')
        .repeated_option("include", "path", "Add an include search path")
        .short('I')
        .flag("source", "Transpile only and emit C source")
        .short('S')
        .flag("compile", "Transpile and compile without linking")
        .short('c')
        .flag("run", "Run the executable after linking")
        .short('r')
        .run(move |args| {
            let exit_code = run(&Args::try_from(args)?)?;
            if exit_code != 0 {
                std::process::exit(exit_code);
            }
            Ok(())
        });
        Cli::single("ccc", env!("CARGO_PKG_VERSION"), command)
    }

    impl TryFrom<&small_args::Args> for Args {
        type Error = String;

        fn try_from(args: &small_args::Args) -> Result<Self, String> {
            let args = Self {
                files: args.values("file").to_vec(),
                output: args.get("output").map(str::to_owned),
                include_paths: args.values("include").to_vec(),
                flag_source: args.flag("source"),
                flag_compile: args.flag("compile"),
                flag_run: args.flag("run"),
            };
            let mode_count = usize::from(args.flag_source)
                + usize::from(args.flag_compile)
                + usize::from(args.flag_run);
            if mode_count > 1 {
                return Err(
                    "options '--source', '--compile', and '--run' cannot be combined".to_owned(),
                );
            }
            if args.files.len() > 1
                && args.output.is_some()
                && (args.flag_source || args.flag_compile)
            {
                return Err(
                    "option '--output' cannot be used with multiple inputs in this mode".to_owned(),
                );
            }
            Ok(args)
        }
    }
}

mod temp {
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    use tempfile::{Builder, TempDir};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    /// Manages temporary file creation with a consistent naming scheme.
    /// Each compiler process gets its own temp_dir/ccontinue/ccc_* workspace.
    pub(super) struct TempFileManager {
        base_dir: TempDir,
    }

    impl TempFileManager {
        /// Creates a manager with a per-process workspace.
        pub(super) fn new() -> Self {
            let parent = std::env::temp_dir().join("ccontinue");
            let base_dir = std::fs::create_dir_all(&parent)
                .and_then(|()| Builder::new().prefix("ccc_").tempdir_in(&parent))
                .unwrap_or_else(|error| {
                    eprintln!("[ERROR] Can't create temp dir: {error}");
                    std::process::exit(1);
                });
            Self { base_dir }
        }

        /// Returns the per-process temporary directory.
        pub(super) fn base_dir(&self) -> &Path {
            self.base_dir.path()
        }

        /// Creates a unique temporary file path with the provided extension.
        pub(super) fn temp_file(&self, extension: &str) -> String {
            let number = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = self.base_dir().join(format!("ccc_{number}{extension}"));
            path.to_str()
                .expect("temp file path is valid UTF-8")
                .to_owned()
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/embedded_std.rs"));

enum SourceInput {
    Transpiled { path: String, source: String },
    Native(String),
}

fn create_transpiler(include_paths: &[String]) -> Transpiler {
    let mut embedded_includes = HashMap::new();
    for &(filename, content) in STD_INCLUDES {
        embedded_includes.insert(filename.to_owned(), content.to_owned());
    }
    let mut transpiler = Transpiler::new(include_paths.to_vec());
    transpiler.set_embedded_includes(embedded_includes);
    transpiler
}

fn transpile_sources(
    transpiler: &mut Transpiler,
    source_paths: &[String],
) -> Result<Vec<SourceInput>, String> {
    source_paths
        .iter()
        .map(|path| {
            if !path.ends_with(".hh") && !path.ends_with(".cc") {
                return Ok(SourceInput::Native(path.clone()));
            }
            transpiler.reset();
            let text = std::fs::read_to_string(path)
                .map_err(|error| format!("can't read {path}: {error}"))?;
            Ok(SourceInput::Transpiled {
                path: path.clone(),
                source: transpiler.transpile(path, path.ends_with(".hh"), &text),
            })
        })
        .collect()
}

fn write_transpiled_sources(
    sources: &[SourceInput],
    output: &Option<String>,
) -> Result<(), String> {
    for source in sources {
        let SourceInput::Transpiled { path, source } = source else {
            continue;
        };
        let output_path = output
            .clone()
            .unwrap_or_else(|| path.replace(".cc", ".c").replace(".hh", ".h"));
        std::fs::write(&output_path, source)
            .map_err(|error| format!("can't write {output_path}: {error}"))?;
    }
    Ok(())
}

// Extracts the standard library C headers for compiler access.
fn setup_std_headers(temp_mgr: &TempFileManager) -> Result<(), String> {
    for &(filename, content) in STD_FILES {
        let dest = temp_mgr.base_dir().join(filename);
        std::fs::write(&dest, content)
            .map_err(|error| format!("can't write standard library file {filename}: {error}"))?;
    }
    Ok(())
}

// Extracts the prebuilt standard library archive.
fn setup_std_archive(temp_mgr: &TempFileManager) -> Result<String, String> {
    let archive = if std::env::var_os("CCONTINUE_SANITIZE_STD").is_some() {
        STD_SANITIZED_ARCHIVE.unwrap_or(STD_ARCHIVE)
    } else {
        STD_ARCHIVE
    };
    let archive_path = temp_mgr.base_dir().join(if BUILD_TARGET.ends_with("msvc") {
        "ccontinue_std.lib"
    } else {
        "libccontinue_std.a"
    });
    std::fs::write(&archive_path, archive)
        .map_err(|error| format!("can't write standard library archive: {error}"))?;

    Ok(archive_path
        .to_str()
        .expect("archive path is valid UTF-8")
        .to_owned())
}

fn compiler_build(temp_mgr: &TempFileManager, include_paths: &[String]) -> cc::Build {
    let mut build = c_build(BUILD_TARGET);
    build
        .cargo_metadata(false)
        .target(BUILD_TARGET)
        .host(BUILD_TARGET)
        .out_dir(temp_mgr.base_dir())
        .opt_level(0)
        .debug(false)
        .static_crt(BUILD_STATIC_CRT)
        .warnings(true)
        .extra_warnings(true)
        .warnings_into_errors(true)
        .includes(include_paths);
    build.flag_if_supported("-Wpedantic");
    build
}

fn object_path(path: &str) -> String {
    std::path::Path::new(path)
        .with_extension(if cfg!(windows) { "obj" } else { "o" })
        .to_str()
        .expect("object path is valid UTF-8")
        .to_owned()
}

// Writes generated sources and compiles them for `-c` when requested.
fn compile_sources(
    temp_mgr: &TempFileManager,
    include_paths: &[String],
    sources: &[SourceInput],
    output: &Option<String>,
    flag_compile: bool,
) -> Result<Vec<String>, String> {
    let mut linker_inputs: Vec<String> = Vec::new();

    for source in sources {
        let path = match source {
            SourceInput::Transpiled { path, .. } | SourceInput::Native(path) => path,
        };
        if ["o", "obj", "a", "lib"].contains(
            &std::path::Path::new(path)
                .extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or_default(),
        ) {
            linker_inputs.push(path.clone());
            continue;
        }

        let source_path = match source {
            SourceInput::Transpiled { source, .. } => {
                let temp_path = temp_mgr.temp_file(".c");
                std::fs::write(&temp_path, source)
                    .map_err(|error| format!("can't write {temp_path}: {error}"))?;
                temp_path
            }
            SourceInput::Native(path) => path.clone(),
        };

        let mut build = compiler_build(temp_mgr, include_paths);
        build.file(&source_path);
        let compiled_objects = build
            .try_compile_intermediates()
            .map_err(|error| format!("compiler failed: {error}"))?;
        let compiled_object = compiled_objects
            .first()
            .expect("one source produces one object file");
        if flag_compile {
            let destination = output.clone().unwrap_or_else(|| object_path(path));
            std::fs::copy(compiled_object, &destination)
                .map_err(|error| format!("can't write {destination}: {error}"))?;
            continue;
        }

        linker_inputs.push(
            compiled_object
                .to_str()
                .expect("object path is valid UTF-8")
                .to_owned(),
        );
    }

    Ok(linker_inputs)
}

fn run_tool(cmd: &mut Command, description: &str) -> Result<(), String> {
    let status = cmd
        .status()
        .map_err(|error| format!("failed to run {description}: {error}"))?;
    if !status.success() {
        return Err(format!("{description} failed with {status}"));
    }
    Ok(())
}

// Compiles and links inputs, then optionally runs the resulting executable.
fn link_and_run(
    linker_inputs: &[String],
    output: &Option<String>,
    files: &[String],
    compiler: &cc::Tool,
    ld: Option<&str>,
    flag_run: bool,
    ldflags: &[String],
) -> Result<i32, String> {
    let exe_path = output.clone().unwrap_or_else(|| {
        let base = &files[0];
        format!(
            "{}{}",
            base.trim_suffix(".cc"),
            std::env::consts::EXE_SUFFIX
        )
    });

    let mut link_cmd = compiler.to_command();
    if let Some(ld) = ld {
        link_cmd.arg(format!("-fuse-ld={ld}"));
    }
    link_cmd
        .args(linker_inputs)
        .args(ldflags)
        .args(["-o", &exe_path]);
    run_tool(&mut link_cmd, "linker")?;

    if flag_run {
        let executable = std::path::Path::new(&exe_path);
        let executable = if executable.is_absolute() {
            executable.to_owned()
        } else {
            std::env::current_dir()
                .map_err(|error| format!("can't resolve executable path: {error}"))?
                .join(executable)
        };
        return Command::new(executable)
            .status()
            .map(|status| status.code().unwrap_or(1))
            .map_err(|error| format!("failed to run executable: {error}"));
    }
    Ok(0)
}

fn env_flags(name: &str) -> Vec<String> {
    std::env::var(name)
        .map(|flags| flags.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default()
}

fn run(args: &Args) -> Result<i32, String> {
    let ld = std::env::var("LD").ok();
    let ldflags = env_flags("LDFLAGS");

    let mut transpiler_include_paths = vec![".".to_owned()];
    transpiler_include_paths.extend(args.include_paths.clone());
    let mut transpiler = create_transpiler(&transpiler_include_paths);
    let sources = transpile_sources(&mut transpiler, &args.files)?;
    if args.flag_source {
        write_transpiled_sources(&sources, &args.output)?;
        return Ok(0);
    }

    let temp_mgr = TempFileManager::new();
    let std_temp_path = temp_mgr
        .base_dir()
        .to_str()
        .expect("std temp dir is valid UTF-8")
        .to_owned();
    let mut include_paths = vec![".".to_owned(), std_temp_path];
    include_paths.extend(args.include_paths.clone());

    setup_std_headers(&temp_mgr)?;

    let compiler = compiler_build(&temp_mgr, &include_paths)
        .try_get_compiler()
        .map_err(|error| format!("can't find C compiler: {error}"))?;
    let mut linker_inputs = compile_sources(
        &temp_mgr,
        &include_paths,
        &sources,
        &args.output,
        args.flag_compile,
    )?;
    if args.flag_compile {
        return Ok(0);
    }
    let std_archive_path = setup_std_archive(&temp_mgr)?;
    linker_inputs.push(std_archive_path);

    // Link and optionally run
    link_and_run(
        &linker_inputs,
        &args.output,
        &args.files,
        &compiler,
        ld.as_deref(),
        args.flag_run,
        &ldflags,
    )
}

fn main() -> ExitCode {
    args::cli(run).run()
}
