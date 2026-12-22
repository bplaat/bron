/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::path::Path;
use std::process::{Command, exit};

use crate::bundle::support::{copy_file, fail, remove_path_if_exists};
use crate::bundle::{App, Binary};
use crate::command::Cmd;
use crate::executor::ExecutorBuilder;
use crate::manifest::Entitlements;
use crate::utils::index_files;

/// Signs a bundle without a certificate
pub(crate) const AD_HOC: &str = "-";

pub(crate) fn codesign(bundle: &str, identity: &str, entitlements: Option<&str>, runtime: bool) {
    let status = Command::new("codesign")
        .args(["--force", "--sign", identity])
        .args(runtime.then_some(["--options", "runtime"]).iter().flatten())
        .args(
            entitlements
                .map(|path| ["--entitlements", path])
                .iter()
                .flatten(),
        )
        .arg(bundle)
        .status()
        .expect("Failed to run codesign");
    if !status.success() {
        eprintln!("Can't sign {bundle}");
        exit(1);
    }
}

/// The path of the entitlements file, which is generated in the directory when they are a table
pub(crate) fn entitlements_path(
    manifest_dir: &str,
    entitlements: Option<&Entitlements>,
    dir: &str,
    name: &str,
) -> Option<String> {
    Some(match entitlements? {
        Entitlements::File(path) => format!("{manifest_dir}/{path}"),
        Entitlements::Table(table) => {
            let path = format!("{dir}/{name}.entitlements");
            plist::Value::from(plist::Dictionary::from_iter(table.clone()))
                .to_file_binary(&path)
                .unwrap_or_else(|error| fail(&format!("Can't write {path}: {error}")));
            // codesign can only read XML
            Cmd::new("plutil").args(["-convert", "xml1", &path]).run();
            path
        }
    })
}

pub(crate) fn bundle_info(
    name: &str,
    identifier: &str,
    version: &str,
    package_type: &str,
) -> plist::Dictionary {
    let mut info = plist::Dictionary::new();
    for (key, value) in [
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundlePackageType", package_type),
        ("CFBundleName", name),
        ("CFBundleDisplayName", name),
        ("CFBundleIdentifier", identifier),
        ("CFBundleVersion", version),
        ("CFBundleShortVersionString", version),
        ("CFBundleExecutable", name),
    ] {
        info.insert(key.into(), value.into());
    }
    info
}

/// Merge the shared and then the platform specific custom Info.plist files into the info
pub(crate) fn merge_custom_info(
    info: &mut plist::Dictionary,
    path: &str,
    shared_info_plist: Option<&str>,
    platform_info_plist: Option<&str>,
) {
    let shared = shared_info_plist.unwrap_or("Info.plist");
    for name in std::iter::once(shared).chain(platform_info_plist) {
        let custom_info = format!("{path}/{name}");
        if !Path::new(&custom_info).exists() {
            continue;
        }
        let plist::Value::Dictionary(custom) = plist::Value::from_file(&custom_info)
            .unwrap_or_else(|error| {
                eprintln!("Invalid Info.plist file {custom_info}: {error}");
                exit(1);
            })
        else {
            eprintln!("Invalid Info.plist file {custom_info}: root value must be a dictionary");
            exit(1);
        };
        info.extend(custom);
    }
}

/// Combines the programs of all architectures, with the dynamic libraries that they need, in a
/// directory of the app
pub(crate) fn copy_binaries(binaries: &[Binary], name: &str, destination: &str, identity: &str) {
    fs::create_dir_all(destination).expect("Can't create the directory for the executable");
    let combine = |files: Vec<&String>, output: String| match files[..] {
        [file] => copy_file(file, &output),
        _ => Cmd::new("lipo")
            .arg("-create")
            .args(files)
            .args(["-output", &output])
            .run(),
    };
    for (index, library) in binaries[0].libraries.iter().enumerate() {
        let name = library.rsplit('/').next().expect("library has a name");
        let output = format!("{destination}/{name}");
        combine(
            binaries
                .iter()
                .map(|binary| &binary.libraries[index])
                .collect(),
            output.clone(),
        );
        codesign(&output, identity, None, false);
    }
    combine(
        binaries.iter().map(|binary| &binary.path).collect(),
        format!("{destination}/{name}"),
    );
}

