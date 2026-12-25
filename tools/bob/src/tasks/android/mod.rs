/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::path::{Path, PathBuf};
use std::process::{Command, Output, exit};
use std::thread::sleep;
use std::time::Duration;
use std::{env, fs};

use build_utils::android::Sdk;

use crate::args::Profile;
use crate::bobje::NativeLibrary;
use crate::command::Cmd;
use crate::executor::{ExecutorBuilder, TaskAction};
use crate::manifest::AndroidMetadata;
use crate::target::Target;
use crate::tasks::jvm::maven::{self, Aar, Coordinate};
use crate::tasks::jvm::{
    CLASSPATH_SEPARATOR, external_jar_dirs, external_jar_outputs, external_jar_rules, find_modules,
    get_class_name, jdk, jdk_bin,
};
use crate::utils::{index_files, write_file_when_different};
use crate::{Bobje, artifacts};

pub(crate) mod manifest_merge;
pub(crate) mod xml;

/// The Java version of the code of Android apps, newer APIs are missing on older phones
pub(crate) const JAVA_VERSION: &str = "17";

/// Packs App Bundles for Google Play
const BUNDLETOOL: &str = "com.android.tools.build:bundletool:1.18.3";

// MARK: Android vars
struct AndroidVars {
    id: String,
    android_metadata: AndroidMetadata,
    platform_jar: String,
}

impl AndroidVars {
    fn new(bobje: &Bobje) -> Self {
        let id = bobje.manifest.package.id.as_ref().unwrap_or_else(|| {
            eprintln!("Manifest package id is required");
            exit(1);
        });
        let android_metadata = bobje.manifest.android();
        let sdk = Sdk::find_for_api(u32::from(android_metadata.target_sdk_version)).unwrap_or_else(
            |error| {
                eprintln!("{error}");
                exit(1);
            },
        );
        let command_line_tools = sdk.command_line_tools_bin().unwrap_or_else(|error| {
            eprintln!("{error}");
            exit(1);
        });

        setup_environment(&sdk, Some(command_line_tools));

        Self {
            id: id.clone(),
            android_metadata,
            platform_jar: sdk.platform_jar.display().to_string(),
        }
    }
}

/// Finds the Android tools and their JDK for all commands of the build
#[allow(unsafe_code)]
pub(crate) fn setup_environment(sdk: &Sdk, command_line_tools: Option<PathBuf>) {
    let mut path = command_line_tools.into_iter().collect::<Vec<_>>();
    path.extend([sdk.build_tools.clone(), sdk.home.join("platform-tools")]);
    path.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    let path = env::join_paths(path).expect("Can't join paths");
    // SAFETY: This runs during single-threaded setup, so there are no concurrent environment reads or writes anywhere in the process.
    unsafe {
        env::set_var("PATH", path);
        env::set_var("JAVA_HOME", jdk().home());
    }
}

pub(crate) fn detect_android(bobje: &Bobje) -> bool {
    is_android_dir(&bobje.manifest_dir)
}

pub(crate) fn is_android_dir(dir: &str) -> bool {
    Path::new(&format!("{dir}/AndroidManifest.xml")).exists()
}

