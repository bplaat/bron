/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Rust crates, which Cargo builds. A crate that other languages use is built before the tasks are
//! planned: Cargo knows what changed, and its library is then an input like any other file.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio, exit};
use std::rc::Rc;
use std::{env, fs, io};

use serde::Deserialize;

use crate::args::{Args, Profile, Subcommand};
use crate::bobje::Bobje;
use crate::bundle::assets;
use crate::command::split_flags;
use crate::executor::{ExecutorBuilder, TaskAction};
use crate::manifest::{BundleMetadata, Dependency, LibraryType, Manifest, Package};
use crate::target::{Os, Target};
use crate::tasks::cx::{NativeLinks, android_app_flags, ndk_tool};
use crate::utils::{canonicalize, short_hash};

// MARK: Crate
#[derive(Clone)]
pub(crate) struct Crate {
    manifest: Manifest,
    has_library: bool,
    /// The program with the name of the package, or else the only one
    binary: Option<String>,
    pub target_directory: String,
    pub is_workspace: bool,
}

/// The output of `cargo metadata`
#[derive(Deserialize)]
struct Metadata {
    packages: Vec<CratePackage>,
    target_directory: PathBuf,
    workspace_root: PathBuf,
}

#[derive(Deserialize)]
struct CratePackage {
    name: String,
    version: String,
    authors: Vec<String>,
    description: Option<String>,
    license: Option<String>,
    repository: Option<String>,
    manifest_path: PathBuf,
    dependencies: Vec<CrateDependency>,
    targets: Vec<CrateTarget>,
    metadata: serde_json::Value,
}

#[derive(Deserialize)]
struct CrateDependency {
    kind: Option<String>,
    path: Option<PathBuf>,
}

#[derive(Deserialize)]
struct CrateTarget {
    name: String,
    kind: Vec<String>,
}

/// The tables of a bob.toml that a crate can have
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct BobMetadata {
    bundle: Option<BundleMetadata>,
    dependencies: BTreeMap<String, Dependency>,
}

impl BobMetadata {
    fn read(package: &CratePackage) -> Self {
        let bob = package.metadata.get("bob").cloned();
        bob.map(serde_json::from_value)
            .transpose()
            .unwrap_or_else(|error| {
                eprintln!(
                    "Invalid [package.metadata.bob] in {}: {error}",
                    package.manifest_path.display()
                );
                exit(1);
            })
            .unwrap_or_default()
    }
}

/// Reads the workspace of a crate once, all its crates share it
fn metadata(manifest_path: &Path) -> Rc<Metadata> {
    thread_local! {
        static WORKSPACES: RefCell<Vec<Rc<Metadata>>> = const { RefCell::new(Vec::new()) };
    }
    let has_crate = |metadata: &&Rc<Metadata>| {
        let mut packages = metadata.packages.iter();
        packages.any(|package| package.manifest_path == manifest_path)
    };
    if let Some(metadata) =
        WORKSPACES.with_borrow(|workspaces| workspaces.iter().find(has_crate).cloned())
    {
        return metadata;
    }
    let output = cargo()
        .args(["metadata", "--no-deps", "--format-version=1"])
        .arg("--manifest-path")
        .arg(manifest_path)
        .stderr(Stdio::inherit())
        .output()
        .unwrap_or_else(|error| {
            eprintln!("Can't run cargo: {error}");
            exit(1);
        });
    if !output.status.success() {
        exit(1);
    }
    let metadata = Rc::new(
        serde_json::from_slice::<Metadata>(&output.stdout)
            .expect("Can't parse the output of cargo metadata"),
    );
    if !has_crate(&&metadata) {
        eprintln!("{} has no [package]", manifest_path.display());
        exit(1);
    }
    WORKSPACES.with_borrow_mut(|workspaces| workspaces.push(metadata.clone()));
    metadata
}

