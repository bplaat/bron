/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::HashSet;
use std::env;
use std::env::consts::ARCH;
use std::fmt::Write;
use std::fs::{self};
use std::process::{Command, exit};

use build_utils::android::Sdk;
use regex::{Regex, regex};

use crate::args::Profile;
use crate::bobje::{Bobje, PackageType};
use crate::bundle::apple::ios::entitlements_flag;
use crate::command::{Cmd, split_flags};
use crate::executor::ExecutorBuilder;
use crate::manifest::{Dependency, LibraryType};
use crate::target::Os;
use crate::tasks::cargo::library_tests_path;
use crate::tasks::nasm::{is_nasm, is_nasm_executable, nasm_args, nasm_inputs};
use crate::tasks::swift::{detect_swift, swift_object_path, swift_runtime_flags};
use crate::tasks::windows_resource::generate_resource_tasks;
use crate::utils::{canonicalize, write_file_when_different};

// MARK: Cx vars
struct CxVars {
    asflags: Vec<String>,
    cflags: Vec<String>,
    ldflags: Vec<String>,
    cc: String,
    cxx: String,
    ar: String,
    strip: String,
}

impl CxVars {
    fn new(bobje: &Bobje) -> Self {
        let os = bobje.os();
        let build = &bobje.manifest.build;
        let out_dir = bobje.out_dir_with_target();
        // Linux uses GCC for itself
        let use_llvm = os != Os::Linux || cfg!(any(target_os = "macos", windows));
        let mut target_flags = Vec::new();
        if use_llvm && let Some(target) = &bobje.target {
            target_flags.push(format!("--target={}", target.clang()));
        }
        if os == Os::Ios {
            target_flags.extend(["-isysroot".to_string(), sdk_path(os)]);
        }

        // Asflags
        let mut asflags = split_flags(&build.asflags);
        asflags.extend(target_flags.clone());

        // Cflags
        let mut cflags = split_flags(match bobje.profile {
            Profile::Debug => "-g -DDEBUG",
            Profile::Release => "-Os -DRELEASE",
            Profile::Test if bobje.is_main => "-g -DDEBUG -DTEST",
            Profile::Test => "-g -DDEBUG",
        });
        cflags.extend(split_flags("-Wall -Wextra -Wpedantic -Werror"));
        let is_shared = bobje.r#type.is_library() || bobje.is_app;
        if is_shared && !matches!(os, Os::Windows | Os::Web) {
            cflags.push("-fPIC".to_string());
        }
        cflags.push(format!("-I{out_dir}/include"));
        cflags.extend(target_flags.clone());
        cflags.extend(split_flags(&build.cflags));

        // Ldflags
        let mut ldflags = split_flags(&build.ldflags);
        ldflags.extend(target_flags);
        match os {
            // Android can have 16 KB pages
            Os::Android => ldflags.extend(split_flags("-Wl,-z,max-page-size=16384 -s")),
            // There is no C library, functions that are missing are imported from JavaScript
            Os::Web => {
                ldflags.extend(split_flags(
                    "-nostdlib -Wl,--no-entry -Wl,--export-if-defined=main \
                     -Wl,--allow-undefined",
                ));
                if bobje.profile == Profile::Release {
                    ldflags.push("-Wl,--strip-debug".to_string());
                }
            }
            _ => {}
        }
        if let Some(entry) = &build.entry {
            ldflags.extend(["-e".to_string(), entry.clone()]);
            if !os.is_apple() {
                ldflags.push("-nostartfiles".to_string());
            }
        }

        // Libs
        for dependency in bobje.manifest.dependencies.values() {
            if let Dependency::PkgConfig { pkg_config } = dependency {
                cflags.extend(run_pkg_config("--cflags", pkg_config));
            }
        }

        // Find correct toolchain
        let prefix = match &bobje.target {
            Some(target) if !use_llvm && target.arch() != ARCH => {
                format!(
                    "{}-",
                    target.triple.replace("-unknown-linux-gnu", "-linux-gnu")
                )
            }
            _ => String::new(),
        };
        let tool = |gcc: &str, llvm: &str| match os {
            Os::Android => ndk_tool(llvm),
            // The LLVM tools of Xcode have no prefix
            _ if use_llvm && cfg!(target_os = "macos") => {
                llvm.trim_start_matches("llvm-").to_string()
            }
            _ if use_llvm => llvm.to_string(),
            _ => format!("{prefix}{gcc}"),
        };
        // Like cc-rs, CC_<target> and CXX_<target> choose the compiler of a target
        let target_tool = |name: &str| {
            let target = bobje.target.as_ref()?;
            env::var(format!("{name}_{}", target.triple.replace('-', "_"))).ok()
        };
        Self {
            asflags,
            cflags,
            ldflags,
            cc: target_tool("CC").unwrap_or_else(|| tool("gcc", "clang")),
            cxx: target_tool("CXX").unwrap_or_else(|| tool("g++", "clang++")),
            ar: tool("ar", "llvm-ar"),
            strip: tool("strip", "llvm-strip"),
        }
    }

