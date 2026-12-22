/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs::{self, OpenOptions};
use std::path::Path;

use build_utils::android::Sdk;

use crate::args::Profile;
use crate::bundle::App;
use crate::bundle::support::remove_path_if_exists;
use crate::command::Cmd;
use crate::manifest::AndroidMetadata;
use crate::tasks::android::{sign_command, zipalign_command};

/// Whether the resources contain a launcher icon for the manifest.
pub(super) fn has_launcher_icon(res_dir: &Path) -> bool {
    fs::read_dir(res_dir).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            entry.file_name().to_string_lossy().starts_with("mipmap")
                && fs::read_dir(entry.path()).is_ok_and(|files| {
                    files.filter_map(Result::ok).any(|file| {
                        Path::new(&file.file_name()).file_stem() == Some("ic_launcher".as_ref())
                    })
                })
        })
    })
}

/// Link the resources and manifest, add the native libraries, then align and sign.
pub(super) fn package(
    app: &App,
    dir: &str,
    res_dir: Option<&str>,
    sdk: &Sdk,
    android: &AndroidMetadata,
    libraries: &[(String, String)],
    output: &str,
) {
    let unaligned = format!("{dir}/unaligned.apk");
    let mut link = Cmd::new("aapt2")
        .args(["link", "-I", &sdk.platform_jar.to_string_lossy()])
        .args(["--manifest", &format!("{dir}/AndroidManifest.xml")])
        .args(["-o", &unaligned]);
    if let Some(assets_dir) = &android.assets_dir {
        link = link.args(["-A", &app.path(assets_dir)]);
    }
    if let Some(res_dir) = res_dir {
        let compiled = format!("{dir}/resources.zip");
        remove_path_if_exists(&compiled);
        Cmd::new("aapt2")
            .args(["compile", "--dir", res_dir, "-o", &compiled])
            .run();
        link = link.arg(compiled);
    }
    link.run();

    let mut apk = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&unaligned)
        .expect("Failed to open unaligned.apk");
    for (library, name) in libraries {
        let library = fs::read(library).expect("Failed to read native library");
        // Stored so the libraries can be mapped directly from the APK.
        zip::append_stored_file(&mut apk, name, &library).expect("Failed to add native library");
    }
    let binaries: Vec<_> = libraries.iter().map(|(path, _)| path.into()).collect();
    crate::bundle::assets::append_apk(&mut apk, &binaries).expect("Failed to add APK assets");
    drop(apk);

    let aligned = format!("{dir}/aligned.apk");
    let is_release = app.args.profile == Profile::Release;
    zipalign_command(&unaligned, &aligned, is_release).run();
    sign_command(&aligned, output, android).run();
}