impl Crate {
    /// Reads the crate in a directory, when it has one
    pub(crate) fn read(dir: &str) -> Option<Self> {
        let manifest_path = canonicalize(Path::new(dir).join("Cargo.toml")).ok()?;
        let metadata = metadata(&manifest_path);
        let package = metadata
            .packages
            .iter()
            .find(|package| package.manifest_path == manifest_path)?;
        let bob = BobMetadata::read(package);
        let mut dependencies = BTreeMap::new();
        collect_dependencies(package, &mut Vec::new(), &mut dependencies);
        dependencies.extend(bob.dependencies);

        let has_kind = |target: &&CrateTarget, kinds: &[&str]| {
            target.kind.iter().any(|kind| kinds.contains(&&**kind))
        };
        let binaries = package
            .targets
            .iter()
            .filter(|target| has_kind(target, &["bin"]))
            .map(|target| target.name.clone())
            .collect::<Vec<_>>();
        Some(Self {
            has_library: package
                .targets
                .iter()
                .any(|target| has_kind(&target, &["lib", "rlib", "staticlib", "cdylib", "dylib"])),
            binary: binaries
                .iter()
                .find(|name| **name == package.name)
                .or(binaries.first())
                .cloned(),
            manifest: Manifest {
                package: Package {
                    name: package.name.clone(),
                    version: package.version.clone(),
                    authors: package.authors.clone(),
                    description: package.description.clone(),
                    license: package.license.clone(),
                    repository: package.repository.clone(),
                    ..Default::default()
                },
                bundle: bob.bundle,
                dependencies,
                ..Default::default()
            },
            target_directory: metadata.target_directory.display().to_string(),
            is_workspace: Some(metadata.workspace_root.as_path()) != manifest_path.parent(),
        })
    }

    /// The manifest of a crate, which is a library for the packages that depend on it
    pub(crate) fn manifest(&self, is_main: bool) -> Manifest {
        Manifest {
            library: (self.has_library && !(is_main && self.binary.is_some()))
                .then(Default::default),
            ..self.manifest.clone()
        }
    }
}

/// Collects the packages of bob that the crates that a crate depends on use, because Cargo links
/// them all into one program
fn collect_dependencies(
    package: &CratePackage,
    visited: &mut Vec<PathBuf>,
    dependencies: &mut BTreeMap<String, Dependency>,
) {
    for dir in package
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind.is_none())
        .filter_map(|dependency| dependency.path.as_ref())
    {
        let Ok(manifest_path) = canonicalize(dir.join("Cargo.toml")) else {
            continue;
        };
        if visited.contains(&manifest_path) {
            continue;
        }
        visited.push(manifest_path.clone());
        let metadata = metadata(&manifest_path);
        let package = metadata
            .packages
            .iter()
            .find(|package| package.manifest_path == manifest_path)
            .expect("workspace has the crate");
        for (name, dependency) in BobMetadata::read(package).dependencies {
            let dependency = match dependency {
                Dependency::Path { path } => Dependency::Path {
                    path: dir.join(path).display().to_string(),
                },
                dependency => dependency,
            };
            dependencies.insert(name, dependency);
        }
        collect_dependencies(package, visited, dependencies);
    }
}

// MARK: Cargo
/// Builds, runs or tests the crate in the current directory
pub(crate) fn run_cargo(args: &Args) -> ! {
    let mut command = cargo();
    command.arg(match args.subcommand {
        Subcommand::Run => "run",
        Subcommand::Test => "test",
        _ => "build",
    });
    if args.profile == Profile::Release {
        command.arg("--release");
    }
    if let Some(target) = &args.target {
        command.args(["--target", target.cargo()]);
    }
    command.args(["--target-dir", &args.target_dir]);
    if let Some(count) = args.thread_count {
        command.args(["--jobs", &count.to_string()]);
    }
    exit(status(&mut command));
}

/// Removes the artifacts of a crate from the target directory of its workspace
pub(crate) fn clean_crate(name: &str) {
    let code = status(cargo().args(["clean", "--package", name]));
    if code != 0 {
        exit(code);
    }
}

/// Cargo, or the one in `CARGO` like a wrapper for a custom toolchain
fn cargo() -> Command {
    Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
}