    fn archive(&self, os: Os, path: &str, objects: &[String]) -> Cmd {
        // The ar of Xcode can't index WebAssembly, and the linker doesn't need that
        let flags = if os == Os::Web { "rcS" } else { "rc" };
        Cmd::new(&self.ar)
            .args([flags, path])
            .args(objects)
            .replaces(path)
    }

    fn linker(&self, contains_cpp: bool) -> Cmd {
        Cmd::new(if contains_cpp { &self.cxx } else { &self.cc })
    }
}

/// The linker flags of the system libraries that a package depends on
fn dependency_libs(bobje: &Bobje) -> Vec<String> {
    let mut libs = Vec::new();
    for dependency in bobje.manifest.dependencies.values() {
        match dependency {
            Dependency::Framework { framework } if bobje.os().is_apple() => {
                libs.extend(["-framework".to_string(), framework.clone()]);
            }
            Dependency::Library { library } => libs.push(format!("-l{library}")),
            Dependency::PkgConfig { pkg_config } => {
                libs.extend(run_pkg_config("--libs", pkg_config));
            }
            _ => {}
        }
    }
    libs
}

/// The SDK of macOS or the iOS Simulator
pub(crate) fn sdk_path(os: Os) -> String {
    let sdk = if os == Os::Ios {
        "iphonesimulator"
    } else {
        "macosx"
    };
    xcrun(&["-sdk", sdk, "--show-sdk-path"])
}

