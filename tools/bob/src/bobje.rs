/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::exit;

use crate::args::{Args, Platform, Profile};
use crate::executor::ExecutorBuilder;
use crate::manifest::{Dependency, JarDependency, LibraryType, Manifest};
use crate::target::{Os, Target};
use crate::tasks::android::{
    android_abis, detect_android, generate_aar_tasks, generate_aar_unpack_task,
    generate_android_dex_tasks, generate_android_final_apk_tasks, generate_android_res_tasks,
    is_android_dir, link_android_classpath,
};
use crate::tasks::cargo::{Crate, build_crate_library, generate_crate_task};
use crate::tasks::cx::{
    copy_cx_headers, detect_cx, detect_objc, generate_cx_tasks, generate_cx_test_main,
    generate_ld_tasks,
};
use crate::tasks::jvm::maven::{self, Aar, Artifact, Coordinate};
use crate::tasks::jvm::{
    detect_jar, detect_java_kotlin, detect_kotlin, download_extract_jar_tasks, generate_jar_tasks,
    generate_javac_kotlinc_tasks, generate_jni_tasks,
};
use crate::tasks::swift::{detect_swift, generate_swift_task};
use crate::tasks::template::{detect_template, process_templates};
use crate::utils::index_files;

// MARK: PackageType
#[derive(Copy, Clone)]
pub(crate) enum PackageType {
    Binary,
    Library { r#type: LibraryType },
    ExternalJar,
}

impl PackageType {
    pub(crate) const fn is_binary(&self) -> bool {
        matches!(self, PackageType::Binary)
    }

    pub(crate) const fn is_library(&self) -> bool {
        matches!(self, PackageType::Library { .. })
    }

    pub(crate) const fn is_external_jar(&self) -> bool {
        matches!(self, PackageType::ExternalJar)
    }
}

// MARK: Bobje
#[derive(Clone)]
pub(crate) struct Bobje {
    pub target_dir: String,
    pub profile: Profile,
    pub is_main: bool,
    pub r#type: PackageType,
    pub name: String,
    pub version: String,
    pub target: Option<Target>,
    /// Whether the package is a part of a packaged app
    pub is_app: bool,
    pub manifest_dir: String,
    pub manifest: Manifest,
    pub jar: Option<JarDependency>,
    pub aar: Option<Aar>,
    pub source_files: Vec<String>,
    /// Classpath entries that tasks of the build generate, also inputs of the compile tasks
    pub generated_classpath: Vec<String>,
    pub dependencies: BTreeMap<String, Bobje>,
    /// The Rust crate of the package
    pub krate: Option<Crate>,
    /// The system libraries that the static library of the crate needs
    pub native_libs: Vec<String>,
    /// The dynamic libraries for the native methods of a Java or Kotlin package
    pub native_libraries: Vec<NativeLibrary>,
    /// The lowest Android version of the app or library that the package is built for
    pub android_min_sdk: Option<u16>,
    /// Whether the Android app also gets an App Bundle for Google Play
    pub aab: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NativeLibrary {
    /// The ABI of an Android library
    pub abi: String,
    pub path: String,
}

impl Bobje {
    pub(crate) fn new(
        args: &Args,
        manifest_dir: &str,
        executor: &mut ExecutorBuilder,
        is_main: bool,
    ) -> Self {
        // Resolve the Maven dependencies of all packages together, so each artifact gets one
        // version
        let mut roots = Vec::new();
        collect_maven_roots(
            args,
            manifest_dir,
            &mut Vec::new(),
            &mut HashSet::new(),
            &mut roots,
        );
        let artifacts = maven::resolve(&roots);
        Self::with_artifacts(
            args,
            manifest_dir,
            executor,
            is_main,
            &artifacts,
            None,
            None,
        )
    }

