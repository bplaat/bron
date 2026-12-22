/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The icons, version information and manifest in a Windows executable. Rust crates add their own
//! in their build script.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::process::exit;

use build_utils::windows::application_manifest;

use crate::bobje::Bobje;
use crate::bundle::windows::package_version;
use crate::command::Cmd;
use crate::executor::ExecutorBuilder;
use crate::manifest::{BundleMetadata, WindowsMetadata};
use crate::tasks::cx::is_source;
use crate::utils::{canonicalize, write_file_when_different};

/// Adds the tasks that compile the resources of a program, and returns the files to link. The `.rc`
/// files in its sources replace the resources that a `[bundle.windows]` table generates.
pub(crate) fn generate_resource_tasks(
    bobje: &Bobje,
    executor: &mut ExecutorBuilder,
) -> Vec<String> {
    let bundle = bobje.manifest.app_bundle();
    let windows = bundle.windows.as_ref();
    let dir = format!("{}/resources/{}", bobje.out_dir_with_target(), bobje.name);
    let (scripts, files) = bobje
        .source_files
        .iter()
        .filter(|path| !is_source(path))
        .cloned()
        .partition::<Vec<_>, _>(|path| path.ends_with(".rc"));
    if scripts.is_empty() {
        let Some(windows) = windows else {
            return Vec::new();
        };
        let icons = icon_paths(bobje, windows);
        let [script, manifest] = write_resources(bobje, &bundle, &icons, &dir);
        let output = format!("{dir}/app.{}", object_extension(bobje));
        let mut inputs = vec![script.clone(), manifest];
        inputs.extend(icons.into_values());
        executor.add_task_cmd(
            resource_command(bobje, &script, &output, false),
            inputs,
            vec![output.clone()],
        );
        return vec![output];
    }

    if windows.is_some_and(|windows| windows.icon.is_some() || !windows.icons.is_empty()) {
        eprintln!(
            "{} has its own .rc file, add the icons there instead of in the bob.toml",
            bobje.name
        );
        exit(1);
    }
    scripts
        .into_iter()
        .map(|script| {
            let output = format!(
                "{dir}/{}.{}",
                bobje.source_name(&script),
                object_extension(bobje)
            );
            let command = resource_command(bobje, &script, &output, true);
            // A script can use all other files, like headers, icons and manifests
            let inputs = [vec![script], files.clone()].concat();
            executor.add_task_cmd(command, inputs, vec![output.clone()]);
            output
        })
        .collect()
}

/// Whether the linker is the one of MinGW, that can't read .res files
fn is_gnu(bobje: &Bobje) -> bool {
    let target = bobje.target.as_ref();
    target.is_some_and(|target| target.triple.contains("-gnu"))
}

fn object_extension(bobje: &Bobje) -> &'static str {
    if is_gnu(bobje) { "o" } else { "res" }
}

fn resource_command(bobje: &Bobje, script: &str, output: &str, preprocess: bool) -> Cmd {
    // Files are relative to the script
    let (include_dir, _) = script.rsplit_once('/').expect("script is in a directory");
    if is_gnu(bobje) {
        let arch = bobje.target.as_ref().expect("target has a triple").arch();
        return Cmd::new("llvm-windres")
            .args(["--target", &format!("{arch}-w64-mingw32")])
            .args(["--codepage", "65001", "-O", "coff"])
            .args(["--include-dir", include_dir, script, "-o", output]);
    }
    Cmd::new("llvm-rc")
        .args((!preprocess).then_some("/no-preprocess"))
        .args(["/c", "65001", "/i", include_dir])
        .args(["/fo", output, script])
}

/// Writes the resource script and manifest of an app
fn write_resources(
    bobje: &Bobje,
    bundle: &BundleMetadata,
    icons: &BTreeMap<u16, String>,
    dir: &str,
) -> [String; 2] {
    let version = package_version(&bobje.version, 0);
    let triple = bobje.target.as_ref().map(|target| target.triple.as_str());
    let vendor = triple.and_then(|triple| triple.split('-').nth(1));
    let manifest = format!("{dir}/app.manifest");
    let script = format!("{dir}/app.rc");
    let write = |path: &str, contents: &str| {
        write_file_when_different(path, contents).unwrap_or_else(|error| {
            eprintln!("Can't write {path}: {error}");
            exit(1);
        });
    };
    let short_version = version.strip_suffix(".0").expect("revision is 0");
    write(
        &manifest,
        &application_manifest(&bundle.name, short_version, vendor.unwrap_or("pc")),
    );
    write(
        &script,
        &resource_script(
            bundle,
            &version,
            &format!("{}.exe", bobje.name),
            &absolute(&manifest),
            icons,
        ),
    );
    [script, manifest]
}