/// Adds the task that compiles an Icon Composer icon to an `Assets.car` and other files
pub(crate) fn add_icon_task(
    executor: &mut ExecutorBuilder,
    icon: &str,
    output_dir: &str,
    platform: &str,
    target_devices: &[&str],
    minimum_os: &str,
) {
    // actool resolves paths relative to the icon
    let absolute = |path: &str| {
        std::path::absolute(path)
            .expect("Can't get the current directory")
            .display()
            .to_string()
    };
    let mut command = Cmd::new("actool")
        .args([&absolute(icon), "--compile", &absolute(output_dir)])
        .args(["--platform", platform])
        .args(["--minimum-deployment-target", minimum_os]);
    for device in target_devices {
        command = command.args(["--target-device", device]);
    }
    let partial_plist = format!("{output_dir}/{PARTIAL_PLIST}");
    executor.add_task_cmd(
        command
            .args(["--app-icon", icon_name(icon), "--include-all-app-icons"])
            .args(["--output-partial-info-plist", &absolute(&partial_plist)])
            .quiet(),
        index_files(icon),
        vec![format!("{output_dir}/Assets.car"), partial_plist],
    );
}

/// Adds the tasks that compile the Metal shaders of the app to one library
pub(crate) fn add_metal_tasks(
    app: &App,
    executor: &mut ExecutorBuilder,
    output_dir: &str,
    sdk: &str,
    minimum_os: &str,
) {
    let library = format!("{output_dir}/{METAL_LIBRARY}");
    let sources = index_files(&app.path("src/"));
    let is_shader = |path: &&String| path.ends_with(".metal");
    let headers = sources.iter().filter(|path| path.ends_with(".h"));
    let headers = headers.cloned().collect::<Vec<_>>();
    let version_flag = if sdk == "macosx" {
        "-mmacosx-version-min"
    } else {
        "-mios-simulator-version-min"
    };
    let mut objects = Vec::new();
    for (index, source) in sources.iter().filter(is_shader).enumerate() {
        let object = format!("{output_dir}/{index}.air");
        executor.add_task_cmd(
            Cmd::new("xcrun")
                .args(["-sdk", sdk, "metal"])
                .arg(format!("{version_flag}={minimum_os}"))
                .args(["-c", source, "-o", &object]),
            [vec![source.clone()], headers.clone()].concat(),
            vec![object.clone()],
        );
        objects.push(object);
    }
    if objects.is_empty() {
        remove_path_if_exists(&library);
        return;
    }
    executor.add_task_cmd(
        Cmd::new("xcrun")
            .args(["-sdk", sdk, "metallib"])
            .args(&objects)
            .args(["-o", &library]),
        objects,
        vec![library],
    );
}

/// Copies the Metal shaders of the app, when it has them
pub(crate) fn copy_metal_library(output_dir: &str, destination: &str) {
    let library = format!("{output_dir}/{METAL_LIBRARY}");
    if Path::new(&library).exists() {
        copy_file(&library, &format!("{destination}/{METAL_LIBRARY}"));
    }
}

/// The library that `newDefaultLibrary` loads
const METAL_LIBRARY: &str = "default.metallib";

/// The keys that actool wants in the Info.plist
pub(crate) const PARTIAL_PLIST: &str = "partial.plist";

/// The name of an icon file without its extension
pub(crate) fn icon_name(icon: &str) -> &str {
    Path::new(icon)
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_else(|| fail(&format!("Invalid icon name: {icon}")))
}