    /// The dynamic library of a native package
    pub(crate) fn dynamic_library(
        args: &Args,
        manifest_dir: &str,
        executor: &mut ExecutorBuilder,
    ) -> Self {
        let r#type = Some(LibraryType::Dynamic);
        let library = Self::with_artifacts(args, manifest_dir, executor, false, &[], r#type, None);
        library.check_library();
        library
    }

    fn with_artifacts(
        args: &Args,
        manifest_dir: &str,
        executor: &mut ExecutorBuilder,
        is_main: bool,
        artifacts: &[Artifact],
        library_type: Option<LibraryType>,
        android_min_sdk: Option<u16>,
    ) -> Self {
        let (manifest, source_files, krate) =
            read_manifest(args, manifest_dir, is_main, android_min_sdk.is_some());

        // All packages of an app are built for the Android version of the app
        let android_min_sdk = android_min_sdk
            .or_else(|| is_android_dir(manifest_dir).then(|| manifest.android().min_sdk_version));

        // Build target
        let target = args
            .target
            .clone()
            .or_else(|| manifest.build.target.as_deref().map(Target::parse));

        // MARK: Build dependencies
        let mut dependencies = BTreeMap::new();
        let mut native_libraries = Vec::new();
        for (dep_name, dep) in &manifest.dependencies {
            // Java and Kotlin load native packages as dynamic libraries
            if let Dependency::Path { path } = &dep
                && detect_java_kotlin(&source_files)
                && is_native_package(args, &join(manifest_dir, path))
            {
                let targets = if let Some(min_sdk) = android_min_sdk {
                    android_abis(min_sdk)
                        .map(|(abi, target)| (abi, Some(target)))
                        .to_vec()
                } else {
                    vec![("", target.clone())]
                };
                for (abi, target) in targets {
                    let library = Bobje::dynamic_library(
                        &Args {
                            target,
                            ..args.clone()
                        },
                        &join(manifest_dir, path),
                        executor,
                    );
                    native_libraries.push(NativeLibrary {
                        abi: abi.to_string(),
                        path: library.library_path(LibraryType::Dynamic),
                    });
                }
            } else if let Dependency::Path { path } = &dep {
                let dep_bobje = Bobje::with_artifacts(
                    args,
                    &join(manifest_dir, path),
                    executor,
                    false,
                    artifacts,
                    None,
                    android_min_sdk,
                );
                dep_bobje.check_library();
                // An Android library is used as the AAR it builds, just like one from Maven
                let dep_bobje = if detect_android(&dep_bobje) {
                    let aar = generate_aar_unpack_task(&dep_bobje, executor);
                    let jar = JarDependency {
                        version: dep_bobje.version.clone(),
                        path: Some(format!("{}/classes.jar", aar.dir)),
                        url: None,
                    };
                    dependencies.extend(
                        dep_bobje
                            .dependencies
                            .into_iter()
                            .filter(|(_, dependency)| dependency.r#type.is_external_jar()),
                    );
                    Bobje::new_external(
                        args,
                        &dep_bobje.name,
                        &dep_bobje.version,
                        Some(&jar),
                        Some(aar),
                        executor,
                    )
                } else {
                    dep_bobje
                };
                dependencies.insert(dep_bobje.name.clone(), dep_bobje);
            }

            if let Dependency::Jar { jar } = &dep {
                let dep_bobje =
                    Bobje::new_external(args, dep_name, &jar.version, Some(jar), None, executor);
                dependencies.insert(dep_bobje.name.clone(), dep_bobje);
            }
        }
        for artifact in artifacts {
            let jar = artifact.jar.as_ref().map(|path| JarDependency {
                version: artifact.coordinate.version.clone(),
                path: Some(path.clone()),
                url: None,
            });
            let dep_bobje = Bobje::new_external(
                args,
                &artifact.coordinate.key(),
                &artifact.coordinate.version,
                jar.as_ref(),
                artifact.aar.clone(),
                executor,
            );
            dependencies.insert(dep_bobje.name.clone(), dep_bobje);
        }

        // MARK: Generate tasks
        let mut bobje = Self {
            target_dir: args.target_dir.clone(),
            profile: args.profile,
            is_main,
            r#type: if let Some(library) = &manifest.library {
                PackageType::Library {
                    r#type: library_type.unwrap_or(library.r#type),
                }
            } else {
                PackageType::Binary
            },
            name: manifest.package.name.clone(),
            version: manifest.package.version.clone(),
            target,
            is_app: args.platform.is_some(),
            manifest_dir: manifest_dir.to_string(),
            manifest,
            jar: None,
            aar: None,
            source_files,
            generated_classpath: Vec::new(),
            dependencies,
            krate,
            native_libs: Vec::new(),
            native_libraries,
            android_min_sdk,
            aab: is_main && args.aab,
        };

        let mut visit_bobje = |bobje: &mut Bobje| {
            if detect_template(&bobje.source_files) {
                process_templates(bobje, executor);
            }
            if detect_swift(&bobje.source_files) {
                generate_swift_task(bobje, executor);
            }
            if bobje.is_native() && bobje.krate.is_none() {
                if bobje.is_main && bobje.profile == Profile::Test {
                    generate_cx_test_main(bobje);
                }
                copy_cx_headers(bobje);
                generate_cx_tasks(bobje, &[], executor);
            }
            if detect_android(bobje) {
                generate_android_res_tasks(bobje, executor);
            }
            if detect_java_kotlin(&bobje.source_files) {
                if detect_android(bobje) {
                    link_android_classpath(bobje);
                }
                generate_javac_kotlinc_tasks(bobje, executor);
            }
            if bobje.krate.is_some() {
                match bobje.r#type {
                    PackageType::Library { r#type }
                        if !bobje.is_main || bobje.profile != Profile::Test =>
                    {
                        // A static library leaves its dependencies to the package that links it
                        if r#type == LibraryType::Dynamic && !bobje.manifest.dependencies.is_empty()
                        {
                            generate_crate_task(bobje, executor);
                        } else {
                            build_crate_library(bobje, r#type);
                        }
                    }
                    _ => generate_crate_task(bobje, executor),
                }
            } else if bobje.is_native() {
                generate_ld_tasks(bobje, executor);
            } else if detect_cx(&bobje.source_files) {
                generate_jni_tasks(bobje, executor);
            }
            if bobje.r#type.is_binary() {
                if detect_android(bobje) {
                    generate_android_dex_tasks(bobje, executor);
                    generate_android_final_apk_tasks(bobje, executor);
                }
                if bobje.profile != Profile::Test && detect_jar(bobje) {
                    generate_jar_tasks(bobje, executor);
                }
            } else if detect_android(bobje) {
                generate_aar_tasks(bobje, executor);
            }
        };

        visit_bobje(&mut bobje);
        bobje
    }

    fn new_external(
        args: &Args,
        name: &str,
        version: &str,
        jar: Option<&JarDependency>,
        aar: Option<Aar>,
        executor: &mut ExecutorBuilder,
    ) -> Self {
        let bobje = Self {
            target_dir: args.target_dir.clone(),
            profile: args.profile,
            is_main: false,
            r#type: PackageType::ExternalJar,
            name: name.to_string(),
            version: version.to_string(),
            target: args.target.clone(),
            is_app: false,
            manifest_dir: "".to_string(),
            manifest: Manifest::default(),
            jar: jar.cloned(),
            native_libraries: aar
                .as_ref()
                .map_or_else(Vec::new, |aar| aar.native_libraries.clone()),
            aar,
            source_files: vec![],
            generated_classpath: Vec::new(),
            dependencies: BTreeMap::new(),
            krate: None,
            native_libs: Vec::new(),
            android_min_sdk: None,
            aab: false,
        };
        if let Some(jar) = jar {
            download_extract_jar_tasks(&bobje, executor, jar);
        }
        bobje
    }

    /// Whether the package is a Rust, C, C++, Objective-C or Swift program or library. The C sources
    /// of a Java or Kotlin package are the library of its native methods instead.
    pub(crate) fn is_native(&self) -> bool {
        self.krate.is_some() || detect_native(&self.source_files)
    }

    /// Whether a Java or Kotlin package or one of its dependencies has native methods
    pub(crate) fn has_native_code(&self) -> bool {
        !self.all_native_libraries().is_empty()
            || (detect_cx(&self.source_files) && detect_java_kotlin(&self.source_files))
    }

    /// The native libraries of the package and all its dependencies
    pub(crate) fn all_native_libraries(&self) -> Vec<NativeLibrary> {
        self.collect_native_libraries(true)
    }

    /// The native libraries without those of other AARs, which are packed in the AAR of the package
    pub(crate) fn own_native_libraries(&self) -> Vec<NativeLibrary> {
        self.collect_native_libraries(false)
    }

    fn collect_native_libraries(&self, with_external: bool) -> Vec<NativeLibrary> {
        let mut libraries = self.native_libraries.clone();
        for dependency in self.dependencies.values() {
            if with_external || !dependency.r#type.is_external_jar() {
                for library in dependency.collect_native_libraries(with_external) {
                    if !libraries.contains(&library) {
                        libraries.push(library);
                    }
                }
            }
        }
        libraries
    }