/// The absolute paths of the icons by their resource id
fn icon_paths(bobje: &Bobje, windows: &WindowsMetadata) -> BTreeMap<u16, String> {
    let mut icons = BTreeMap::new();
    for (id, path) in &windows.icons {
        let Some(id) = id.parse().ok().filter(|id| *id > 0) else {
            eprintln!("The id of the icon {path} must be a number from 1 to 65535: {id}");
            exit(1);
        };
        icons.insert(id, path);
    }
    if let Some(icon) = &windows.icon
        && icons.insert(1, icon).is_some()
    {
        eprintln!("The icon with id 1 is already the icon of the executable");
        exit(1);
    }
    icons
        .into_iter()
        .map(|(id, path)| (id, absolute(&format!("{}/{path}", bobje.manifest_dir))))
        .collect()
}

fn absolute(path: &str) -> String {
    canonicalize(path)
        .unwrap_or_else(|error| {
            eprintln!("Can't find {path}: {error}");
            exit(1);
        })
        .display()
        .to_string()
}

fn resource_script(
    bundle: &BundleMetadata,
    version: &str,
    file_name: &str,
    manifest: &str,
    icons: &BTreeMap<u16, String>,
) -> String {
    let mut script = String::new();
    for (id, path) in icons {
        _ = writeln!(script, "{id} ICON \"{}\"", escape(path));
    }
    // Resource type 24 is RT_MANIFEST
    _ = writeln!(script, "1 24 \"{}\"", escape(manifest));
    let numbers = version.replace('.', ",");
    // For Windows (VOS_NT_WINDOWS32), an application (VFT_APP), in US English and Unicode
    _ = writeln!(
        script,
        "1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\nFILEOS 0x40004\n\
         FILETYPE 1\nBEGIN\nBLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"040904B0\"\nBEGIN"
    );
    for (name, value) in [
        ("FileDescription", bundle.name.as_str()),
        ("FileVersion", version),
        ("LegalCopyright", bundle.copyright.as_deref().unwrap_or("")),
        ("OriginalFilename", file_name),
        ("ProductName", bundle.name.as_str()),
        ("ProductVersion", version),
    ] {
        if !value.is_empty() {
            _ = writeln!(script, "VALUE \"{name}\", \"{}\"", escape(value));
        }
    }
    script.push_str(
        "END\nEND\nBLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x409, 0x4B0\nEND\nEND\n",
    );
    script
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\"\"")
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_resources_of_an_app() {
        let bundle = BundleMetadata {
            name: "My \"App\"".to_string(),
            copyright: Some("Copyright © 2026 Bob".to_string()),
            ..Default::default()
        };
        let icons = BTreeMap::from([
            (1, "C:\\app\\icon.ico".to_string()),
            (2, "/app/document.ico".to_string()),
        ]);
        let script = resource_script(&bundle, "1.2.3.0", "app.exe", "/out/app.manifest", &icons);
        assert!(script.starts_with(
            "1 ICON \"C:\\\\app\\\\icon.ico\"\n2 ICON \"/app/document.ico\"\n\
             1 24 \"/out/app.manifest\"\n1 VERSIONINFO\nFILEVERSION 1,2,3,0\n"
        ));
        assert!(script.contains("VALUE \"ProductName\", \"My \"\"App\"\"\"\n"));
        assert!(script.contains("VALUE \"LegalCopyright\", \"Copyright © 2026 Bob\"\n"));
        assert_eq!(
            script.matches("BEGIN\n").count(),
            script.matches("END\n").count()
        );
    }

    #[test]
    fn leaves_out_a_missing_copyright() {
        let script = resource_script(
            &BundleMetadata::default(),
            "1.0.0.0",
            "app.exe",
            "app.manifest",
            &BTreeMap::new(),
        );
        assert!(!script.contains("LegalCopyright") && !script.contains("ICON"));
    }
}