// MARK: Android native libraries
/// The ABIs of an app with native libraries and the targets that build them
pub(crate) fn android_abis(min_sdk_version: u16) -> [(&'static str, Target); 2] {
    [
        ("arm64-v8a", "aarch64-linux-android"),
        ("x86_64", "x86_64-linux-android"),
    ]
    .map(|(abi, triple)| (abi, Target::new(triple, min_sdk_version)))
}

/// The native libraries with their names in an APK or AAR
fn native_library_entries(libraries: &[NativeLibrary], dir: &str) -> Vec<(String, String)> {
    let mut entries = Vec::<(String, String)>::new();
    for library in libraries {
        let file_name = library.path.rsplit(['/', '\\']).next().unwrap_or_default();
        let name = format!("{dir}/{}/{file_name}", library.abi);
        if let Some((path, _)) = entries.iter().find(|(_, other)| *other == name) {
            eprintln!(
                "Two native libraries have the same name: {path} and {}",
                library.path
            );
            exit(1);
        }
        entries.push((library.path.clone(), name));
    }
    entries
}

// MARK: Android resources
/// Links the resources of an app or library with those of its AARs, and compiles the R classes. An
/// app gets them in its APK, a library only compiles against them.
pub(crate) fn generate_android_res_tasks(bobje: &mut Bobje, executor: &mut ExecutorBuilder) {
    let vars = AndroidVars::new(bobje);
    let is_library = bobje.r#type.is_library();
    let no_crunch = (bobje.profile != Profile::Release).then_some("--no-crunch");

    // Non-final ids keep the references to resources in the code, so R8 sees which ones are used
    let mut link_command =
        Cmd::new("aapt2").args(["link", "--auto-add-overlay", "--non-final-ids"]);
    let mut link_inputs = Vec::new();
    let mut r_packages = Vec::new();
    let mut library_manifests = Vec::new();

    // Add the AARs, later resources replace earlier ones so our own libraries go after those of
    // Maven, which have a colon in their name
    let mut aars = bobje
        .dependencies
        .values()
        .filter_map(|dependency| dependency.aar.as_ref().map(|aar| (dependency, aar)))
        .collect::<Vec<_>>();
    aars.sort_by_key(|(dependency, _)| !dependency.name.contains(':'));
    for (dependency, aar) in aars {
        if aar.min_sdk_version > vars.android_metadata.min_sdk_version {
            eprintln!(
                "Dependency '{}' needs a min_sdk_version of at least {}",
                dependency.name, aar.min_sdk_version
            );
            exit(1);
        }
        let manifest = format!("{}/AndroidManifest.xml", aar.dir);
        if aar.has_assets {
            link_command = link_command.args(["-A", &format!("{}/assets", aar.dir)]);
            link_inputs.push(manifest.clone());
        }
        if aar.has_res {
            let compiled_res = format!(
                "{}/aar-res/{}.zip",
                dependency.out_dir(),
                dependency.name.replace(':', "-")
            );
            executor.add_task_cmd(
                Cmd::new("aapt2").arg("compile").args(no_crunch).args([
                    "--dir",
                    &format!("{}/res", aar.dir),
                    "-o",
                    &compiled_res,
                ]),
                vec![manifest.clone()],
                vec![compiled_res.clone()],
            );
            link_command =
                link_command.args(["-R", &compiled_res, "--extra-packages", &aar.package]);
            link_inputs.push(compiled_res);
            r_packages.push(aar.package.clone());
        }
        library_manifests.push(manifest);
    }

    // Add the assets and resources of the package itself
    let assets_dir = assets_dir(bobje, &vars);
    if Path::new(&assets_dir).exists() {
        link_inputs.extend(index_files(&assets_dir));
        link_command = link_command.args(["-A", &assets_dir]);
    }
    let compiled_res_dir = format!("{}/res", bobje.out_dir());
    for (res_file, compiled_res_file) in
        compiled_res_files(&res_dir(bobje, &vars), &compiled_res_dir)
    {
        executor.add_task_cmd(
            Cmd::new("aapt2")
                .arg("compile")
                .args(no_crunch.filter(|_| res_file.contains(".png")))
                .args([&res_file, "-o", &compiled_res_dir]),
            vec![res_file],
            vec![compiled_res_file.clone()],
        );
        link_command = link_command.args(["-R", &compiled_res_file]);
        link_inputs.push(compiled_res_file);
    }

    // Merge the manifests of the libraries into the manifest of the app
    let mut manifest = format!("{}/AndroidManifest.xml", bobje.manifest_dir);
    if !is_library {
        // Android then uses the libraries in the APK instead of a copy
        if bobje.has_native_code() {
            let native_manifest = format!("{}/native/AndroidManifest.xml", bobje.out_dir());
            write_file_when_different(
                &native_manifest,
                r#"<manifest><application android:extractNativeLibs="false" /></manifest>"#,
            )
            .expect("Can't write the manifest for native libraries");
            library_manifests.push(native_manifest);
        }
        let merged_manifest = format!("{}/AndroidManifest.xml", bobje.out_dir());
        let mut merge_inputs = vec![manifest.clone()];
        merge_inputs.extend(library_manifests.iter().cloned());
        executor.add_task(
            TaskAction::MergeManifest {
                app: manifest,
                libraries: library_manifests,
                application_id: vars.id.clone(),
                output: merged_manifest.clone(),
            },
            merge_inputs,
            vec![merged_manifest.clone()],
        );
        manifest = merged_manifest;
    }
    link_inputs.push(manifest.clone());

    let linked_apk = linked_apk_path(bobje);
    let src_gen_dir = format!("{}/src-gen", bobje.out_dir());
    link_command = link_command
        .args(["--manifest", &manifest, "--java", &src_gen_dir])
        .args(["--version-name", &bobje.version, "--version-code"])
        .arg(version_code(&bobje.version).to_string())
        .arg("--min-sdk-version")
        .arg(vars.android_metadata.min_sdk_version.to_string())
        .arg("--target-sdk-version")
        .arg(vars.android_metadata.target_sdk_version.to_string())
        .args(["-I", &vars.platform_jar, "-o", &linked_apk])
        // R8 shrinks resources in the proto format
        .arg(if bobje.profile == Profile::Release {
            "--proto-format"
        } else {
            "--debug-mode"
        });
    let mut link_outputs = vec![linked_apk];
    // The classes that the manifest and layouts name, older R8 versions don't keep them itself
    if !is_library && bobje.profile == Profile::Release {
        let rules = aapt_rules_path(bobje);
        link_command = link_command.args(["--proguard", &rules, "--proguard-minimal-keep-rules"]);
        link_outputs.push(rules);
    }

    // An app compiles its own R class with its sources, a library keeps all R classes out of its AAR
    let r_classes_dir = r_classes_dir(bobje);
    let r_java_path = |package: &str| format!("{src_gen_dir}/{}/R.java", package.replace('.', "/"));
    if is_library {
        let r_txt = r_txt_path(bobje);
        link_command = link_command.args(["--output-text-symbols", &r_txt]);
        link_outputs.push(r_txt);
        r_packages.push(vars.id);
    } else {
        let r_java_path = r_java_path(&vars.id);
        link_outputs.push(r_java_path.clone());
        bobje.source_files.push(r_java_path);
    }
    let mut actions = vec![TaskAction::Command(link_command)];
    if !r_packages.is_empty() {
        link_outputs.push(r_classes_dir.clone());
        bobje.generated_classpath.push(r_classes_dir.clone());
        let r_java_paths = r_packages
            .iter()
            .map(|package| r_java_path(package))
            .collect::<Vec<_>>();
        actions.push(TaskAction::Command(
            Cmd::new(jdk_bin("javac"))
                .args(["--release", JAVA_VERSION, "-d", &r_classes_dir])
                .args(&r_java_paths),
        ));
        link_outputs.extend(r_java_paths.iter().map(|path| {
            format!(
                "{r_classes_dir}/{}.class",
                get_class_name(path).replace('.', "/")
            )
        }));
    }
    executor.add_task(TaskAction::Multiple(actions), link_inputs, link_outputs);
}

/// The classes of the R classes of the libraries
fn r_classes_dir(bobje: &Bobje) -> String {
    format!("{}/r-classes", bobje.out_dir())
}

fn res_dir(bobje: &Bobje, vars: &AndroidVars) -> String {
    format!(
        "{}/{}",
        bobje.manifest_dir,
        vars.android_metadata
            .resources_dir
            .as_deref()
            .unwrap_or("res")
    )
}

fn assets_dir(bobje: &Bobje, vars: &AndroidVars) -> String {
    format!(
        "{}/{}",
        bobje.manifest_dir,
        vars.android_metadata
            .assets_dir
            .as_deref()
            .unwrap_or("assets")
    )
}

/// The list of resources that an AAR has for its R class
fn r_txt_path(bobje: &Bobje) -> String {
    format!("{}/R.txt", bobje.out_dir())
}

/// The resource files of a res directory and the compiled files aapt2 writes for them
fn compiled_res_files(res_dir: &str, compiled_res_dir: &str) -> Vec<(String, String)> {
    if !Path::new(res_dir).exists() {
        return Vec::new();
    }
    index_files(res_dir)
        .into_iter()
        .map(|res_file| {
            let mut name = res_file
                .trim_start_matches(res_dir)
                .trim_start_matches(['/', '\\'])
                .replace(['/', '\\'], "_");
            // aapt2 compiles value resources to tables, the other resources keep their extension
            if name.starts_with("values")
                && let Some(stem) = name.strip_suffix(".xml")
            {
                name = format!("{stem}.arsc");
            }
            let compiled_res_file = format!("{compiled_res_dir}/{name}.flat");
            (res_file, compiled_res_file)
        })
        .collect()
}

// MARK: Link classpath
pub(crate) fn link_android_classpath(bobje: &mut Bobje) {
    let vars = AndroidVars::new(bobje);
    bobje.manifest.build.classpath.push(vars.platform_jar);
}

// MARK: Android classes.dex
pub(crate) fn generate_android_dex_tasks(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    let vars = AndroidVars::new(bobje);
    let classes_dir = format!("{}/classes", bobje.out_dir());
    let mut packages = package_dirs(bobje)
        .iter()
        .map(|package| format!("{classes_dir}/{package}"))
        .collect::<Vec<_>>();
    packages.extend(
        bobje
            .dependencies
            .values()
            .filter_map(|dependency| dependency.aar.as_ref())
            .filter(|aar| aar.has_res)
            .map(|aar| format!("{}/{}", r_classes_dir(bobje), aar.package.replace('.', "/"))),
    );
    // Libraries can share a package name
    packages.sort();
    packages.dedup();

    // Pass the classes in a file, those of large dependencies don't fit in the arguments of a command
    let classes_list = format!("{}/classes.txt", bobje.out_dir());
    let services = services_path(bobje);
    let mut inputs = packages.clone();
    inputs.extend(external_jar_outputs(bobje));
    let list_classes = TaskAction::ListClasses {
        packages,
        jars: external_jar_dirs(bobje),
        list: classes_list.clone(),
        services: services.clone(),
    };

    // Compile classes.dex with r8 task
    if bobje.profile == Profile::Release {
        // Write proguard config file
        let mut proguard_config = include_str!("rules.pro").to_string();
        for keep in &vars.android_metadata.proguard_keep {
            proguard_config.push_str(&format!("-keep {keep}\n"));
        }
        let proguard_config_path = format!("{}/proguard.cfg", bobje.out_dir());
        write_file_when_different(&proguard_config_path, &proguard_config)
            .expect("Can't write proguard.cfg");

        // Add r8 task, which also removes the resources that the remaining code doesn't use
        let linked_apk = linked_apk_path(bobje);
        let shrunk_apk = shrunk_apk_path(bobje);
        let mut r8_command = Cmd::new("r8")
            .args(["--release", "--dex", "--min-api"])
            .arg(vars.android_metadata.min_sdk_version.to_string())
            .args(["--lib", &vars.platform_jar])
            .args(["--output", &dex_zip_path(bobje)])
            .args(["--pg-conf", &proguard_config_path])
            .args(["--pg-conf", &aapt_rules_path(bobje)])
            .args(["--android-resources", &linked_apk, &shrunk_apk])
            // The mapping to read stack traces, without it R8 keeps larger line tables in the DEX
            .args(["--pg-map-output", &mapping_path(bobje)])
            // Don't list the rules of dependencies that match nothing
            .args(["--map-diagnostics", "info", "none"]);
        // R8 uses sun.misc.Unsafe, JDK 24 and newer warn about that and JDK 23 added this flag
        if jdk().major_version() >= Some(23) {
            r8_command = r8_command.env("R8_OPTS", "--sun-misc-unsafe-memory-access=allow");
        }
        // The R8 rules that the dependencies ship for their consumers
        let aar_rules = bobje
            .dependencies
            .values()
            .filter_map(|dependency| dependency.aar.as_ref())
            .map(|aar| format!("{}/proguard.txt", aar.dir))
            .filter(|rules| Path::new(rules).exists());
        for rules in external_jar_rules(bobje).into_iter().chain(aar_rules) {
            r8_command = r8_command.args(["--pg-conf", &rules]);
        }
        if let Some(rules) = &vars.android_metadata.proguard_rules {
            let rules = format!("{}/{rules}", bobje.manifest_dir);
            r8_command = r8_command.args(["--pg-conf", &rules]);
            inputs.push(rules);
        }
        r8_command = r8_command.args([services.clone(), format!("@{classes_list}")]);
        inputs.extend([linked_apk, proguard_config_path, aapt_rules_path(bobje)]);
        executor.add_task(
            TaskAction::Multiple(vec![list_classes, TaskAction::Command(r8_command)]),
            inputs,
            vec![dex_zip_path(bobje), shrunk_apk.clone(), services],
        );

        // Convert the resources to the binary format without their names and long paths
        let binary_apk = format!("{}/{}-binary.apk", bobje.out_dir(), bobje.name);
        let optimized_apk = optimized_apk_path(bobje);
        executor.add_task(
            TaskAction::Multiple(vec![
                TaskAction::Command(Cmd::new("aapt2").args([
                    "convert",
                    "-o",
                    &binary_apk,
                    &shrunk_apk,
                ])),
                TaskAction::Command(
                    Cmd::new("aapt2")
                        .args(["optimize", "--collapse-resource-names"])
                        .args(["--deduplicate-entry-values", "--shorten-resource-paths"])
                        .args(["-o", &optimized_apk, &binary_apk]),
                ),
            ]),
            vec![shrunk_apk],
            vec![optimized_apk],
        );
    }
    // Compile classes.dex with d8 task
    else {
        let d8_command = Cmd::new("d8")
            .args(["--debug", "--min-api"])
            .arg(vars.android_metadata.min_sdk_version.to_string())
            .args(["--lib", &vars.platform_jar])
            .args(["--output", &dex_zip_path(bobje)])
            // Don't list the invalid debug info in the classes of dependencies
            .args(["--map-diagnostics", "info", "none"])
            .arg(format!("@{classes_list}"));
        executor.add_task(
            TaskAction::Multiple(vec![list_classes, TaskAction::Command(d8_command)]),
            inputs,
            vec![dex_zip_path(bobje), services],
        );
    }
}

/// The packages of the sources as directories
fn package_dirs(bobje: &Bobje) -> Vec<String> {
    find_modules(bobje)
        .iter()
        .map(|module| module.name.replace('.', "/"))
        .collect()
}

/// The ZIP archive with the services of the dependencies
fn services_path(bobje: &Bobje) -> String {
    format!("{}/services.jar", bobje.out_dir())
}

/// The ZIP archive with all DEX files, so a change in any of them updates the APK
fn dex_zip_path(bobje: &Bobje) -> String {
    format!("{}/dex.zip", bobje.out_dir())
}

/// The APK with all resources that aapt2 links, releases have them in the proto format
fn linked_apk_path(bobje: &Bobje) -> String {
    let suffix = if bobje.profile == Profile::Release {
        "proto"
    } else {
        "unaligned"
    };
    format!("{}/{}-{suffix}.apk", bobje.out_dir(), bobje.name)
}

/// The R8 rules that aapt2 writes for the classes the manifest and layouts of a release name
fn aapt_rules_path(bobje: &Bobje) -> String {
    format!("{}/aapt-rules.pro", bobje.out_dir())
}

/// The APK with the used resources of a release in the proto format
fn shrunk_apk_path(bobje: &Bobje) -> String {
    format!("{}/{}-shrunk.apk", bobje.out_dir(), bobje.name)
}

/// The mapping of the shortened names of a release
fn mapping_path(bobje: &Bobje) -> String {
    format!("{}/mapping.txt", bobje.out_dir())
}

/// The APK with only the used resources of a release
fn optimized_apk_path(bobje: &Bobje) -> String {
    format!("{}/{}-optimized.apk", bobje.out_dir(), bobje.name)
}

// MARK: Android AAR
fn aar_path(bobje: &Bobje) -> String {
    format!(
        "{}/{}-{}.aar",
        bobje.shared_out_dir(),
        bobje.name,
        bobje.version
    )
}

/// Packs a library in an AAR
pub(crate) fn generate_aar_tasks(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    let vars = AndroidVars::new(bobje);

    let classes_dir = format!("{}/classes", bobje.out_dir());
    fs::create_dir_all(&classes_dir).expect("Failed to create classes directory");
    let classes_jar = format!("{}/classes.jar", bobje.out_dir());
    let packages = package_dirs(bobje);
    let inputs = packages
        .iter()
        .map(|package| format!("{classes_dir}/{package}"))
        .collect();
    executor.add_task(
        TaskAction::ClassesJar(classes_dir, packages, classes_jar.clone()),
        inputs,
        vec![classes_jar.clone()],
    );

    let manifest = format!("{}/AndroidManifest.xml", bobje.manifest_dir);
    let mut inputs = vec![manifest.clone(), classes_jar.clone(), r_txt_path(bobje)];
    let mut entries = vec![
        (manifest, "AndroidManifest.xml".to_string()),
        (classes_jar, "classes.jar".to_string()),
        (r_txt_path(bobje), "R.txt".to_string()),
    ];
    for (dir, name) in [
        (res_dir(bobje, &vars), "res/"),
        (assets_dir(bobje, &vars), "assets/"),
    ] {
        if Path::new(&dir).exists() {
            inputs.extend(index_files(&dir));
            entries.push((dir, name.to_string()));
        }
    }
    let native_libraries = native_library_entries(&bobje.own_native_libraries(), "jni");
    inputs.extend(native_libraries.iter().map(|(path, _)| path.clone()));
    entries.extend(native_libraries);
    let aar = aar_path(bobje);
    executor.add_task(TaskAction::Zip(entries, aar.clone()), inputs, vec![aar]);
}

/// Unpacks the AAR of a library for the packages that depend on it
pub(crate) fn generate_aar_unpack_task(bobje: &Bobje, executor: &mut ExecutorBuilder) -> Aar {
    let vars = AndroidVars::new(bobje);
    let source = aar_path(bobje);
    let dir = format!(
        "{}/aars/{}-{}",
        bobje.shared_out_dir(),
        bobje.name,
        bobje.version
    );
    executor.add_task(
        TaskAction::Unzip(source.clone(), dir.clone()),
        vec![source],
        vec![
            format!("{dir}/AndroidManifest.xml"),
            format!("{dir}/classes.jar"),
        ],
    );
    Aar {
        has_res: Path::new(&res_dir(bobje, &vars)).exists(),
        has_assets: Path::new(&assets_dir(bobje, &vars)).exists(),
        dir,
        package: vars.id,
        min_sdk_version: vars.android_metadata.min_sdk_version,
        // Not the copies in the AAR, so an app can also use the same library itself
        native_libraries: bobje.own_native_libraries(),
    }
}

// MARK: Android APK
pub(crate) fn generate_android_final_apk_tasks(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    let vars = AndroidVars::new(bobje);

    // Add the DEX files and services to the APK, R8 already writes the services that are used with
    // the DEX files
    let mut archives = vec![dex_zip_path(bobje)];
    if bobje.profile != Profile::Release {
        archives.push(services_path(bobje));
    }
    let unaligned_apk = if bobje.profile == Profile::Release {
        optimized_apk_path(bobje)
    } else {
        linked_apk_path(bobje)
    };
    let apk_with_classes = format!("{}/{}-with-classes.apk", bobje.out_dir(), bobje.name);
    let mut native_libraries = native_library_entries(&bobje.all_native_libraries(), "lib");
    // Libraries from Maven can still have symbols that only a debugger uses. An app without native
    // code of its own doesn't need the NDK, so then they are kept.
    if bobje.profile == Profile::Release
        && let Ok(ndk_bin) = Sdk::find().and_then(|sdk| sdk.ndk_bin())
    {
        let strip = ndk_bin.join("llvm-strip").display().to_string();
        for (path, name) in &mut native_libraries {
            let stripped = format!("{}/stripped/{name}", bobje.out_dir());
            executor.add_task_cmd(
                Cmd::new(&strip).args(["--strip-unneeded", path, "-o", &stripped]),
                vec![path.clone()],
                vec![stripped.clone()],
            );
            *path = stripped;
        }
    }
    if bobje.aab {
        generate_aab_tasks(bobje, executor, &vars.android_metadata, &native_libraries);
    }
    let mut inputs = vec![unaligned_apk.clone()];
    inputs.extend(archives.iter().cloned());
    inputs.extend(native_libraries.iter().map(|(path, _)| path.clone()));
    executor.add_task(
        TaskAction::AddToApk {
            source: unaligned_apk,
            archives,
            files: native_libraries,
            destination: apk_with_classes.clone(),
        },
        inputs,
        vec![apk_with_classes.clone()],
    );

    // zipalign, with the slower but smaller Zopfli compression for releases
    let unsigned_apk = format!("{}/{}-unsigned.apk", bobje.out_dir(), bobje.name);
    executor.add_task_cmd(
        zipalign_command(
            &apk_with_classes,
            &unsigned_apk,
            bobje.profile == Profile::Release,
        ),
        vec![apk_with_classes.clone()],
        vec![unsigned_apk.clone()],
    );
    let signed_apk = signed_apk_path(bobje);
    executor.add_task_cmd(
        sign_command(&unsigned_apk, &signed_apk, &vars.android_metadata),
        signing_inputs(&unsigned_apk, &vars.android_metadata),
        vec![signed_apk],
    );
}

// MARK: Android App Bundle
/// Packs a release in an App Bundle for Google Play, which builds the APKs for each device from it
fn generate_aab_tasks(
    bobje: &Bobje,
    executor: &mut ExecutorBuilder,
    android: &AndroidMetadata,
    native_libraries: &[(String, String)],
) {
    let module = format!("{}/{}-base.zip", bobje.out_dir(), bobje.name);
    let archives = vec![shrunk_apk_path(bobje), dex_zip_path(bobje)];
    let mut inputs = archives.clone();
    inputs.extend(native_libraries.iter().map(|(path, _)| path.clone()));
    executor.add_task(
        TaskAction::BundleModule {
            archives,
            files: native_libraries.to_vec(),
            destination: module.clone(),
        },
        inputs,
        vec![module.clone()],
    );

    // Google Play reads the stack traces of crashes again with the mapping
    let bundletool = maven::resolve(&[Coordinate::parse(BUNDLETOOL).expect("valid coordinate")])
        .into_iter()
        .filter_map(|artifact| artifact.jar)
        .collect::<Vec<_>>()
        .join(CLASSPATH_SEPARATOR);
    let unsigned_aab = format!("{}/{}-unsigned.aab", bobje.out_dir(), bobje.name);
    executor.add_task_cmd(
        Cmd::new(jdk_bin("java"))
            // Its protobuf uses sun.misc.Unsafe, JDK 24 and newer warn about that
            .args(
                (jdk().major_version() >= Some(23))
                    .then_some("--sun-misc-unsafe-memory-access=allow"),
            )
            .args(["-cp", &bundletool])
            .args([
                "com.android.tools.build.bundletool.BundleToolMain",
                "build-bundle",
            ])
            .arg(format!("--modules={module}"))
            .arg(format!(
                "--metadata-file=com.android.tools.build.obfuscation/proguard.map:{}",
                mapping_path(bobje)
            ))
            .args(["--overwrite", &format!("--output={unsigned_aab}")]),
        vec![module, mapping_path(bobje)],
        vec![unsigned_aab.clone()],
    );

    // An App Bundle only has the v1 signature, Google Play signs the APKs itself
    let aab = format!("{}/{}-{}.aab", bobje.out_dir(), bobje.name, bobje.version);
    executor.add_task_cmd(
        signer_command(android)
            .args([
                "--v1-signing-enabled",
                "true",
                "--v2-signing-enabled",
                "false",
            ])
            .args([
                "--v3-signing-enabled",
                "false",
                "--v4-signing-enabled",
                "false",
            ])
            .args(["--in", &unsigned_aab, "--out", &aab]),
        signing_inputs(&unsigned_aab, android),
        vec![aab],
    );
}

fn signed_apk_path(bobje: &Bobje) -> String {
    format!("{}/{}-{}.apk", bobje.out_dir(), bobje.name, bobje.version)
}

/// Aligns the files in an APK, native libraries for devices with 16 KB pages
pub(crate) fn zipalign_command(source: &str, destination: &str, small: bool) -> Cmd {
    Cmd::new("zipalign")
        .arg("-f")
        // The slower but smaller Zopfli compression
        .args(small.then_some("-z"))
        .args(["-P", "16", "4", source, destination])
}

/// Signs an APK with the keystore of the package, or else with the debug keystore
pub(crate) fn sign_command(source: &str, destination: &str, android: &AndroidMetadata) -> Cmd {
    // Android 7 and later don't need the v1 signature with its META-INF files
    signer_command(android)
        .arg("--v1-signing-enabled")
        .arg((android.min_sdk_version < 24).to_string())
        .args([
            "--v4-signing-enabled",
            "false",
            "--in",
            source,
            "--out",
            destination,
        ])
}

/// The unsigned file and the keystore of the package, so another key signs it again
fn signing_inputs(unsigned: &str, android: &AndroidMetadata) -> Vec<String> {
    let mut inputs = vec![unsigned.to_string()];
    if Path::new(&android.keystore_file).exists() {
        inputs.push(android.keystore_file.clone());
    }
    inputs
}

/// An apksigner command with the keystore of the package, or else with the debug keystore
fn signer_command(android: &AndroidMetadata) -> Cmd {
    let (keystore, key_alias, keystore_password, key_password) =
        if Path::new(&android.keystore_file).exists() {
            (
                android.keystore_file.clone(),
                android.key_alias.as_str(),
                android.keystore_password.as_str(),
                android.key_password.as_str(),
            )
        } else {
            (debug_keystore(), "androiddebugkey", "android", "android")
        };
    let mut command = Cmd::new("apksigner")
        // Lets its Conscrypt load a native library without warnings of JDK 24 and newer
        .arg("-J-enable-native-access=ALL-UNNAMED")
        .args(["sign", "--min-sdk-version"])
        .arg(android.min_sdk_version.to_string())
        .args(["--ks", &keystore]);
    if !key_alias.is_empty() {
        command = command.args(["--ks-key-alias", key_alias]);
    }
    command
        .args(["--ks-pass", "env:BOB_KEYSTORE_PASSWORD"])
        .args(["--key-pass", "env:BOB_KEY_PASSWORD"])
        .env("BOB_KEYSTORE_PASSWORD", keystore_password)
        .env("BOB_KEY_PASSWORD", key_password)
}

// The debug keystore that all Android tools share, created like Android Studio does when missing
fn debug_keystore() -> String {
    let keystore = env::home_dir()
        .expect("Can't find home dir")
        .join(".android/debug.keystore");
    let path = keystore.display().to_string();
    fs::create_dir_all(keystore.parent().expect("keystore has a parent"))
        .expect("Can't create .android dir");
    // Concurrent builds must not create it at the same time or use a half written one
    let _lock = artifacts::lock(keystore.with_extension("keystore.lock"))
        .expect("Can't lock debug keystore");
    if !keystore.exists() {
        Cmd::new(jdk_bin("keytool"))
            .args(["-genkeypair", "-keystore", &path, "-storepass", "android"])
            .args(["-alias", "androiddebugkey", "-keypass", "android"])
            .args(["-dname", "CN=Android Debug,O=Android,C=US"])
            .args(["-keyalg", "RSA", "-keysize", "2048", "-validity", "10000"])
            .run();
    }
    path
}

// MARK: Run
pub(crate) fn run_android_apk(bobje: &Bobje) -> ! {
    let vars = AndroidVars::new(bobje);
    install_and_run(
        &signed_apk_path(bobje),
        &vars.id,
        &vars.android_metadata.main_activity,
    )
}

/// Installs and starts an app on the connected device and follows its logs
pub(crate) fn install_and_run(apk: &str, id: &str, activity: &str) -> ! {
    let fail = |message: &str, output: &Output| -> ! {
        eprintln!("{message}:\n{}", String::from_utf8_lossy(&output.stderr));
        exit(1);
    };
    let mut output = adb(&["install", "-r", apk]);
    // An app that is signed with a different key must be uninstalled first
    if String::from_utf8_lossy(&output.stderr).contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE") {
        adb(&["uninstall", id]);
        output = adb(&["install", "-r", apk]);
    }
    if !output.status.success() {
        fail("Can't install the app", &output);
    }

    let component = format!("{id}/{activity}");
    let output = adb(&["shell", "am", "start", "-S", "-W", "-n", &component]);
    if !output.status.success() {
        fail("Can't start the app", &output);
    }
    let pid = (0..50)
        .find_map(|_| {
            let output = adb(&["shell", "pidof", id]);
            let pid = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if pid.is_empty() {
                sleep(Duration::from_millis(100));
            }
            (!pid.is_empty()).then_some(pid)
        })
        .unwrap_or_else(|| {
            eprintln!("The app exited right after starting");
            exit(1);
        });
    let status = Command::new(build_utils::android::adb())
        .args(["logcat", &format!("--pid={pid}")])
        .status()
        .expect("Failed to execute adb logcat");
    exit(status.code().unwrap_or(1))
}