fn status(command: &mut Command) -> i32 {
    let status = command.status().unwrap_or_else(|error| {
        eprintln!("Can't run cargo: {error}");
        exit(1);
    });
    status.code().unwrap_or(1)
}

/// A `cargo rustc` command that reports its artifacts for [`run`]
fn cargo_rustc(dir: &str, profile: Profile, target: Option<&Target>, is_app: bool) -> Command {
    let mut command = cargo();
    command.args([
        "rustc",
        "--manifest-path",
        &format!("{dir}/Cargo.toml"),
        if io::stderr().is_terminal() {
            "--message-format=json-diagnostic-rendered-ansi"
        } else {
            "--message-format=json"
        },
    ]);
    if is_app {
        assets::configure(&mut command);
    }
    match profile {
        Profile::Debug => {}
        Profile::Release => _ = command.arg("--release"),
        Profile::Test => _ = command.args(["--profile", "test"]),
    }
    let Some(target) = target else {
        return command;
    };
    command.args(["--target", target.cargo()]);
    match (target.os(), &target.os_version) {
        (Os::Macos, Some(version)) => _ = command.env("MACOSX_DEPLOYMENT_TARGET", version),
        (Os::Ios, Some(version)) => _ = command.env("IPHONEOS_DEPLOYMENT_TARGET", version),
        (Os::Android, _) => {
            let clang = ndk_tool(&format!("{}-clang", target.clang()));
            let variable = target.triple.replace('-', "_");
            command
                .env(
                    format!("CARGO_TARGET_{}_LINKER", variable.to_uppercase()),
                    &clang,
                )
                .env(format!("CC_{variable}"), &clang)
                .env(format!("CXX_{variable}"), format!("{clang}++"))
                .env(format!("AR_{variable}"), ndk_tool("llvm-ar"));
        }
        // wasm-bindgen and wasm-opt read the target_features section
        (Os::Web, _) => {
            _ = command.args(["--config", "profile.release.strip=\"debuginfo\""]);
        }
        _ => {}
    }
    command
}

#[derive(Deserialize)]
struct Message {
    reason: String,
    message: Option<Diagnostic>,
    executable: Option<String>,
    #[serde(default)]
    filenames: Vec<String>,
    #[serde(default)]
    manifest_path: String,
    out_dir: Option<String>,
}

/// What a [`cargo_rustc`] command built
struct Artifact {
    path: String,
    /// The system libraries that a static library needs
    native_libs: Vec<String>,
    /// The `OUT_DIR` of every build script
    out_dirs: Vec<String>,
}

#[derive(Deserialize)]
struct Diagnostic {
    message: String,
    rendered: Option<String>,
}

/// Runs a [`cargo_rustc`] command, prints its diagnostics, and returns the artifact of the crate with a
/// suffix or else its executable
fn run(command: &mut Command, dir: &str, suffix: Option<&str>) -> Artifact {
    let manifest_path = canonicalize(format!("{dir}/Cargo.toml")).expect("crate has a manifest");
    let mut child = command
        .stdout(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| {
            eprintln!("Can't run cargo: {error}");
            exit(1);
        });
    let mut artifact = None;
    let mut native_libs = Vec::new();
    let mut out_dirs = Vec::new();
    for line in BufReader::new(child.stdout.take().expect("cargo has output")).lines() {
        let line = line.expect("Can't read the output of cargo");
        let Ok(message) = serde_json::from_str::<Message>(&line) else {
            continue;
        };
        if let Some(diagnostic) = message.message {
            if let Some(libs) = diagnostic.message.strip_prefix("native-static-libs: ") {
                native_libs = split_flags(libs);
            } else if !diagnostic
                .message
                .starts_with("link against the following native artifacts")
            {
                eprint!("{}", diagnostic.rendered.unwrap_or_default());
            }
        } else if message.reason == "compiler-artifact"
            && Path::new(&message.manifest_path) == manifest_path
        {
            let file = match suffix {
                Some(suffix) => message
                    .filenames
                    .into_iter()
                    .find(|file| file.ends_with(suffix)),
                None => message.executable,
            };
            artifact = file.or(artifact);
        } else if message.reason == "build-script-executed" {
            out_dirs.extend(message.out_dir);
        }
    }
    let status = child.wait().expect("Can't wait for cargo");
    if !status.success() {
        eprintln!("Cargo failed to build {dir}");
        exit(1);
    }
    let path = artifact.unwrap_or_else(|| {
        eprintln!("Cargo built no artifact for {dir}");
        exit(1);
    });
    Artifact {
        path,
        native_libs,
        out_dirs,
    }
}

