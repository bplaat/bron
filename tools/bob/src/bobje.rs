/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::process::exit;

use crate::args::{Args, Profile};
use crate::executor::ExecutorBuilder;
use crate::manifest::{Dependency, JarDependency, LibraryType, Manifest};
use crate::tasks::android::{
    detect_android, generate_aar_tasks, generate_aar_unpack_task, generate_android_dex_tasks,
    generate_android_final_apk_tasks, generate_android_res_tasks, link_android_classpath,
};
#[cfg(target_os = "macos")]
use crate::tasks::bundle::{bundle_is_lipo, detect_bundle, generate_bundle_tasks};
use crate::tasks::cx::{
    copy_cx_headers, detect_asm, detect_c, detect_cpp, detect_cx, detect_objc, detect_objcpp,
    generate_asm_tasks, generate_c_tasks, generate_cpp_tasks, generate_cx_test_main,
    generate_ld_cunit_tests, generate_ld_tasks, generate_objc_tasks, generate_objcpp_tasks,
};
use crate::tasks::jvm::maven::{self, Aar, Artifact, Coordinate};
use crate::tasks::jvm::{
    detect_jar, detect_java_kotlin, detect_kotlin, download_extract_jar_tasks, generate_jar_tasks,
    generate_javac_kotlinc_tasks,
};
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
    pub target: Option<String>,
    pub manifest_dir: String,
    pub manifest: Manifest,
    pub jar: Option<JarDependency>,
    pub aar: Option<Aar>,
    pub source_files: Vec<String>,
    /// Classpath entries that tasks of the build generate, also inputs of the compile tasks
    pub generated_classpath: Vec<String>,
    pub dependencies: BTreeMap<String, Bobje>,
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
        collect_maven_roots(args, manifest_dir, &mut HashSet::new(), &mut roots);
        let artifacts = maven::resolve(&roots);
        Self::with_artifacts(args, manifest_dir, executor, is_main, &artifacts)
    }

    fn with_artifacts(
        args: &Args,
        manifest_dir: &str,
        executor: &mut ExecutorBuilder,
        is_main: bool,
        artifacts: &[Artifact],
    ) -> Self {
        let (manifest, source_files) = read_manifest(args, manifest_dir);

        // Build target triple
        let target = args
            .target
            .clone()
            .or_else(|| manifest.build.target.clone());

        // MARK: Build dependencies
        let mut dependencies = BTreeMap::new();
        for (dep_name, dep) in &manifest.dependencies {
            if let Dependency::Path { path } = &dep {
                let dep_bobje = Bobje::with_artifacts(
                    args,
                    &format!("{manifest_dir}/{path}"),
                    executor,
                    false,
                    artifacts,
                );
                if !dep_bobje.r#type.is_library() {
                    eprintln!("Dependency '{dep_name}' in {path} is not a library");
                    exit(1);
                }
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
                    r#type: library.r#type,
                }
            } else {
                PackageType::Binary
            },
            name: manifest.package.name.clone(),
            version: manifest.package.version.clone(),
            target,
            manifest_dir: manifest_dir.to_string(),
            manifest,
            jar: None,
            aar: None,
            source_files,
            generated_classpath: Vec::new(),
            dependencies,
        };

        let mut visit_bobje = |bobje: &mut Bobje| {
            if detect_template(&bobje.source_files) {
                process_templates(bobje, executor);
            }
            if bobje.is_main && bobje.profile == Profile::Test && detect_cx(&bobje.source_files) {
                generate_cx_test_main(bobje);
            }
            if detect_cx(&bobje.source_files) {
                copy_cx_headers(bobje, executor);
            }
            if detect_asm(&bobje.source_files) {
                generate_asm_tasks(bobje, executor);
            }
            if detect_c(&bobje.source_files) {
                generate_c_tasks(bobje, executor);
            }
            if detect_cpp(&bobje.source_files) {
                generate_cpp_tasks(bobje, executor);
            }
            if detect_objc(&bobje.source_files) {
                generate_objc_tasks(bobje, executor);
            }
            if detect_objcpp(&bobje.source_files) {
                generate_objcpp_tasks(bobje, executor);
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
            if detect_cx(&bobje.source_files) {
                if bobje.profile == Profile::Test {
                    generate_ld_cunit_tests(bobje, executor);
                } else {
                    generate_ld_tasks(bobje, executor);
                }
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

        cfg_select! {
            target_os = "macos" => {
                if bobje.r#type.is_binary() && detect_bundle(&bobje) && bundle_is_lipo(&bobje) {
                    let mut bobje_x86_64 = bobje.clone();
                    bobje_x86_64.target = Some("x86_64-apple-darwin".to_string());
                    visit_bobje(&mut bobje_x86_64);

                    let mut bobje_aarch64 = bobje.clone();
                    bobje_aarch64.target = Some("aarch64-apple-darwin".to_string());
                    visit_bobje(&mut bobje_aarch64);
                } else {
                    visit_bobje(&mut bobje);
                }
                if bobje.r#type.is_binary() && detect_bundle(&bobje) {
                    generate_bundle_tasks(&bobje, executor);
                }
            }
            _ => visit_bobje(&mut bobje),
        }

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
            manifest_dir: "".to_string(),
            manifest: Manifest::default(),
            jar: jar.cloned(),
            aar,
            source_files: vec![],
            generated_classpath: Vec::new(),
            dependencies: BTreeMap::new(),
        };
        if let Some(jar) = jar {
            download_extract_jar_tasks(&bobje, executor, jar);
        }
        bobje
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
            format!("{}/{}/{}", self.target_dir, target, self.profile)
        } else {
            self.out_dir()
        }
    }
}

