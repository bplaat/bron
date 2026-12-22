/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::process::{Command, exit};

use copy_dir::copy_dir;

use super::support::{
    AD_HOC, add_icon_task, add_metal_tasks, bundle_info, codesign, copy_binaries,
    copy_metal_library, entitlements_path, icon_name, merge_custom_info,
};
use crate::bundle::support::{check_file_name, copy_file, remove_path_if_exists};
use crate::bundle::{App, Binary, assets};
use crate::command::Cmd;
use crate::executor::ExecutorBuilder;
use crate::manifest::AppexMetadata;
use crate::utils::index_files;

/// Adds the builds of the icons and app extensions, and returns the programs of the extensions
pub(crate) fn prepare(app: &App, executor: &mut ExecutorBuilder) -> Vec<Vec<Binary>> {
    let macos = &app.bundle.macos;
    if let Some(iconset) = &macos.iconset {
        let icns = format!("{}/icon/{}.icns", app.dir, icon_name(iconset));
        executor.add_task_cmd(
            Cmd::new("iconutil").args(["-c", "icns", &app.path(iconset), "-o", &icns]),
            index_files(&app.path(iconset)),
            vec![icns],
        );
    }
    if let Some(icon) = app.bundle.macos_icon() {
        add_icon_task(
            executor,
            &app.path(icon),
            &format!("{}/icon", app.dir),
            "macosx",
            &["mac"],
            macos.minimal_os_version(),
        );
    }
    add_metal_tasks(
        app,
        executor,
        &format!("{}/metal", app.dir),
        "macosx",
        macos.minimal_os_version(),
    );
    let build = |extension: &AppexMetadata| {
        check_file_name(&extension.name, "The app extension name");
        app.binaries
            .iter()
            .map(|binary| {
                let dir = app.path(&extension.package);
                Binary::build(app.args, &dir, binary.target.clone(), executor)
            })
            .collect()
    };
    macos.appex.iter().flatten().map(build).collect()
}

/// Creates a signed macOS app bundle
pub(crate) fn bundle(app: &App, extensions: &[Vec<Binary>]) {
    let bundle = &app.bundle;
    let macos = &bundle.macos;
    let path = format!("{}/{}.app", app.dir, bundle.name);
    let contents = format!("{path}/Contents");
    let resources = format!("{contents}/Resources");
    remove_path_if_exists(&path);
    fs::create_dir_all(&contents).expect("Can't create the bundle directory");

    let mut info = bundle_info(&bundle.name, &bundle.identifier, app.version, "APPL");
    info.insert(
        "LSMinimumSystemVersion".into(),
        macos.minimal_os_version().into(),
    );
    if let Some(copyright) = &bundle.copyright {
        info.insert("NSHumanReadableCopyright".into(), copyright.clone().into());
    }
    if let Some(resources_dir) = &bundle.resources_dir {
        copy_dir(app.path(resources_dir), &resources).expect("Can't copy the resources directory");
    }
    let mut add_icns = |source: String, name: &str| {
        copy_file(&source, &format!("{resources}/{name}.icns"));
        info.insert("CFBundleIconFile".into(), format!("{name}.icns").into());
    };
    if let Some(iconset) = &macos.iconset {
        let name = icon_name(iconset);
        add_icns(format!("{}/icon/{name}.icns", app.dir), name);
    }
    if let Some(icns) = &macos.icns {
        add_icns(app.path(icns), icon_name(icns));
    }
    if let Some(icon) = bundle.macos_icon() {
        let name = icon_name(icon);
        add_icns(format!("{}/icon/{name}.icns", app.dir), name);
        info.insert("CFBundleIconName".into(), name.into());
        copy_file(
            &format!("{}/icon/Assets.car", app.dir),
            &format!("{resources}/Assets.car"),
        );
    }
    copy_metal_library(&format!("{}/metal", app.dir), &resources);
    info.insert("NSHighResolutionCapable".into(), true.into());
    merge_custom_info(
        &mut info,
        &app.args.manifest_dir,
        bundle.info_plist.as_deref(),
        macos.info_plist.as_deref(),
    );
    write_info(info, &contents);
    let identity = macos.signing_identity.as_deref().unwrap_or(AD_HOC);
    copy_binaries(
        &app.binaries,
        &bundle.name,
        &format!("{contents}/MacOS"),
        identity,
    );
    assets::copy(format!("{contents}/MacOS/{}", bundle.name), &resources);

    // The hardened runtime only loads libraries of the same developer, which ad-hoc signatures lack
    let can_harden = |binaries: &[Binary]| identity != AD_HOC || binaries[0].libraries.is_empty();
    let dir = &app.args.manifest_dir;
    for (extension, binaries) in macos.appex.iter().flatten().zip(extensions) {
        let path = format!("{contents}/PlugIns/{}.appex", extension.name);
        bundle_extension(app, extension, binaries, &path, identity);
        let entitlements = extension.entitlements.as_ref();
        let entitlements = entitlements_path(dir, entitlements, &app.dir, &extension.name);
        codesign(
            &path,
            identity,
            entitlements.as_deref(),
            can_harden(binaries),
        );
    }

    let entitlements = entitlements_path(dir, macos.entitlements.as_ref(), &app.dir, &bundle.name);
    let hardened_runtime = macos
        .hardened_runtime
        .unwrap_or(entitlements.is_some() && can_harden(&app.binaries));
    codesign(&path, identity, entitlements.as_deref(), hardened_runtime);

    if app.args.zip {
        create_zip(app);
    }
    if app.args.dmg {
        create_dmg(app);
    }
    println!("Created {path}");
    if app.args.is_run() {
        // In the foreground, with its console output
        let executable = format!("{contents}/MacOS/{}", bundle.name);
        let status = Command::new(&executable)
            .status()
            .unwrap_or_else(|error| panic!("Failed to run {executable}: {error}"));
        exit(status.code().unwrap_or(1));
    }
}

