/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashSet;
use std::env::consts::{DLL_SUFFIX, EXE_SUFFIX};
use std::fmt::Write;
use std::fs::{self};
use std::process::{Command, exit};

use regex::{Regex, regex};

use crate::args::Profile;
use crate::bobje::{Bobje, PackageType};
use crate::command::{Cmd, split_flags};
use crate::executor::ExecutorBuilder;
use crate::manifest::{Dependency, LibraryType};
use crate::utils::write_file_when_different;

// MARK: Cx vars
struct CxVars {
    asflags: Vec<String>,
    cflags: Vec<String>,
    ldflags: Vec<String>,
    libs: Vec<String>,
    cc: String,
    cxx: String,
    ld: String,
    ar: String,
    strip: String,
}

impl CxVars {
    fn new(bobje: &Bobje) -> Self {
        let use_llvm = cfg!(any(target_os = "macos", windows));
        let build = &bobje.manifest.build;
        let out_dir = bobje.out_dir_with_target();
        let target_flag = bobje
            .target
            .as_ref()
            .filter(|_| use_llvm)
            .map(|target| format!("--target={target}"));

        // Asflags
        let mut asflags = split_flags(&build.asflags);
        asflags.extend(target_flag.clone());

        // Cflags
        let mut cflags = split_flags(match bobje.profile {
            Profile::Debug => "-g -DDEBUG",
            Profile::Release => "-Os -DRELEASE",
            Profile::Test => "-g -DDEBUG -DTEST",
        });
        cflags.extend(split_flags("-Wall -Wextra -Wpedantic -Werror"));
        cflags.push(format!("-I{out_dir}/include"));
        cflags.extend(target_flag);
        cflags.extend(split_flags(&build.cflags));

        // Ldflags
        let mut ldflags = split_flags(&build.ldflags);
        if let Some(entry) = &build.entry {
            ldflags.extend(["-e".to_string(), entry.clone()]);
            if !cfg!(target_os = "macos") {
                ldflags.push("-nostartfiles".to_string());
            }
        }

        // Libs
        let mut libs = vec![format!("-L{out_dir}")];
        if cfg!(target_os = "macos") {
            libs.extend(["-syslibroot".to_string(), macos_sdk_path()]);
        }
        for dep in bobje.manifest.dependencies.values() {
            match dep {
                Dependency::Framework { framework } if cfg!(target_os = "macos") => {
                    libs.extend(["-framework".to_string(), framework.clone()]);
                }
                Dependency::Library { library } => libs.push(format!("-l{library}")),
                Dependency::PkgConfig { pkg_config } => {
                    cflags.extend(run_pkg_config("--cflags", pkg_config));
                    libs.extend(run_pkg_config("--libs", pkg_config));
                }
                _ => {}
            }
        }

        // Find correct toolchain
        let prefix = match &bobje.target {
            Some(target) if !use_llvm => {
                let prefix = target.replace("-unknown-linux-gnu", "-linux-gnu");
                if prefix == format!("{}-linux-gnu", std::env::consts::ARCH) {
                    String::new()
                } else {
                    format!("{prefix}-")
                }
            }
            _ => String::new(),
        };
        let (cc, cxx) = if use_llvm {
            ("clang", "clang++")
        } else {
            ("gcc", "g++")
        };
        let tool = |name: &str| format!("{prefix}{name}");
        Self {
            asflags,
            cflags,
            ldflags,
            libs,
            cc: tool(cc),
            cxx: tool(cxx),
            ld: tool("ld"),
            ar: tool("ar"),
            strip: tool("strip"),
        }
    }

    fn linker(&self, contains_cpp: bool) -> Cmd {
        Cmd::new(if cfg!(target_os = "macos") {
            &self.ld
        } else if contains_cpp {
            &self.cxx
        } else {
            &self.cc
        })
    }
}