    fn check_library(&self) {
        if !self.r#type.is_library() {
            eprintln!("{} is a dependency but not a library", self.manifest_dir);
            exit(1);
        }
    }

    pub(crate) fn os(&self) -> Os {
        self.target.as_ref().map_or(Os::HOST, Target::os)
    }

    /// The directory that all packages of the build share
    pub(crate) fn shared_out_dir(&self) -> String {
        format!("{}/{}", self.target_dir, self.profile)
    }

    /// The directory for the output of the package, Android libraries have their own because
    /// their classes are packed in an AAR
    pub(crate) fn out_dir(&self) -> String {
        if self.r#type.is_library() && detect_android(self) {
            format!("{}/libs/{}", self.shared_out_dir(), self.name)
        } else {
            self.shared_out_dir()
        }
    }

    pub(crate) fn out_dir_with_target(&self) -> String {
        if let Some(target) = &self.target {
            format!("{}/{}/{}", self.target_dir, target.triple, self.profile)
        } else {
            self.out_dir()
        }
    }

    /// The program or tests of a native package
    pub(crate) fn binary_path(&self) -> String {
        let (prefix, suffix) = match self.os() {
            _ if self.profile == Profile::Test => ("test_", self.os().exe_suffix()),
            Os::Android if self.is_app => ("lib", ".so"),
            os => ("", os.exe_suffix()),
        };
        format!(
            "{}/{prefix}{}{suffix}",
            self.out_dir_with_target(),
            self.name
        )
    }