pub(crate) fn xcrun(args: &[&str]) -> String {
    let output = Command::new("xcrun")
        .args(args)
        .output()
        .expect("Failed to execute xcrun");
    if !output.status.success() {
        eprintln!("xcrun {} failed, install Xcode", args.join(" "));
        exit(1);
    }
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// A tool of the Android NDK
pub(crate) fn ndk_tool(name: &str) -> String {
    Sdk::find()
        .and_then(|sdk| sdk.ndk_bin())
        .unwrap_or_else(|error| {
            eprintln!("{error}");
            exit(1);
        })
        .join(name)
        .display()
        .to_string()
}

/// The flags that link a program as the library that the NativeActivity of an app loads, of which
/// it only calls the entry point
pub(crate) fn android_app_flags(bobje: &Bobje) -> Vec<String> {
    let exports = format!("{}/src-gen/exports.map", bobje.out_dir_with_target());
    write_file_when_different(
        &exports,
        "{ global: ANativeActivity_onCreate; local: *; };\n",
    )
    .expect("Can't write exports.map");
    let exports = canonicalize(exports).expect("exports.map exists");
    vec![
        "-shared".to_string(),
        "-Wno-unused-command-line-argument".to_string(),
        "-Wl,-z,max-page-size=16384".to_string(),
        format!("-Wl,--version-script={}", exports.display()),
    ]
}

// MARK: Copy headers
pub(crate) fn copy_cx_headers(bobje: &Bobje) {
    for source_file in &bobje.source_files {
        if is_header(source_file) {
            let dest = format!(
                "{}/include/{}/{}",
                bobje.out_dir_with_target(),
                bobje.name,
                bobje.source_name(source_file)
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

fn is_header(source_file: &str) -> bool {
    matches!(extension(source_file), "h" | "hh" | "hpp")
}

/// The headers of all packages that a package depends on
pub(crate) fn dependency_headers(bobje: &Bobje) -> Vec<String> {
    let mut headers = Vec::new();
    for dependency in bobje.dependencies.values() {
        let sources = dependency.source_files.iter();
        headers.extend(sources.filter(|path| is_header(path)).cloned());
        headers.extend(dependency_headers(dependency));
    }
    headers
}

pub(crate) fn is_source(source_file: &str) -> bool {
    matches!(
        extension(source_file),
        "s" | "S" | "asm" | "c" | "cpp" | "m" | "mm"
    )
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

/// Compiles the sources of a package, after the tasks that generate headers
pub(crate) fn generate_cx_tasks(
    bobje: &Bobje,
    generated: &[String],
    executor: &mut ExecutorBuilder,
) {
    let vars = CxVars::new(bobje);
    let dependency_headers = dependency_headers(bobje);
    for source_file in bobje.source_files.iter().filter(|path| is_source(path)) {
        if is_nasm(source_file) {
            let args = nasm_args(bobje, source_file);
            let output = if is_nasm_executable(bobje) {
                bobje.binary_path()
            } else {
                get_object_path(bobje, source_file)
            };
            executor.add_task_cmd(
                Cmd::new("nasm").args(&args).args(["-o", &output]),
                nasm_inputs(&args),
                vec![output],
            );
            continue;
        }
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
        inputs.extend(dependency_headers.iter().cloned());
        inputs.extend(generated.iter().cloned());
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
/// The libraries of the packages that a package depends on
#[derive(Default)]
pub(crate) struct NativeLinks {
    /// A library comes before the libraries it uses
    pub libraries: Vec<String>,
    contains_cpp: bool,
    /// The system libraries of the packages, their Rust crates and Swift
    native_libs: Vec<String>,
}

impl NativeLinks {
    pub(crate) fn new(bobje: &Bobje) -> Self {
        let mut links = Self::default();
        links.visit(bobje);
        if bobje.is_app && bobje.os() == Os::Ios {
            links.native_libs.extend(entitlements_flag(bobje));
        }
        links
    }

    fn visit(&mut self, bobje: &Bobje) {
        self.contains_cpp |= bobje.source_files.iter().any(|path| is_cpp(path));
        let mut native_libs = bobje.native_libs.clone();
        if detect_swift(&bobje.source_files) {
            native_libs.extend(swift_runtime_flags(bobje.os()));
        }
        native_libs.extend(dependency_libs(bobje));
        self.add_native_libs(native_libs);
        for dependency in bobje.dependencies.values() {
            if let PackageType::Library { r#type } = dependency.r#type
                && dependency.is_native()
            {
                if r#type == LibraryType::Dynamic && dependency.os() == Os::Windows {
                    eprintln!(
                        "{} is a dynamic library, on Windows bob can only link static libraries",
                        dependency.name
                    );
                    exit(1);
                }
                let path = dependency.library_path(r#type);
                self.libraries.retain(|library| *library != path);
                self.libraries.push(path);
                self.visit(dependency);
            }
        }
    }

    // Adds each library once, a framework has its name in the next flag
    fn add_native_libs(&mut self, flags: Vec<String>) {
        let mut flags = flags.into_iter();
        while let Some(flag) = flags.next() {
            let mut library = vec![flag];
            if library[0] == "-framework" {
                library.extend(flags.next());
            }
            let mut added = self.native_libs.windows(library.len());
            if !added.any(|added| added == library) {
                self.native_libs.extend(library);
            }
        }
    }

    /// The flags after the libraries for a C compiler that links a crate
    pub(crate) fn linker_flags(&self, bobje: &Bobje) -> Vec<String> {
        let os = bobje.os();
        let mut flags = self.native_libs.clone();
        if self.contains_cpp {
            flags.extend(split_flags(match os {
                Os::Macos | Os::Ios => "-lc++",
                Os::Android => "-lc++_static -lc++abi",
                Os::Linux => "-lstdc++",
                Os::Windows | Os::Web => "",
            }));
        }
        if self.dynamic_libraries().next().is_some() {
            flags.extend(rpath_flag(os));
        }
        // Rust runs the Windows linker without a C compiler
        if os == Os::Windows {
            for flag in &mut flags {
                if let Some(name) = flag.strip_prefix("-l") {
                    *flag = format!("{name}.lib");
                } else if let Some(option) = flag.strip_prefix("-Wl,") {
                    *flag = option.to_string();
                }
            }
        }
        flags
    }

    pub(crate) fn dynamic_libraries(&self) -> impl Iterator<Item = &String> {
        self.libraries.iter().filter(|path| !path.ends_with(".a"))
    }
}

/// Finds dynamic libraries next to the program
fn rpath_flag(os: Os) -> Option<String> {
    match os {
        Os::Macos | Os::Ios => Some("-Wl,-rpath,@executable_path".to_string()),
        Os::Linux => Some("-Wl,-rpath,$ORIGIN".to_string()),
        Os::Android | Os::Windows | Os::Web => None,
    }
}

pub(crate) fn generate_ld_tasks(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    if is_nasm_executable(bobje) {
        return;
    }
    let os = bobje.os();
    let vars = CxVars::new(bobje);
    let mut links = NativeLinks::new(bobje);
    let is_test = bobje.is_main && bobje.profile == Profile::Test;
    let get_objects = |source_files: &[&String]| {
        source_files
            .iter()
            .map(|path| get_object_path(bobje, path))
            .collect::<Vec<_>>()
    };
    let sources = bobje.source_files.iter().filter(|path| is_source(path));
    // The other files of a test are in a library, so the main function of the program isn't linked
    let test_files = find_test_functions(bobje);
    let (sources, untested) = sources.partition::<Vec<_>, _>(|path| {
        !is_test
            || path.ends_with("/src-gen/test_main.c")
            || test_files.iter().any(|file| file.source_file == **path)
    });
    let mut objects = get_objects(&sources);
    if detect_swift(&bobje.source_files) {
        objects.push(swift_object_path(bobje));
    }
    if os == Os::Windows && bobje.r#type.is_binary() && !is_test {
        objects.extend(generate_resource_tasks(bobje, executor));
    }
    if !untested.is_empty() {
        let path = format!(
            "{}/lib{}-untested.a",
            bobje.out_dir_with_target(),
            bobje.name
        );
        let objects = get_objects(&untested);
        executor.add_task_cmd(
            vars.archive(os, &path, &objects),
            objects,
            vec![path.clone()],
        );
        links.libraries.insert(0, path);
    }
    let inputs = [objects.clone(), links.libraries.clone()].concat();

    // A static library leaves its dependencies to the package that links it
    if let PackageType::Library {
        r#type: r#type @ LibraryType::Static,
    } = bobje.r#type
        && !is_test
    {
        let path = bobje.library_path(r#type);
        executor.add_task_cmd(vars.archive(os, &path, &objects), inputs, vec![path]);
        return;
    }

    // Dynamic libraries are linked by their name
    let mut libs = links
        .libraries
        .iter()
        .filter(|path| path.ends_with(".a"))
        .cloned()
        .collect::<Vec<_>>();
    libs.push(format!("-L{}", bobje.out_dir_with_target()));
    libs.extend(links.dynamic_libraries().filter_map(|path| {
        let (_, name) = path.strip_suffix(os.dll_suffix())?.rsplit_once("/lib")?;
        Some(format!("-l{name}"))
    }));
    libs.extend(links.native_libs.iter().cloned());
    let mut command = vars.linker(links.contains_cpp).args(&vars.ldflags);
    if links.contains_cpp && os == Os::Android {
        command = command.arg("-static-libstdc++");
    }

    // Link dynamic library
    if let PackageType::Library { r#type } = bobje.r#type
        && !is_test
    {
        let path = bobje.library_path(r#type);
        command = if os.is_apple() {
            command.args(["-dynamiclib", "-install_name"]).arg(format!(
                "@rpath/lib{}{}",
                bobje.name,
                os.dll_suffix()
            ))
        } else {
            command.arg("-shared")
        };
        executor.add_task_cmd(
            command.args(objects).args(libs).args(["-o", &path]),
            inputs,
            vec![path],
        );
        return;
    }

    // Link executable
    command = command.args(objects).args(libs).args(rpath_flag(os));
    if bobje.is_app && os == Os::Android {
        command = command
            .args(android_app_flags(bobje))
            .args(["-landroid", "-llog"]);
    }
    let path = bobje.binary_path();
    if bobje.profile == Profile::Release && matches!(os, Os::Macos | Os::Ios | Os::Linux) {
        let unstripped_path = format!("{path}-unstripped");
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

/// Runs the program or the tests of a package
pub(crate) fn run_binary(bobje: &Bobje) -> ! {
    let mut code = 0;
    for path in library_tests_path(bobje)
        .into_iter()
        .chain([bobje.binary_path()])
    {
        let status = Command::new(&path).status().unwrap_or_else(|error| {
            eprintln!("Can't run {path}: {error}");
            exit(1);
        });
        if !status.success() {
            code = status.code().unwrap_or(1);
        }
    }
    exit(code)
}

// MARK: Utils
// The object file has the full name of its source file, because sources can differ in extension only
fn get_object_path(bobje: &Bobje, source_file: &str) -> String {
    format!(
        "{}/objects/{}/{}.o",
        bobje.out_dir_with_target(),
        bobje.name,
        bobje.source_name(source_file)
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
                let header_path = cap[1].trim_start_matches("../");
                if let Some(full_path) =
                    bobje.source_files.iter().find(|f| f.ends_with(header_path))
                    && visited.insert(full_path.clone())
                {
                    included_files.push(full_path.clone());
                    included_files.extend(visit_file(bobje, full_path, visited, re));
                }
            }
        }
        included_files
    }
    let re = regex!(r#"#(?:include|import|embed)\s+"([^"]+)""#);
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
            bobje
                .source_name(&test_function.source_file)
                .replace(|char: char| !char.is_ascii_alphanumeric(), "_")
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
    return number_of_failures == 0 ? CU_get_error() : EXIT_FAILURE;
}}"#
    );

    let dest = format!("{}/src-gen/test_main.c", bobje.out_dir_with_target());
    write_file_when_different(&dest, &s).expect("Can't write src-gen/test_main.c");
    bobje.source_files.push(dest);
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_each_system_library_once() {
        let mut links = NativeLinks::default();
        links.add_native_libs(split_flags("-framework A -lz -framework B -framework A"));
        links.add_native_libs(split_flags("-lz -framework B"));
        assert_eq!(
            links.native_libs,
            split_flags("-framework A -lz -framework B")
        );
    }
}
