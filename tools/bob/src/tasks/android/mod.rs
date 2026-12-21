/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::path::{Path, PathBuf};
use std::process::{Command, exit};
use std::{env, fs};

use build_utils::android::{Jdk, Sdk, java_major_version};

use crate::executor::{ExecutorBuilder, TaskAction};
use crate::manifest::AndroidMetadata;
use crate::tasks::jvm::{external_jar_outputs, find_modules, get_class_name, jdk_bin};
use crate::utils::{index_files, write_file_when_different};
use crate::version::Version;
use crate::{Bobje, Profile};

pub(crate) mod manifest_merge;

// MARK: Android vars
struct AndroidVars {
    id: String,
    android_metadata: AndroidMetadata,
    platform_jar: String,
}

impl AndroidVars {
    #[allow(unsafe_code)]
    fn new(bobje: &Bobje) -> Self {
        let id = bobje.manifest.package.id.as_ref().unwrap_or_else(|| {
            eprintln!("Manifest package id is required");
            exit(1);
        });
        let android_metadata = bobje
            .manifest
            .package
            .metadata
            .android
            .clone()
            .unwrap_or_default();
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

        if let Some(java_home) = find_android_java_home() {
            // SAFETY: This runs during single-threaded setup, so there are no concurrent environment reads or writes anywhere in the process.
            unsafe { env::set_var("JAVA_HOME", java_home) };
        }

        // Extend current path
        let mut path =
            env::split_paths(&env::var("PATH").expect("Can't read $PATH")).collect::<Vec<_>>();
        path.insert(0, command_line_tools);
        path.insert(1, sdk.build_tools);
        path.insert(2, sdk.home.join("platform-tools"));
        let new_path_str = env::join_paths(&path).expect("Can't join paths");
        // SAFETY: This runs during single-threaded setup, so there are no concurrent environment reads or writes anywhere in the process.
        unsafe { env::set_var("PATH", new_path_str) };

        Self {
            id: id.clone(),
            android_metadata,
            platform_jar: sdk.platform_jar.display().to_string(),
        }
    }
}

fn find_android_java_home() -> Option<PathBuf> {
    let current_version = java_major_version(jdk_bin("java"));
    if current_version == Some(17) {
        return None;
    }
    match Jdk::find() {
        Ok(jdk) => Some(jdk.home().to_path_buf()),
        Err(error) => {
            if current_version != Some(21) {
                eprintln!("Warning: {error}, Android build may fail");
            }
            None
        }
    }
}

pub(crate) fn detect_android(bobje: &Bobje) -> bool {
    Path::new(&format!("{}/AndroidManifest.xml", bobje.manifest_dir)).exists()
}

// MARK: Android resources
pub(crate) fn generate_android_res_tasks(bobje: &mut Bobje, executor: &mut ExecutorBuilder) {
    let vars = AndroidVars::new(bobje);

    // Compile resources task
    let res_dir = format!(
        "{}/{}",
        bobje.manifest_dir, vars.android_metadata.resources_dir
    );
    let compiled_res_dir = format!("{}/res/{}", bobje.out_dir(), vars.id.replace('.', "/"));
    let compiled_res_files = compiled_res_files(&res_dir, &compiled_res_dir);
    for (res_file, compiled_res_file) in &compiled_res_files {
        executor.add_task_cmd(
            format!(
                "aapt2 compile {}{res_file} -o {compiled_res_dir}",
                if bobje.profile != Profile::Release && res_file.contains(".png") {
                    "--no-crunch "
                } else {
                    ""
                }
            ),
            vec![res_file.clone()],
            vec![compiled_res_file.clone()],
        );
    }

    if bobje.r#type.is_binary() {
        generate_android_link_task(bobje, &vars, executor);
    } else if bobje.r#type.is_library() {
        // Libraries compile against R classes with placeholder ids, of their own resources and
        // those of their dependencies, the app link assigns the real ids for the APK
        if !compiled_res_files.is_empty() {
            let stub_dir = format!("{}/r-stub/{}", bobje.out_dir(), vars.id);
            let stub_classes_dir = format!("{stub_dir}/classes");
            let mut link_command = vec![
                "aapt2 link --static-lib --non-final-ids".to_string(),
                format!("-I {}", vars.platform_jar),
                format!("--manifest {}/AndroidManifest.xml", bobje.manifest_dir),
                format!("--java {stub_dir}/src"),
                format!("-o {stub_dir}/resources.apk"),
            ];
            let mut inputs = vec![format!("{}/AndroidManifest.xml", bobje.manifest_dir)];
            for (_, compiled_res_file) in compiled_res_files {
                link_command.push(compiled_res_file.clone());
                inputs.push(compiled_res_file);
            }
            executor.add_task(
                TaskAction::Multiple(vec![
                    TaskAction::Command(link_command.join(" ")),
                    TaskAction::Command(format!(
                        "{} -d {stub_classes_dir} {stub_dir}/src/{}/R.java",
                        jdk_bin("javac"),
                        vars.id.replace('.', "/")
                    )),
                ]),
                inputs,
                vec![stub_classes_dir.clone()],
            );
            bobje.generated_classpath.push(stub_classes_dir);
        }
        for dependency_bobje in bobje.dependencies.values() {
            for path in &dependency_bobje.generated_classpath {
                if !bobje.generated_classpath.contains(path) {
                    bobje.generated_classpath.push(path.clone());
                }
            }
        }
    }
}

