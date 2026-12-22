/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::path::Path;

use build_utils::android::{MIN_SDK, Sdk};

use self::manifest::{ManifestInfo, is_valid_identifier, normalize_identifier};
use crate::args::Profile;
use crate::bundle::App;
use crate::bundle::support::fail;
use crate::target::Target;
use crate::tasks::android::{adb, android_abis, install_and_run, setup_environment};

mod apk;
mod manifest;

/// The framework activity that loads the library of the app
const ACTIVITY: &str = "android.app.NativeActivity";

/// The ABIs of the app, a debug run only needs the one of the device
pub(crate) fn targets(app: &App) -> Vec<Option<Target>> {
    let abis = android_abis(
        app.bundle
            .android
            .clone()
            .unwrap_or_default()
            .min_sdk_version,
    );
    let device_abi = (app.args.is_run() && app.args.profile == Profile::Debug)
        .then(|| device_abi(&abis.each_ref().map(|(abi, _)| *abi)));
    abis.into_iter()
        .filter(|(abi, _)| device_abi.is_none_or(|device_abi| device_abi == *abi))
        .map(|(_, target)| Some(target))
        .collect()
}

/// Creates a signed APK without Java code
pub(crate) fn bundle(app: &App) {
    let bundle = &app.bundle;
    let android = bundle.android.clone().unwrap_or_default();
    let identifier = normalize_identifier(&bundle.identifier);
    if !is_valid_identifier(&identifier) {
        fail(&format!(
            "Invalid bundle identifier {identifier} for Android: every segment must start with a \
             letter and only contain letters, digits, and underscores"
        ));
    }
    if u32::from(android.min_sdk_version) < MIN_SDK {
        fail(&format!(
            "min_sdk_version {} is too low, native apps need at least {MIN_SDK}",
            android.min_sdk_version
        ));
    }
    let sdk = Sdk::find_for_api(u32::from(android.target_sdk_version))
        .unwrap_or_else(|error| fail(&error));
    setup_environment(&sdk, None);

    let mut libraries = Vec::new();
    for binary in &app.binaries {
        let target = binary.target.as_ref().expect("Android has targets");
        let (abi, _) = android_abis(android.min_sdk_version)
            .into_iter()
            .find(|(_, other)| other == target)
            .expect("target has an ABI");
        for path in std::iter::once(&binary.path).chain(&binary.libraries) {
            let name = path.rsplit('/').next().expect("library has a name");
            libraries.push((path.clone(), format!("lib/{abi}/{name}")));
        }
    }
    let dir = format!("{}/android", app.dir);
    fs::create_dir_all(&dir).expect("Can't create the Android build directory");
    let path = |path: &Option<String>| path.as_ref().map(|path| app.path(path));
    let res_dir = path(&android.resources_dir);
    let extension = path(&android.manifest);
    manifest::write(
        &ManifestInfo {
            identifier: &identifier,
            version: app.version,
            label: &bundle.name,
            lib_name: app.package,
            min_sdk: android.min_sdk_version,
            target_sdk: android.target_sdk_version,
            has_icon: res_dir
                .as_ref()
                .is_some_and(|dir| apk::has_launcher_icon(Path::new(dir))),
        },
        extension.as_deref(),
        &Path::new(&dir).join("AndroidManifest.xml"),
    );

    let apk = format!("{}/{}.apk", app.dir, bundle.name);
    apk::package(
        app,
        &dir,
        res_dir.as_deref(),
        &sdk,
        &android,
        &libraries,
        &apk,
    );
    println!("Created {apk}");
    if app.args.is_run() {
        install_and_run(&apk, &identifier, ACTIVITY);
    }
}

/// The most preferred ABI of the connected device or emulator that the app supports
fn device_abi(abis: &[&'static str]) -> &'static str {
    let output = adb(&["shell", "getprop", "ro.product.cpu.abilist"]);
    if !output.status.success() {
        fail(&format!(
            "No connected Android device or emulator:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let abilist = String::from_utf8_lossy(&output.stdout);
    let abilist = abilist.trim();
    abilist
        .split(',')
        .find_map(|name| abis.iter().find(|abi| **abi == name))
        .unwrap_or_else(|| fail(&format!("The device ABIs {abilist} are not supported")))
}