    pub(crate) fn library_path(&self, r#type: LibraryType) -> String {
        let suffix = match r#type {
            LibraryType::Static => ".a",
            LibraryType::Dynamic => self.os().dll_suffix(),
        };
        format!("{}/lib{}{suffix}", self.out_dir_with_target(), self.name)
    }

    /// The name of a source file relative to the sources or generated sources
    pub(crate) fn source_name<'a>(&self, source_file: &'a str) -> &'a str {
        source_file
            .strip_prefix(&format!("{}/src/", self.manifest_dir))
            // The libraries of all Android ABIs share the generated sources of the package
            .or_else(|| Some(source_file.split_once("/src-gen/")?.1))
            .expect("source file is in a source directory")
    }
}

// MARK: Manifest
/// Reads the bob.toml or Cargo.toml of a package with its platform build config and automatic
/// dependencies, a library in an Android app is also built for Android
pub(crate) fn read_manifest(
    args: &Args,
    manifest_dir: &str,
    is_main: bool,
    is_android: bool,
) -> (Manifest, Vec<String>, Option<Crate>) {
    let manifest_path = format!("{manifest_dir}/bob.toml");
    let krate = Crate::read(manifest_dir);
    if krate.is_some() && Path::new(&manifest_path).exists() {
        eprintln!(
            "{manifest_dir} has a bob.toml and a Cargo.toml, move the settings of bob to \
             [package.metadata.bob] in the Cargo.toml"
        );
        exit(1);
    }
    let mut manifest: Manifest = match &krate {
        Some(krate) => krate.manifest(is_main),
        None => basic_toml::from_str(&fs::read_to_string(&manifest_path).unwrap_or_else(|err| {
            eprintln!("Can't read {manifest_path} file: {err}");
            exit(1);
        }))
        .unwrap_or_else(|err| {
            eprintln!("Can't parse {manifest_path} file: {err}");
            exit(1);
        }),
    };
    // The checkout of a repository is a project like any other
    for dependency in manifest.dependencies.values_mut() {
        if let Dependency::Git(git) = dependency {
            let path = git.checkout().unwrap_or_else(|error| {
                eprintln!("{error}");
                exit(1);
            });
            *dependency = Dependency::Path {
                path: path.display().to_string(),
            };
        }
    }
    // JavaScript calls the functions of a web app, so a library is one too
    if is_main && args.platform == Some(Platform::Web) {
        manifest.library = None;
    }
    // Cargo builds all sources of a crate
    let source_files = if krate.is_some() {
        Vec::new()
    } else {
        index_files(&format!("{manifest_dir}/src/"))
    };

    manifest.build.merge_os(match &args.target {
        Some(target) => target.os(),
        None if is_android || is_android_dir(manifest_dir) => Os::Android,
        None => Os::HOST,
    });

    // MARK: Auto dependencies
    let mut add = |name: &str, dependency: Dependency| {
        manifest.dependencies.insert(name.to_string(), dependency);
    };
    // Add Foundation framework dep when using Objective-C
    if detect_objc(&source_files) {
        add(
            "foundation",
            Dependency::Framework {
                framework: "Foundation".to_string(),
            },
        );
    }
    // Add Kotlin stdlib when Kotlin is used
    if detect_kotlin(&source_files) {
        add(
            "kotlin-stdlib",
            Dependency::Maven {
                maven: "org.jetbrains.kotlin:kotlin-stdlib:2.0.0".to_string(),
            },
        );
    }
    // Add test libraries dependencies
    if args.profile == Profile::Test {
        if is_main && detect_cx(&source_files) && !detect_java_kotlin(&source_files) {
            add(
                "cunit",
                Dependency::PkgConfig {
                    pkg_config: "cunit".to_string(),
                },
            );
        }
        if detect_java_kotlin(&source_files) {
            add(
                "junit",
                Dependency::Maven {
                    maven: "junit:junit:4.13.2".to_string(),
                },
            );
        }
    }
    (manifest, source_files, krate)
}

