/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::process::Command;

use copy_dir::copy_dir;
use serde::Deserialize;

use super::support::{
    AD_HOC, PARTIAL_PLIST, add_icon_task, add_metal_tasks, bundle_info, codesign, copy_binaries,
    copy_metal_library, entitlements_path, merge_custom_info,
};
use crate::bobje::Bobje;
use crate::bundle::support::{copy_file, fail, remove_path_if_exists};
use crate::bundle::{App, IOS_VERSION, assets};
use crate::executor::ExecutorBuilder;
use crate::utils::{canonicalize, index_files, short_hash};

/// Adds the builds of the icon and shaders
pub(crate) fn prepare(app: &App, executor: &mut ExecutorBuilder) {
    if let Some(icon) = &app.bundle.icon {
        add_icon_task(
            executor,
            &app.path(icon),
            &format!("{}/ios/icon", app.dir),
            "iphonesimulator",
            &["iphone", "ipad"],
            IOS_VERSION,
        );
    }
    add_metal_tasks(
        app,
        executor,
        &format!("{}/ios/metal", app.dir),
        "iphonesimulator",
        IOS_VERSION,
    );
}

/// The linker flag that adds the entitlements to the program, just like Xcode does. The simulator
/// doesn't start apps that have some of them in their ad-hoc signature.
pub(crate) fn entitlements_flag(bobje: &Bobje) -> Option<String> {
    let bundle = bobje.manifest.app_bundle();
    let dir = bobje.out_dir_with_target();
    fs::create_dir_all(&dir).expect("Can't create the output directory");
    let entitlements = bundle.ios.entitlements.as_ref();
    let source = entitlements_path(&bobje.manifest_dir, entitlements, &dir, &bobje.name)?;
    let contents =
        fs::read(&source).unwrap_or_else(|error| fail(&format!("Can't read {source}: {error}")));
    // Another name links the program again when the entitlements change
    let path = format!("{dir}/{}.entitlements", short_hash(&contents));
    fs::write(&path, contents).expect("Can't write the entitlements");
    let path = canonicalize(path).expect("Entitlements exist");
    Some(format!(
        "-Wl,-sectcreate,__TEXT,__entitlements,{}",
        path.display()
    ))
}

/// Creates an ad-hoc signed iOS app bundle for the simulator
pub(crate) fn bundle(app: &App) {
    let bundle = &app.bundle;
    let path = format!("{}/ios/{}.app", app.dir, bundle.name);
    remove_path_if_exists(&path);
    fs::create_dir_all(format!("{}/ios", app.dir)).expect("Can't create the bundle directory");
    // Custom platform resources go in the bundle root
    if let Some(resources_dir) = &bundle.resources_dir {
        copy_dir(app.path(resources_dir), &path).expect("Can't copy the resources directory");
    }
    copy_binaries(&app.binaries, &bundle.name, &path, AD_HOC);
    copy_metal_library(&format!("{}/ios/metal", app.dir), &path);
    assets::copy(format!("{path}/{}", bundle.name), format!("{path}/assets"));

    let mut info = bundle_info(&bundle.name, &bundle.identifier, app.version, "APPL");
    info.insert("MinimumOSVersion".into(), IOS_VERSION.into());
    info.insert(
        "CFBundleSupportedPlatforms".into(),
        plist::Value::Array(vec!["iPhoneSimulator".into()]),
    );
    // iPhone and iPad
    info.insert(
        "UIDeviceFamily".into(),
        plist::Value::Array(vec![1.into(), 2.into()]),
    );
    // Allow display frames above 60 Hz on ProMotion iPhones
    info.insert("CADisableMinimumFrameDurationOnPhone".into(), true.into());
    info.insert(
        "UILaunchScreen".into(),
        plist::Value::Dictionary(plist::Dictionary::new()),
    );
    let mut scene_manifest = plist::Dictionary::new();
    scene_manifest.insert("UIApplicationSupportsMultipleScenes".into(), false.into());
    info.insert(
        "UIApplicationSceneManifest".into(),
        plist::Value::Dictionary(scene_manifest),
    );
    info.insert(
        "UISupportedInterfaceOrientations".into(),
        interface_orientations(&[
            "UIInterfaceOrientationPortrait",
            "UIInterfaceOrientationLandscapeLeft",
            "UIInterfaceOrientationLandscapeRight",
        ]),
    );
    // iPad multitasking requires all orientations
    info.insert(
        "UISupportedInterfaceOrientations~ipad".into(),
        interface_orientations(&[
            "UIInterfaceOrientationPortrait",
            "UIInterfaceOrientationPortraitUpsideDown",
            "UIInterfaceOrientationLandscapeLeft",
            "UIInterfaceOrientationLandscapeRight",
        ]),
    );
    if let Some(copyright) = &bundle.copyright {
        info.insert("NSHumanReadableCopyright".into(), copyright.clone().into());
    }
    if bundle.icon.is_some() {
        let icon_dir = format!("{}/ios/icon", app.dir);
        for file in index_files(&icon_dir) {
            let name = icon_file_name(&file);
            if name == PARTIAL_PLIST {
                merge_custom_info(&mut info, &icon_dir, Some(PARTIAL_PLIST), None);
            } else {
                copy_file(&file, &format!("{path}/{name}"));
            }
        }
    }
    merge_custom_info(
        &mut info,
        &app.args.manifest_dir,
        bundle.info_plist.as_deref(),
        bundle.ios.info_plist.as_deref(),
    );
    let identifier = info
        .get("CFBundleIdentifier")
        .and_then(|value| match value {
            plist::Value::String(value) => Some(value.as_str()),
            _ => None,
        })
        .expect("Info.plist must contain CFBundleIdentifier")
        .to_string();
    plist::Value::Dictionary(info)
        .to_file_binary(format!("{path}/Info.plist"))
        .expect("Failed to write binary Info.plist");

    codesign(&path, AD_HOC, None, false);
    println!("Created {path}");
    if app.args.is_run() {
        let simulator = prepare_simulator(app.args.device.as_deref());
        run(Command::new("xcrun").args(["simctl", "install", &simulator, &path]));
        run(Command::new("xcrun").args([
            "simctl",
            "launch",
            "--terminate-running-process",
            "--console",
            &simulator,
            &identifier,
        ]));
    }
}