// An unchanged file keeps its modified time, and the file can already be at its destination
fn copy_when_different(source: &str, destination: &str) -> io::Result<()> {
    let contents = fs::read(source)?;
    if fs::read(destination).is_ok_and(|existing| existing == contents) {
        return Ok(());
    }
    if let Some(parent) = Path::new(destination).parent() {
        fs::create_dir_all(parent)?;
    }
    // Replace the file, macOS keeps the signature of an overwritten one
    if Path::new(destination).exists() {
        fs::remove_file(destination)?;
    }
    fs::copy(source, destination)?;
    Ok(())
}

fn copy_artifact(source: &str, destination: &str) {
    copy_when_different(source, destination).unwrap_or_else(|error| {
        eprintln!("Can't copy {source} to {destination}: {error}");
        exit(1);
    });
}

/// The file next to a Windows program with the DLLs that its build scripts put in their `OUT_DIR`
fn build_script_libraries_list(program: &str) -> String {
    format!("{program}.dlls")
}

fn write_build_script_libraries(program: &str, out_dirs: &[String]) {
    let mut libraries = Vec::new();
    for dir in out_dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for path in entries.filter_map(|entry| Some(entry.ok()?.path())) {
            if path.extension().is_some_and(|extension| extension == "dll") && path.is_file() {
                libraries.push(path.display().to_string());
            }
        }
    }
    libraries.sort();
    let list = build_script_libraries_list(program);
    fs::write(&list, libraries.join("\n"))
        .unwrap_or_else(|error| panic!("Failed to write {list}: {error}"));
}