// MARK: Manifest
/// Reads the manifest of a package with its platform build config and automatic dependencies
fn read_manifest(args: &Args, manifest_dir: &str) -> (Manifest, Vec<String>) {
    let manifest_path = format!("{manifest_dir}/bob.toml");
    let mut manifest: Manifest =
        basic_toml::from_str(&fs::read_to_string(&manifest_path).unwrap_or_else(|err| {
            eprintln!("Can't read {manifest_path} file: {err}");
            exit(1);
        }))
        .unwrap_or_else(|err| {
            eprintln!("Can't parse {manifest_path} file: {err}");
            exit(1);
        });
    let source_files = index_files(&format!("{manifest_dir}/src/"));

    // Merge platform specific build config
    if cfg!(target_os = "macos")
        && let Some(macos_build) = &manifest.build.macos
    {
        manifest.build.merge(*macos_build.clone());
    }
    if cfg!(target_os = "linux")
        && let Some(linux_build) = &manifest.build.linux
    {
        manifest.build.merge(*linux_build.clone());
    }
    if cfg!(windows)
        && let Some(windows_build) = &manifest.build.windows
    {
        manifest.build.merge(*windows_build.clone());
    }

    // MARK: Auto dependencies
    let mut add = |name: &str, dependency: Dependency| {
        manifest.dependencies.insert(name.to_string(), dependency);
    };
    // Add libSystem dep when Cx on macOS
    if cfg!(target_os = "macos") && detect_cx(&source_files) {
        add(
            "libsystem",
            Dependency::Library {
                library: "System".to_string(),
            },
        );
    }
    // Add Foundation framework dep when using Objective-C
    if detect_objc(&source_files) || detect_objcpp(&source_files) {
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
        if detect_cx(&source_files) {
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
    (manifest, source_files)
}

/// Collects the Maven dependencies of a package and the libraries it depends on
fn collect_maven_roots(
    args: &Args,
    manifest_dir: &str,
    visited: &mut HashSet<String>,
    roots: &mut Vec<Coordinate>,
) {
    if !visited.insert(manifest_dir.to_string()) {
        return;
    }
    let (manifest, _) = read_manifest(args, manifest_dir);
    for dependency in manifest.dependencies.values() {
        match dependency {
            Dependency::Maven { maven } => {
                roots.push(Coordinate::parse(maven).unwrap_or_else(|error| {
                    eprintln!("{error} in {manifest_dir}/bob.toml");
                    exit(1);
                }));
            }
            Dependency::Path { path } => {
                collect_maven_roots(args, &format!("{manifest_dir}/{path}"), visited, roots);
            }
            _ => {}
        }
    }
}