pub(crate) fn adb(args: &[&str]) -> Output {
    Command::new(build_utils::android::adb())
        .args(args)
        .output()
        .unwrap_or_else(|error| {
            eprintln!("Can't run adb: {error}");
            exit(1);
        })
}

// MARK: Utils
/// A version code that increases with a `major.minor.patch` version, without its pre-release and
/// build metadata
pub(crate) fn version_code(version: &str) -> u32 {
    let release = version.split(['-', '+']).next().unwrap_or(version);
    let mut parts = release.split('.').map(|part| {
        part.parse::<u32>().unwrap_or_else(|_| {
            eprintln!("Version {version} must be major.minor.patch");
            exit(1);
        })
    });
    let mut part = || parts.next().unwrap_or(0).min(999);
    part() * 1_000_000 + part() * 1_000 + part()
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_compiled_resources_like_aapt2_in_any_directory() {
        let directory = tempfile::tempdir().expect("create test directory");
        let res_dir = directory.path().join("values/res");
        fs::create_dir_all(res_dir.join("layout")).expect("create layout directory");
        fs::create_dir_all(res_dir.join("values-night")).expect("create values directory");
        fs::write(res_dir.join("layout/main.xml"), []).expect("create layout");
        fs::write(res_dir.join("values-night/colors.xml"), []).expect("create values");
        let res_dir = res_dir.to_str().expect("resource directory path");

        let mut compiled_res_files = compiled_res_files(res_dir, "out/values")
            .into_iter()
            .map(|(_, compiled_res_file)| compiled_res_file)
            .collect::<Vec<_>>();
        compiled_res_files.sort();
        assert_eq!(
            compiled_res_files,
            [
                "out/values/layout_main.xml.flat",
                "out/values/values-night_colors.arsc.flat"
            ]
        );
    }
}