fn icon_file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn interface_orientations(orientations: &[&str]) -> plist::Value {
    plist::Value::Array(
        orientations
            .iter()
            .map(|&orientation| orientation.into())
            .collect(),
    )
}

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|error| panic!("Failed to run {command:?}: {error}"));
    assert!(status.success(), "{command:?} failed: {status}");
}

#[derive(Deserialize)]
struct Device {
    name: String,
    udid: String,
    state: String,
}

fn select_simulator(devices: &serde_json::Value, selected: Option<&str>) -> Device {
    let mut candidates: Vec<Device> = devices["devices"]
        .as_object()
        .expect("Invalid simulator list")
        .iter()
        .filter(|(runtime, _)| runtime.contains(".iOS-"))
        .flat_map(|(_, devices)| devices.as_array().into_iter().flatten())
        .map(|device| serde_json::from_value(device.clone()).expect("Invalid simulator device"))
        .filter(|device: &Device| {
            selected.is_none_or(|selected| device.udid == selected || device.name == selected)
        })
        .collect();
    candidates.sort_by(|a, b| {
        (a.state != "Booted", &a.name, &a.udid).cmp(&(b.state != "Booted", &b.name, &b.udid))
    });
    if selected.is_some_and(|selected| candidates.iter().all(|device| device.udid != selected)) {
        assert!(
            candidates.len() <= 1,
            "Simulator name is ambiguous; use --device with a UDID"
        );
    }
    candidates.into_iter().next().expect("No matching iOS simulator; install a runtime and create a device in Xcode, or select one with --device")
}

fn prepare_simulator(selected: Option<&str>) -> String {
    let output = Command::new("xcrun")
        .args(["simctl", "list", "devices", "available", "--json"])
        .output()
        .expect("Cannot run simctl; install Xcode and select it with xcode-select");
    assert!(
        output.status.success(),
        "Cannot list simulators: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let devices = serde_json::from_slice(&output.stdout).expect("Invalid simctl JSON");
    let device = select_simulator(&devices, selected);
    println!("Using simulator {} ({})", device.name, device.udid);
    run(Command::new("xcrun").args(["simctl", "bootstatus", &device.udid, "-b"]));
    let opened = Command::new("open")
        .args([
            "-a",
            "Simulator",
            "--args",
            "-CurrentDeviceUDID",
            &device.udid,
        ])
        .status();
    if !opened.is_ok_and(|status| status.success()) {
        eprintln!("Could not open Simulator.app; continuing on the booted simulator");
    }
    device.udid
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::select_simulator;

    #[test]
    fn selects_ios_and_prefers_booted_device() {
        let devices = serde_json::json!({"devices": {
            "com.apple.CoreSimulator.SimRuntime.tvOS-26-0": [{"name":"TV", "udid":"tv", "state":"Booted"}],
            "com.apple.CoreSimulator.SimRuntime.iOS-26-0": [
                {"name":"A", "udid":"a", "state":"Shutdown"},
                {"name":"B", "udid":"b", "state":"Booted"}
            ]
        }});
        assert_eq!(select_simulator(&devices, None).udid, "b");
        assert_eq!(select_simulator(&devices, Some("A")).udid, "a");
        assert_eq!(select_simulator(&devices, Some("b")).udid, "b");
    }
}