/// The DLLs that a Windows program of a crate loads from its own folder, like MiniBlink that the
/// build script of bwebview downloads
pub(crate) fn build_script_libraries(program: &str) -> Vec<String> {
    fs::read_to_string(build_script_libraries_list(program))
        .map(|list| list.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

// MARK: Tasks
/// The arguments of Cargo and rustc for the dynamic library of a crate
fn dynamic_library_args(bobje: &Bobje) -> (Vec<String>, Vec<String>) {
    // The program that loads it must be able to survive a panic
    let mut cargo_args = split_flags("--lib --crate-type cdylib --config");
    cargo_args.push("profile.release.panic=\"unwind\"".to_string());
    let rustc_args = if bobje.os() == Os::Android {
        split_flags("-C strip=symbols -C link-arg=-Wl,-z,max-page-size=16384")
    } else if bobje.os().is_apple() {
        let name = format!("lib{}{}", bobje.name, bobje.os().dll_suffix());
        vec![
            "-C".to_string(),
            format!("link-arg=-Wl,-install_name,@rpath/{name}"),
        ]
    } else {
        Vec::new()
    };
    (cargo_args, rustc_args)
}

/// Builds the library of a crate for the packages that depend on it
pub(crate) fn build_crate_library(bobje: &mut Bobje, r#type: LibraryType) {
    // The test profile would build the tests of the crate
    let profile = match bobje.profile {
        Profile::Test => Profile::Debug,
        profile => profile,
    };
    let mut command = cargo_rustc(
        &bobje.manifest_dir,
        profile,
        bobje.target.as_ref(),
        bobje.is_app,
    );
    let path = bobje.library_path(r#type);
    let suffix = match r#type {
        LibraryType::Static if bobje.os() == Os::Windows => ".lib",
        LibraryType::Static => ".a",
        LibraryType::Dynamic => bobje.os().dll_suffix(),
    };
    match r#type {
        LibraryType::Static => {
            command.args(["--lib", "--crate-type", "staticlib"]);
            command.args(["--", "--print", "native-static-libs"]);
        }
        LibraryType::Dynamic => {
            let (cargo_args, rustc_args) = dynamic_library_args(bobje);
            command.args(cargo_args).arg("--").args(rustc_args);
        }
    }
    let Artifact {
        path: artifact,
        mut native_libs,
        ..
    } = run(&mut command, &bobje.manifest_dir, Some(suffix));
    copy_artifact(&artifact, &path);
    // Every program of Apple platforms links this already
    native_libs.retain(|library| library != "-lSystem");
    // Cargo prints the arguments of the Windows linker, but Clang links the program
    if bobje.os() == Os::Windows {
        for library in &mut native_libs {
            *library = match library.strip_suffix(".lib") {
                Some(name) => format!("-l{name}"),
                None => format!("-Wl,{library}"),
            };
        }
    }
    bobje.native_libs = native_libs;
}

/// The build of a program, the tests or the dynamic library of a crate with the libraries of the
/// packages it depends on
#[derive(Debug, Clone)]
pub(crate) struct CrateBuild {
    dir: String,
    profile: Profile,
    target: Option<Target>,
    is_app: bool,
    cargo_args: Vec<String>,
    rustc_args: Vec<String>,
    libraries: Vec<String>,
    flags: Vec<String>,
    staging_dir: String,
    /// The end of the name of the artifact, or `None` for an executable
    suffix: Option<&'static str>,
    output: String,
}

/// The tests of the library of a crate that also has a program with tests
pub(crate) fn library_tests_path(bobje: &Bobje) -> Option<String> {
    let krate = bobje.krate.as_ref()?;
    (bobje.profile == Profile::Test && krate.has_library && bobje.r#type.is_binary()).then(|| {
        format!(
            "{}/test_lib{}{}",
            bobje.out_dir_with_target(),
            bobje.name,
            bobje.os().exe_suffix()
        )
    })
}