fn bundle_extension(
    app: &App,
    extension: &AppexMetadata,
    binaries: &[Binary],
    path: &str,
    identity: &str,
) {
    let contents = format!("{path}/Contents");
    let executable = format!("{contents}/MacOS/{}", extension.name);
    copy_binaries(
        binaries,
        &extension.name,
        &format!("{contents}/MacOS"),
        identity,
    );
    assets::copy(executable, format!("{contents}/Resources"));
    let mut info = bundle_info(&extension.name, &extension.identifier, app.version, "XPC!");
    info.insert(
        "LSMinimumSystemVersion".into(),
        extension
            .minimal_os_version
            .as_deref()
            .unwrap_or("12.0")
            .into(),
    );
    merge_custom_info(
        &mut info,
        &app.args.manifest_dir,
        Some(&extension.info_plist),
        None,
    );
    write_info(info, &contents);
}

fn write_info(info: plist::Dictionary, contents: &str) {
    plist::Value::Dictionary(info)
        .to_file_binary(format!("{contents}/Info.plist"))
        .expect("Can't write Info.plist");
}

fn create_zip(app: &App) {
    let dir = &app.dir;
    let zip = format!("{}/{}.zip", dir, app.bundle.name);
    remove_path_if_exists(&zip);
    let status = Command::new("zip")
        .args([
            "-r",
            &format!("{}.zip", app.bundle.name),
            &format!("{}.app", app.bundle.name),
        ])
        .current_dir(dir)
        .status()
        .expect("Failed to run zip");
    assert!(status.success(), "zip command failed");
}

fn create_dmg(app: &App) {
    let dir = &app.dir;
    let disk_dir = format!("{dir}/disk");
    let app_name = format!("{}.app", app.bundle.name);
    remove_path_if_exists(&disk_dir);
    fs::create_dir_all(&disk_dir).expect("Failed to create disk directory");
    copy_dir(
        format!("{dir}/{app_name}"),
        format!("{disk_dir}/{app_name}"),
    )
    .expect("Failed to copy app bundle to disk");

    let applications = format!("{disk_dir}/Applications");
    Cmd::new("ln")
        .args(["-s", "/Applications", &applications])
        .run();

    let dmg = format!("{}/{}.dmg", dir, app.bundle.name);
    remove_path_if_exists(&dmg);
    let status = Command::new("hdiutil")
        .args([
            "create",
            "-srcfolder",
            &disk_dir,
            "-volname",
            &app.bundle.name,
            "-fs",
            "HFS+",
            "-format",
            "UDZO",
            &dmg,
        ])
        .status()
        .expect("Failed to run hdiutil");
    assert!(status.success(), "hdiutil failed to create DMG");
}