fn join(dir: &str, path: &str) -> String {
    Path::new(dir).join(path).display().to_string()
}

fn detect_native(source_files: &[String]) -> bool {
    (detect_cx(source_files) || detect_swift(source_files)) && !detect_java_kotlin(source_files)
}

fn is_native_package(args: &Args, manifest_dir: &str) -> bool {
    let (_, source_files, krate) = read_manifest(args, manifest_dir, false, false);
    krate.is_some() || detect_native(&source_files)
}

/// Collects the Maven dependencies of a package and the libraries it depends on
fn collect_maven_roots(
    args: &Args,
    manifest_dir: &str,
    path: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
    roots: &mut Vec<Coordinate>,
) {
    let dir = Path::new(manifest_dir)
        .canonicalize()
        .unwrap_or_else(|error| {
            eprintln!("Can't find {manifest_dir}: {error}");
            exit(1);
        });
    if path.contains(&dir) {
        eprintln!("Package {} depends on itself", dir.display());
        exit(1);
    }
    if !visited.insert(dir.clone()) {
        return;
    }
    path.push(dir);
    let (manifest, _, _) = read_manifest(args, manifest_dir, false, false);
    for dependency in manifest.dependencies.values() {
        match dependency {
            Dependency::Maven { maven } => {
                roots.push(Coordinate::parse(maven).unwrap_or_else(|error| {
                    eprintln!("{error} in the manifest of {manifest_dir}");
                    exit(1);
                }));
            }
            Dependency::Path {
                path: dependency_path,
            } => {
                collect_maven_roots(
                    args,
                    &join(manifest_dir, dependency_path),
                    path,
                    visited,
                    roots,
                );
            }
            _ => {}
        }
    }
    path.pop();
}