/// Adds the task that builds the executable, tests or dynamic library of a crate
pub(crate) fn generate_crate_task(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    let links = NativeLinks::new(bobje);
    let krate = bobje.krate.as_ref().expect("package is a crate");
    let mut flags = links.linker_flags(bobje);
    if bobje.is_app && bobje.os() == Os::Android {
        flags.extend(android_app_flags(bobje));
    }
    let staging_dir = format!("{}/crate-libs/{}", bobje.out_dir_with_target(), bobje.name);
    let mut build = CrateBuild {
        dir: bobje.manifest_dir.clone(),
        profile: bobje.profile,
        target: bobje.target.clone(),
        is_app: bobje.is_app,
        cargo_args: vec!["--lib".to_string()],
        rustc_args: Vec::new(),
        libraries: links.libraries,
        flags,
        staging_dir,
        suffix: (bobje.os() == Os::Web).then(|| Os::Web.exe_suffix()),
        output: bobje.binary_path(),
    };
    let mut add = |build: CrateBuild| {
        let (libraries, output) = (build.libraries.clone(), build.output.clone());
        executor.add_task(TaskAction::Crate(build), libraries, vec![output]);
    };
    if let Some(output) = library_tests_path(bobje) {
        add(CrateBuild {
            staging_dir: format!("{}-lib", build.staging_dir),
            output,
            ..build.clone()
        });
    }
    if let Some(binary) = krate.binary.clone().filter(|_| bobje.r#type.is_binary()) {
        build.cargo_args = vec!["--bin".to_string(), binary];
    } else if !bobje.is_main {
        let r#type = LibraryType::Dynamic;
        (build.cargo_args, build.rustc_args) = dynamic_library_args(bobje);
        // The test profile would build the tests of the crate
        if build.profile == Profile::Test {
            build.profile = Profile::Debug;
        }
        build.suffix = Some(bobje.os().dll_suffix());
        build.output = bobje.library_path(r#type);
    }
    add(build);
}

impl CrateBuild {
    pub(crate) fn execute(&self) -> String {
        let mut command = cargo_rustc(&self.dir, self.profile, self.target.as_ref(), self.is_app);
        command
            .args(&self.cargo_args)
            .arg("--")
            .args(&self.rustc_args);
        let libraries = self.stage_libraries().unwrap_or_else(|error| {
            eprintln!("Can't copy the libraries of {}: {error}", self.dir);
            exit(1);
        });
        for argument in libraries.iter().chain(&self.flags) {
            command.arg("-C").arg(format!("link-arg={argument}"));
        }
        let artifact = run(&mut command, &self.dir, self.suffix);
        copy_artifact(&artifact.path, &self.output);
        if self
            .target
            .as_ref()
            .is_some_and(|target| target.os() == Os::Windows)
        {
            write_build_script_libraries(&self.output, &artifact.out_dirs);
        }
        format!("cargo rustc {}", self.output)
    }

    // Cargo doesn't see changes in the libraries it links, so their names have the hash of their
    // contents
    fn stage_libraries(&self) -> io::Result<Vec<String>> {
        if self.libraries.is_empty() {
            return Ok(Vec::new());
        }
        if Path::new(&self.staging_dir).exists() {
            fs::remove_dir_all(&self.staging_dir)?;
        }
        fs::create_dir_all(&self.staging_dir)?;
        let staging_dir = canonicalize(&self.staging_dir)?;
        self.libraries
            .iter()
            .map(|library| {
                let path = Path::new(library);
                // Dynamic libraries are found by their own name when the executable starts
                if path.extension().is_some_and(|extension| extension != "a") {
                    return Ok(canonicalize(path)?.display().to_string());
                }
                let hash = short_hash(&fs::read(path)?);
                let name = path.file_stem().expect("library has a name");
                let staged = staging_dir.join(format!("{}-{hash}.a", name.display()));
                fs::copy(path, &staged)?;
                Ok(staged.display().to_string())
            })
            .collect()
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_crates_with_the_packages_of_their_dependencies() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let write = |name: &str, contents: &str| {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        };
        write(
            "Cargo.toml",
            "[workspace]\nmembers = [\"app\", \"engine\"]\n\
             [workspace.package]\nversion = \"1.2.3\"\nauthors = [\"Someone\"]\n",
        );
        let package = |name: &str| {
            format!(
                "[package]\nname = \"{name}\"\nversion.workspace = true\nauthors.workspace = true\n"
            )
        };
        write(
            "app/Cargo.toml",
            &format!(
                "{}[package.metadata.bob.bundle.macos]\nhardened_runtime = true\n\
                 [dependencies]\nengine = {{ path = \"../engine\" }}\n",
                package("app")
            ),
        );
        write("app/src/main.rs", "fn main() {}\n");
        write("app/src/lib.rs", "");
        write(
            "engine/Cargo.toml",
            &format!(
                "{}[package.metadata.bob.dependencies]\nmul = {{ path = \"../mul\" }}\n",
                package("engine")
            ),
        );
        write("engine/src/lib.rs", "");

        let dir = |name: &str| root.join(name).display().to_string();
        assert!(Crate::read(&dir("mul")).is_none());
        let app = Crate::read(&dir("app")).unwrap();
        assert!(app.is_workspace);
        // A crate with both is a program itself and a library for others
        assert!(app.manifest(true).library.is_none());
        assert!(app.manifest(false).library.is_some());
        let manifest = app.manifest(true);
        assert_eq!(manifest.package.version, "1.2.3");
        assert_eq!(manifest.package.authors, ["Someone"]);
        let bundle = manifest.bundle.unwrap();
        assert_eq!(bundle.macos.hardened_runtime, Some(true));
        let Some(Dependency::Path { path }) = manifest.dependencies.get("mul") else {
            panic!("the package of the engine is missing");
        };
        assert!(path.ends_with("mul") && Path::new(path).is_absolute());
    }
}