fn macos_sdk_path() -> String {
    let output = Command::new("xcrun")
        .args(["-sdk", "macosx", "--show-sdk-path"])
        .output()
        .expect("Failed to execute xcrun");
    if !output.status.success() {
        eprintln!("Can't find macOS SDK path");
        exit(1);
    }
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

// MARK: Copy headers
pub(crate) fn copy_cx_headers(bobje: &Bobje) {
    for source_file in &bobje.source_files {
        if source_file.ends_with(".h")
            || source_file.ends_with(".hh")
            || source_file.ends_with(".hpp")
        {
            let dest = format!(
                "{}/include/{}/{}",
                bobje.out_dir_with_target(),
                bobje.name,
                source_file
                    .split("src/")
                    .nth(1)
                    .or_else(|| source_file.split("src-gen/").nth(1))
                    .expect("Should be some")
            );
            fs::create_dir_all(dest.rsplit_once('/').expect("Should be some").0)
                .expect("Failed to create include directory");
            fs::copy(source_file, dest).expect("Failed to copy header file");
        }
    }
}

// MARK: Compile tasks
fn extension(source_file: &str) -> &str {
    source_file
        .rsplit_once('.')
        .map_or("", |(_, extension)| extension)
}

fn is_source(source_file: &str) -> bool {
    matches!(extension(source_file), "s" | "S" | "c" | "cpp" | "m" | "mm")
}

fn is_cpp(source_file: &str) -> bool {
    matches!(extension(source_file), "cpp" | "mm")
}

pub(crate) fn detect_objc(source_files: &[String]) -> bool {
    source_files
        .iter()
        .any(|path| matches!(extension(path), "m" | "mm"))
}

pub(crate) fn detect_cx(source_files: &[String]) -> bool {
    source_files.iter().any(|path| is_source(path))
}

pub(crate) fn generate_cx_tasks(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    let vars = CxVars::new(bobje);
    for source_file in bobje.source_files.iter().filter(|path| is_source(path)) {
        let compiler = if is_cpp(source_file) {
            &vars.cxx
        } else {
            &vars.cc
        };
        let language_flags = match extension(source_file) {
            "c" => "--std=c23",
            "cpp" => "--std=c++17",
            "m" => "-x objective-c -fobjc-arc --std=c23",
            "mm" => "-x objective-c++ -fobjc-arc --std=c++17",
            _ => "",
        };
        let flags = if matches!(extension(source_file), "s" | "S") {
            &vars.asflags
        } else {
            &vars.cflags
        };
        let object_file = get_object_path(bobje, source_file);
        let mut inputs = find_included_header_files(bobje, source_file);
        inputs.push(source_file.clone());
        executor.add_task_cmd(
            Cmd::new(compiler)
                .args(split_flags(language_flags))
                .args(flags)
                .args(["-c", source_file, "-o", &object_file]),
            inputs,
            vec![object_file],
        );
    }
}

// MARK: Linker tasks
pub(crate) fn generate_ld_tasks(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    fn visit_libraries(bobje: &Bobje, libraries: &mut Vec<String>, contains_cpp: &mut bool) {
        for dependency_bobje in bobje.dependencies.values() {
            visit_libraries(dependency_bobje, libraries, contains_cpp);
            if let PackageType::Library { r#type } = dependency_bobje.r#type {
                libraries.push(library_path(dependency_bobje, r#type));
            }
        }
        *contains_cpp |= bobje.source_files.iter().any(|path| is_cpp(path));
    }

    let vars = CxVars::new(bobje);
    let objects = bobje
        .source_files
        .iter()
        .filter(|path| is_source(path))
        .map(|path| get_object_path(bobje, path))
        .collect::<Vec<_>>();
    let mut libraries = Vec::new();
    let mut contains_cpp = false;
    visit_libraries(bobje, &mut libraries, &mut contains_cpp);
    let inputs = [objects.clone(), libraries.clone()].concat();

    // Link library
    if let PackageType::Library { r#type } = bobje.r#type {
        let path = library_path(bobje, r#type);
        let command = match r#type {
            LibraryType::Static => Cmd::new(&vars.ar).args(["rc", &path]).args(objects),
            LibraryType::Dynamic => {
                let command = vars
                    .linker(contains_cpp)
                    .arg(if cfg!(target_os = "macos") {
                        "-dylib"
                    } else {
                        "-shared"
                    })
                    .args(&vars.ldflags)
                    .args(objects)
                    .args(&vars.libs);
                if cfg!(target_os = "macos") {
                    command
                        .arg("-install_name")
                        .arg(format!("@rpath/lib{}{DLL_SUFFIX}", bobje.name))
                } else {
                    command
                }
                .args(["-o", &path])
            }
        };
        executor.add_task_cmd(command, inputs, vec![path]);
        return;
    }

    // Link executable, dynamic libraries are linked by their name
    let mut command = vars
        .linker(contains_cpp)
        .args(&vars.ldflags)
        .args(objects)
        .args(libraries.iter().filter(|path| path.ends_with(".a")))
        .args(&vars.libs)
        .args(libraries.iter().filter_map(|path| {
            let (_, name) = path.strip_suffix(DLL_SUFFIX)?.rsplit_once("/lib")?;
            Some(format!("-l{name}"))
        }));
    if cfg!(target_os = "macos") {
        if contains_cpp {
            command = command.arg("-lc++");
        }
        command = command.args(["-rpath", "@executable_path"]);
    } else {
        command = command.arg("-Wl,-rpath=$ORIGIN");
    }

    let executable = format!("{}/{}", bobje.out_dir_with_target(), bobje.name);
    let path = format!("{executable}{EXE_SUFFIX}");
    if bobje.profile == Profile::Release {
        let unstripped_path = format!("{executable}-unstripped{EXE_SUFFIX}");
        executor.add_task_cmd(
            command.args(["-o", &unstripped_path]),
            inputs,
            vec![unstripped_path.clone()],
        );
        executor.add_task_cmd(
            Cmd::new(&vars.strip).args([&unstripped_path, "-o", &path]),
            vec![unstripped_path],
            vec![path],
        );
    } else {
        executor.add_task_cmd(command.args(["-o", &path]), inputs, vec![path]);
    }
}

fn library_path(bobje: &Bobje, r#type: LibraryType) -> String {
    let suffix = match r#type {
        LibraryType::Static => ".a",
        LibraryType::Dynamic => DLL_SUFFIX,
    };
    format!("{}/lib{}{suffix}", bobje.out_dir_with_target(), bobje.name)
}

pub(crate) fn generate_ld_cunit_tests(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    let vars = CxVars::new(bobje);
    let source_files = find_test_functions(bobje)
        .into_iter()
        .map(|test_function| test_function.source_file)
        .collect::<Vec<_>>();
    let contains_cpp = source_files.iter().any(|path| is_cpp(path));
    let objects = source_files
        .iter()
        .map(|path| get_object_path(bobje, path))
        .collect::<Vec<_>>();

    // Link test executable
    let mut command = vars
        .linker(contains_cpp)
        .args(&vars.ldflags)
        .args(&objects)
        .args(&vars.libs);
    if cfg!(target_os = "macos") && contains_cpp {
        command = command.arg("-lc++");
    }
    let path = format!(
        "{}/test_{}{EXE_SUFFIX}",
        bobje.out_dir_with_target(),
        bobje.name
    );
    executor.add_task_cmd(command.args(["-o", &path]), objects, vec![path]);
}

pub(crate) fn run_ld(bobje: &Bobje) -> ! {
    let status = Command::new(format!(
        "{}/{}{}",
        bobje.out_dir_with_target(),
        bobje.name,
        EXE_SUFFIX
    ))
    .status()
    .expect("Failed to execute executable");
    exit(status.code().unwrap_or(1))
}

pub(crate) fn run_ld_cunit_tests(bobje: &Bobje) -> ! {
    let status = Command::new(format!(
        "{}/test_{}{}",
        bobje.out_dir_with_target(),
        bobje.name,
        EXE_SUFFIX
    ))
    .status()
    .expect("Failed to execute executable");
    exit(status.code().unwrap_or(1))
}

// MARK: Utils
// The object file has the full name of its source file, because sources can differ in extension only
fn get_object_path(bobje: &Bobje, source_file: &str) -> String {
    let (_, path) = source_file
        .split_once("src/")
        .or_else(|| source_file.split_once("src-gen/"))
        .expect("Should be some");
    format!(
        "{}/objects/{}/{path}.o",
        bobje.out_dir_with_target(),
        bobje.name
    )
}

fn run_pkg_config(flag: &str, package: &str) -> Vec<String> {
    let output = Command::new("pkg-config")
        .args([flag, package])
        .output()
        .expect("Failed to execute pkg-config");
    if !output.status.success() {
        eprintln!(
            "pkg-config failed with error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        exit(1);
    }
    split_flags(&String::from_utf8_lossy(&output.stdout))
}

fn find_included_header_files(bobje: &Bobje, source_file: &str) -> Vec<String> {
    fn visit_file(
        bobje: &Bobje,
        source_file: &str,
        visited: &mut HashSet<String>,
        re: &Regex,
    ) -> Vec<String> {
        let mut included_files = Vec::new();
        if let Ok(contents) = fs::read_to_string(source_file) {
            for cap in re.captures_iter(&contents) {
                let header_path = cap[1].to_string();
                if let Some(full_path) = bobje
                    .source_files
                    .iter()
                    .find(|f| f.ends_with(&header_path))
                    && visited.insert(full_path.clone())
                {
                    included_files.push(full_path.clone());
                    included_files.extend(visit_file(bobje, full_path, visited, re));
                }
            }
        }
        included_files
    }
    let re = regex!(r#"#include\s+"([^"]+)""#);
    let mut visited = HashSet::new();
    visit_file(bobje, source_file, &mut visited, re)
}

struct TestFunction {
    source_file: String,
    functions: Vec<String>,
}

fn find_test_functions(bobje: &Bobje) -> Vec<TestFunction> {
    let mut test_functions = Vec::new();
    let re = regex!(r"void\s+(test_[^\(]+)");
    for source_file in &bobje.source_files {
        if let Ok(contents) = fs::read_to_string(source_file) {
            let mut functions = Vec::new();
            for cap in re.captures_iter(&contents) {
                functions.push(cap[1].to_string());
            }
            if !functions.is_empty() {
                test_functions.push(TestFunction {
                    source_file: source_file.to_string(),
                    functions,
                });
            }
        }
    }
    test_functions
}

pub(crate) fn generate_cx_test_main(bobje: &mut Bobje) {
    let test_functions = find_test_functions(bobje);

    let mut s = String::new();
    _ = writeln!(s, "// This file is generated by bob, do not edit!");
    _ = writeln!(
        s,
        r#"
#include <CUnit/Basic.h>
#include <stdio.h>
#include <stdlib.h>
#ifdef _WIN32
#include <io.h>
#define BOB_STDOUT_IS_TTY() _isatty(_fileno(stdout))
#else
#include <unistd.h>
#define BOB_STDOUT_IS_TTY() isatty(STDOUT_FILENO)
#endif
"#
    );
    for test_function in &test_functions {
        for function in &test_function.functions {
            _ = writeln!(s, "extern void {function}(void);");
        }
    }
    _ = writeln!(s, "\nint main(void) {{");
    _ = writeln!(s, "    CU_initialize_registry();\n");
    for test_function in &test_functions {
        let module_name_suite = format!(
            "{}_suite",
            test_function
                .source_file
                .split("src/")
                .nth(1)
                .expect("Should be some")
                .trim_end_matches(".s")
                .trim_end_matches(".S")
                .trim_end_matches(".c")
                .trim_end_matches(".cpp")
                .trim_end_matches(".m")
                .trim_end_matches(".mm")
                .replace(['/', '\\'], "_")
        );
        _ = writeln!(
            s,
            "    CU_pSuite {} = CU_add_suite(\"{}\", 0, 0);",
            module_name_suite, test_function.source_file
        );
        for function in &test_function.functions {
            _ = writeln!(
                s,
                "    CU_add_test({module_name_suite}, \"{function}\", {function});"
            );
        }
        _ = writeln!(s);
    }
    _ = writeln!(
        s,
        r#"    CU_basic_set_mode(CU_BRM_VERBOSE);
    CU_basic_run_tests();

#define ANSI_COLOR_RED "\x1b[31m"
#define ANSI_COLOR_GREEN "\x1b[32m"
#define ANSI_COLOR_RESET "\x1b[0m"
    int number_of_failures = CU_get_number_of_failures();
    int use_colors = BOB_STDOUT_IS_TTY() && getenv("NO_COLOR") == NULL && getenv("CI") == NULL;
    if (number_of_failures == 0) {{
        printf("%sAll tests passed!%s\n", use_colors ? ANSI_COLOR_GREEN : "", use_colors ? ANSI_COLOR_RESET : "");
    }} else {{
        printf("%s%d tests failed!%s\n", use_colors ? ANSI_COLOR_RED : "", number_of_failures, use_colors ? ANSI_COLOR_RESET : "");
    }}

    CU_cleanup_registry();
    return CU_get_error();
}}"#
    );

    let dest = format!("{}/src-gen/test_main.c", bobje.out_dir_with_target());
    write_file_when_different(&dest, &s).expect("Can't write src-gen/test_main.c");
    bobje.source_files.push(dest);
}