/// Links the resources of an app and its libraries into the APK, with the app overlaying the
/// libraries and the libraries the AARs, and compiles the R classes of the libraries with the
/// final ids
fn generate_android_link_task(
    bobje: &mut Bobje,
    vars: &AndroidVars,
    executor: &mut ExecutorBuilder,
) {
    let dest = linked_apk_path(bobje);
    let src_gen_dir = format!("{}/src-gen", bobje.out_dir());
    let r_java_path = format!("{src_gen_dir}/{}/R.java", vars.id.replace('.', "/"));

    // Non-final ids keep the references to resources in the code, so R8 sees which ones are used
    let mut link_command = vec!["aapt2 link --auto-add-overlay --non-final-ids".to_string()];
    let mut link_inputs = Vec::new();
    let mut library_packages = Vec::new();
    let mut library_manifests = Vec::new();

    // The AARs, which all packages share
    let aars = bobje
        .dependencies
        .values()
        .filter_map(|dependency| dependency.aar.as_ref().map(|aar| (&dependency.name, aar)));
    for (name, aar) in aars {
        if aar.min_sdk_version > vars.android_metadata.min_sdk_version {
            eprintln!(
                "Dependency '{name}' needs a min_sdk_version of at least {}",
                aar.min_sdk_version
            );
            exit(1);
        }
        library_manifests.push(format!("{}/AndroidManifest.xml", aar.dir));
        let assets_dir = format!("{}/assets", aar.dir);
        if Path::new(&assets_dir).exists() {
            link_command.push(format!("-A {assets_dir}"));
        }
        let res_dir = format!("{}/res", aar.dir);
        if Path::new(&res_dir).exists() {
            let compiled_res =
                format!("{}/aar-res/{}.zip", bobje.out_dir(), name.replace(':', "-"));
            executor.add_task_cmd(
                format!(
                    "aapt2 compile {}--dir {res_dir} -o {compiled_res}",
                    if bobje.profile != Profile::Release {
                        "--no-crunch "
                    } else {
                        ""
                    }
                ),
                index_files(&res_dir),
                vec![compiled_res.clone()],
            );
            link_command.push(format!("-R {compiled_res}"));
            link_inputs.push(compiled_res);
            library_packages.push(aar.package.clone());
        }
    }

    // The library packages, then the app
    fn visit_bobje(
        bobje: &Bobje,
        link_command: &mut Vec<String>,
        link_inputs: &mut Vec<String>,
        library_packages: &mut Vec<String>,
        library_manifests: &mut Vec<String>,
    ) {
        let dependencies = bobje
            .dependencies
            .values()
            .filter(|dependency| dependency.r#type.is_library());
        for dependency_bobje in dependencies {
            visit_bobje(
                dependency_bobje,
                link_command,
                link_inputs,
                library_packages,
                library_manifests,
            );
        }
        if !detect_android(bobje) {
            return;
        }
        let android_metadata = bobje
            .manifest
            .package
            .metadata
            .android
            .clone()
            .unwrap_or_default();
        let manifest = format!("{}/AndroidManifest.xml", bobje.manifest_dir);
        if bobje.r#type.is_library() && !library_manifests.contains(&manifest) {
            library_manifests.push(manifest);
        }

        // Add assets
        let assets_dir = format!("{}/{}", bobje.manifest_dir, android_metadata.assets_dir);
        let assets_arg = format!("-A {assets_dir}");
        if fs::metadata(&assets_dir).is_ok() && !link_command.contains(&assets_arg) {
            link_inputs.extend(index_files(&assets_dir));
            link_command.push(assets_arg);
        }

        // Add the compiled files of the current resources as overlays, so resources of the app
        // replace those of its libraries and stale files of removed resources stay out
        let package_id = bobje.manifest.package.id.as_ref().expect("Should be some");
        let compiled_res_dir = format!("{}/res/{}", bobje.out_dir(), package_id.replace('.', "/"));
        let res_dir = format!("{}/{}", bobje.manifest_dir, android_metadata.resources_dir);
        let compiled_res_files = compiled_res_files(&res_dir, &compiled_res_dir);
        if bobje.r#type.is_library()
            && !compiled_res_files.is_empty()
            && !library_packages.contains(package_id)
        {
            library_packages.push(package_id.clone());
        }
        for (_, compiled_res_file) in compiled_res_files {
            let arg = format!("-R {compiled_res_file}");
            if !link_command.contains(&arg) {
                link_command.push(arg);
                link_inputs.push(compiled_res_file);
            }
        }
    }
    visit_bobje(
        bobje,
        &mut link_command,
        &mut link_inputs,
        &mut library_packages,
        &mut library_manifests,
    );

    // Merge the manifests of the libraries into the manifest of the app
    let app_manifest = format!("{}/AndroidManifest.xml", bobje.manifest_dir);
    let merged_manifest = format!("{}/AndroidManifest.xml", bobje.out_dir());
    let mut merge_inputs = vec![app_manifest.clone()];
    merge_inputs.extend(library_manifests.iter().cloned());
    executor.add_task(
        TaskAction::MergeManifest {
            app: app_manifest,
            libraries: library_manifests,
            application_id: vars.id.clone(),
            output: merged_manifest.clone(),
        },
        merge_inputs,
        vec![merged_manifest.clone()],
    );
    link_inputs.push(merged_manifest.clone());

    for package in &library_packages {
        link_command.push(format!("--extra-packages {package}"));
    }
    link_command.extend([
        format!("--manifest {merged_manifest}"),
        format!("--java {src_gen_dir}"),
        format!("--version-name {}", bobje.version),
        format!("--version-code {}", parse_version_to_code(&bobje.version)),
        format!(
            "--min-sdk-version {}",
            vars.android_metadata.min_sdk_version
        ),
        format!(
            "--target-sdk-version {}",
            vars.android_metadata.target_sdk_version
        ),
        format!("-I {}", vars.platform_jar),
        format!("-o {dest}"),
    ]);
    // R8 shrinks resources in the proto format
    link_command.push(
        if bobje.profile == Profile::Release {
            "--proto-format"
        } else {
            "--debug-mode"
        }
        .to_string(),
    );
    let mut actions = vec![TaskAction::Command(link_command.join(" "))];
    let mut link_outputs = vec![dest, r_java_path.clone()];

    // The R classes of the libraries with the final ids go in the APK, their placeholders that
    // the libraries compile against stay out
    if !library_packages.is_empty() {
        let classes_dir = format!("{}/classes", bobje.out_dir());
        let library_r_java_paths = library_packages
            .iter()
            .map(|package| format!("{src_gen_dir}/{}/R.java", package.replace('.', "/")))
            .collect::<Vec<_>>();
        actions.push(TaskAction::Command(format!(
            "{} -d {classes_dir} {}",
            jdk_bin("javac"),
            library_r_java_paths.join(" ")
        )));
        link_outputs.extend(library_r_java_paths.iter().map(|path| {
            format!(
                "{classes_dir}/{}.class",
                get_class_name(path).replace('.', "/")
            )
        }));
    }
    executor.add_task(TaskAction::Multiple(actions), link_inputs, link_outputs);
    bobje.source_files.push(r_java_path);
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
    let modules = find_modules(bobje);

    let mut inputs = modules
        .iter()
        .map(|module| format!("{}/{}", classes_dir, module.name.replace('.', "/")))
        .collect::<Vec<_>>();

    inputs.extend(external_jar_outputs(bobje));

    // Compile classes.dex with r8 task
    if bobje.profile == Profile::Release {
        // Write proguard config file, R8 keeps the classes that the manifest and used layouts
        // reference itself
        let mut proguard_config = include_str!("rules.pro").to_string();
        if let Some(android) = bobje.manifest.package.metadata.android.as_ref() {
            for keep in &android.proguard_keep {
                proguard_config.push_str(&format!("-keep {keep}\n"));
            }
        }
        let proguard_config_path = format!("{}/proguard.cfg", bobje.out_dir());
        write_file_when_different(&proguard_config_path, &proguard_config)
            .expect("Can't write proguard.cfg");

        // Add r8 task, which also removes the resources that the remaining code doesn't use
        let linked_apk = linked_apk_path(bobje);
        let shrunk_apk = format!("{}/{}-shrunk.apk", bobje.out_dir(), bobje.name);
        let mut r8_command = vec![
            "r8".to_string(),
            "--release".to_string(),
            "--dex".to_string(),
            format!("--min-api {}", vars.android_metadata.min_sdk_version),
            format!("--lib {}", vars.platform_jar),
            format!("--output {}", bobje.out_dir()),
            format!("--pg-conf {proguard_config_path}"),
            format!("--android-resources {linked_apk} {shrunk_apk}"),
            // The mapping to read stack traces, without it R8 keeps larger line tables in the DEX
            format!("--pg-map-output {}/mapping.txt", bobje.out_dir()),
            // Don't list the rules of dependencies that match nothing
            "--map-diagnostics info none".to_string(),
        ];
        // The R8 rules that the dependencies ship for their consumers
        for rules in external_jar_outputs(bobje) {
            r8_command.push(format!("--pg-conf {rules}"));
        }
        let aar_rules = bobje
            .dependencies
            .values()
            .filter_map(|dependency| dependency.aar.as_ref())
            .map(|aar| format!("{}/proguard.txt", aar.dir))
            .filter(|rules| Path::new(rules).exists());
        for rules in aar_rules {
            r8_command.push(format!("--pg-conf {rules}"));
        }
        r8_command.push(format!("$(find {classes_dir} -name '*.class')"));
        inputs.extend([linked_apk, proguard_config_path]);
        executor.add_task_cmd(
            r8_command.join(" "),
            inputs,
            vec![
                format!("{}/classes.dex", bobje.out_dir()),
                shrunk_apk.clone(),
            ],
        );

        // Convert the resources to the binary format without their names and long paths
        let binary_apk = format!("{}/{}-binary.apk", bobje.out_dir(), bobje.name);
        let optimized_apk = optimized_apk_path(bobje);
        executor.add_task(
            TaskAction::Multiple(vec![
                TaskAction::Command(format!("aapt2 convert -o {binary_apk} {shrunk_apk}")),
                TaskAction::Command(format!(
                    "aapt2 optimize --collapse-resource-names --deduplicate-entry-values \
                    --shorten-resource-paths -o {optimized_apk} {binary_apk}"
                )),
            ]),
            vec![shrunk_apk],
            vec![optimized_apk],
        );
    }
    // Compile classes.dex with d8 task
    else {
        let d8_command = [
            "d8".to_string(),
            "--debug".to_string(),
            format!("--min-api {}", vars.android_metadata.min_sdk_version),
            format!("--lib {}", vars.platform_jar),
            format!("--output {}", bobje.out_dir()),
            format!("$(find {classes_dir} -name '*.class')"),
        ];
        executor.add_task_cmd(
            d8_command.join(" "),
            inputs,
            vec![format!("{}/classes.dex", bobje.out_dir())],
        );
    }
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

/// The APK with only the used resources of a release
fn optimized_apk_path(bobje: &Bobje) -> String {
    format!("{}/{}-optimized.apk", bobje.out_dir(), bobje.name)
}

// MARK: Android APK
pub(crate) fn generate_android_final_apk_tasks(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    let vars = AndroidVars::new(bobje);

    // Copy dummy keystore if it doesn't exist
    let global_debug_key_store = env::home_dir()
        .expect("Can't find home dir")
        .join(".android")
        .join("debug.keystore");
    let keystore_configured = fs::metadata(&vars.android_metadata.keystore_file).is_ok();
    if !keystore_configured && fs::metadata(&global_debug_key_store).is_err() {
        fs::create_dir_all(
            global_debug_key_store
                .parent()
                .expect("Can't get parent dir"),
        )
        .expect("Can't create .android dir");

        let status = Command::new("keytool")
            .arg("-genkey")
            .arg("-v")
            .arg("-keystore")
            .arg(&global_debug_key_store)
            .arg("-storepass")
            .arg("android")
            .arg("-alias")
            .arg("androiddebugkey")
            .arg("-keypass")
            .arg("android")
            .arg("-dname")
            .arg("CN=Android Debug,O=Android,C=US")
            .arg("-keyalg")
            .arg("RSA")
            .arg("-keysize")
            .arg("4096")
            .arg("-validity")
            .arg("10000")
            .status()
            .expect("Failed to generate debug keystore");
        if !status.success() {
            exit(status.code().unwrap_or(1));
        }
    }

    // Add classes.dex to zip
    let unaligned_apk = if bobje.profile == Profile::Release {
        optimized_apk_path(bobje)
    } else {
        linked_apk_path(bobje)
    };
    let apk_with_classes = format!("{}/{}-with-classes.apk", bobje.out_dir(), bobje.name);
    executor.add_task(
        TaskAction::AddDex(
            unaligned_apk.clone(),
            format!("{}/classes.dex", bobje.out_dir()),
            apk_with_classes.clone(),
        ),
        vec![
            unaligned_apk.clone(),
            format!("{}/classes.dex", bobje.out_dir()),
        ],
        vec![apk_with_classes.clone()],
    );

    // zipalign, with the slower but smaller Zopfli compression for releases
    let unsigned_apk = format!("{}/{}-unsigned.apk", bobje.out_dir(), bobje.name);
    executor.add_task_cmd(
        format!(
            "zipalign -f {}-p 4 {apk_with_classes} {unsigned_apk}",
            if bobje.profile == Profile::Release {
                "-z "
            } else {
                ""
            }
        ),
        vec![apk_with_classes.clone()],
        vec![unsigned_apk.clone()],
    );

    // apksigner, Android 7 and later don't need the v1 signature with its META-INF files
    let signed_apk = format!("{}/{}-{}.apk", bobje.out_dir(), bobje.name, bobje.version);
    let mut apksigner_cmd = format!(
        "apksigner sign --min-sdk-version {} --v1-signing-enabled {} --v4-signing-enabled false --ks {} ",
        vars.android_metadata.min_sdk_version,
        vars.android_metadata.min_sdk_version < 24,
        if keystore_configured {
            vars.android_metadata.keystore_file.clone()
        } else {
            global_debug_key_store.display().to_string()
        }
    );
    if keystore_configured {
        if !vars.android_metadata.key_alias.is_empty() {
            apksigner_cmd.push_str(&format!(
                "--ks-key-alias {} ",
                vars.android_metadata.key_alias
            ));
        }
        apksigner_cmd.push_str(&format!(
            "--ks-pass pass:{} --key-pass pass:{} ",
            vars.android_metadata.keystore_password, vars.android_metadata.key_password
        ));
    } else {
        apksigner_cmd.push_str(
            "--ks-key-alias androiddebugkey --ks-pass pass:android --key-pass pass:android ",
        );
    }
    apksigner_cmd.push_str(&format!("--in {unsigned_apk} --out {signed_apk}"));
    executor.add_task_cmd(
        apksigner_cmd,
        vec![unsigned_apk.clone()],
        vec![signed_apk.clone()],
    );
}

pub(crate) fn run_android_apk(bobje: &Bobje) -> ! {
    let vars = AndroidVars::new(bobje);

    // Try to install the APK
    let output = Command::new("adb")
        .arg("install")
        .arg("-r")
        .arg(format!(
            "{}/{}-{}.apk",
            bobje.out_dir(),
            bobje.name,
            bobje.version
        ))
        .output()
        .expect("Failed to execute adb");

    // When app signature doesn't match, uninstall and try again
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE") {
            Command::new("adb")
                .arg("uninstall")
                .arg(&vars.id)
                .status()
                .expect("Failed to execute adb");

            let status = Command::new("adb")
                .arg("install")
                .arg("-r")
                .arg(format!(
                    "{}/{}-{}.apk",
                    bobje.out_dir(),
                    bobje.name,
                    bobje.version
                ))
                .status()
                .expect("Failed to execute adb");
            if !status.success() {
                exit(status.code().unwrap_or(1));
            }
        } else {
            exit(output.status.code().unwrap_or(1));
        }
    }

    // Clear logcat logs, before launching so startup logs and crashes are kept
    let status = Command::new("adb")
        .arg("logcat")
        .arg("-c")
        .status()
        .expect("Failed to execute adb logcat");
    if !status.success() {
        exit(status.code().unwrap_or(1));
    }

    // Launch the Main Activity
    let status = Command::new("adb")
        .arg("shell")
        .arg("am")
        .arg("start")
        .arg("-n")
        .arg(format!(
            "{}/{}",
            vars.id, vars.android_metadata.main_activity
        ))
        .status()
        .expect("Failed to execute adb");
    if !status.success() {
        exit(status.code().unwrap_or(1));
    }

    // Start logcat with app filter
    let status = Command::new("adb")
        .arg("logcat")
        .arg(format!("{}:* *:S", bobje.name))
        .status()
        .expect("Failed to execute adb logcat");
    exit(status.code().unwrap_or(1))
}

// MARK: Utils
fn parse_version_to_code(version: &str) -> u32 {
    let version = Version::parse(version).expect("Can't parse numeric version");
    (version.major as u32) * 1_000_000 + (version.minor as u32) * 1_000 + (version.patch as u32)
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
