/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A setup wizard made with NSIS, which installs the program for everyone who uses the computer. It
//! works on every version of Windows that the program runs on, also the ones without MSIX. bob
//! writes a `bob.nsh` with the details of the app and its files, which the generated script or the
//! `nsis_script` of the app includes.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;

use super::appx_manifest::{package_version, shell_extension_library};
use super::{executable_name, libraries};
use crate::bundle::support::{fail, remove_path_if_exists};
use crate::bundle::{App, assets};
use crate::utils::canonicalize;

/// The script of an app without its own `nsis_script`
const DEFAULT_SCRIPT: &str = include_str!("installer.nsi");

/// The macros of `bob.nsh` after the details of the app
const MACROS: &str = r#"
!include "LogicLib.nsh"
!include "x64.nsh"

; Installs for everyone, which needs an administrator, and a 64-bit program needs 64-bit Windows
!macro BOB_INIT
    UserInfo::GetAccountType
    Pop $0
    ${If} $0 != "Admin"
        MessageBox MB_ICONSTOP "Setup needs administrator rights to install ${NAME} for everyone who uses this computer." /SD IDOK
        Quit
    ${EndIf}
    !ifdef X64
        ${IfNot} ${RunningX64}
            MessageBox MB_ICONSTOP "${NAME} needs a 64-bit version of Windows." /SD IDOK
            Quit
        ${EndIf}
        SetRegView 64
    !endif
    SetShellVarContext all
!macroend

!macro BOB_UN_INIT
    !ifdef X64
        SetRegView 64
    !endif
    SetShellVarContext all
!macroend

; Windows reads keys like App Paths from its own registry view, the 64-bit one on 64-bit Windows
!macro NATIVE_REGISTRY_VIEW
    !ifndef X64
        ${If} ${RunningX64}
            SetRegView 64
        ${EndIf}
    !endif
!macroend

!macro DEFAULT_REGISTRY_VIEW
    !ifndef X64
        SetRegView default
    !endif
!macroend
"#;

pub(crate) fn bundle(app: &App, shell_libraries: &[String]) {
    let binary = &app.binaries[0];
    let windows = app.bundle.windows.clone().unwrap_or_default();
    let mut files = vec![(executable_name(app), absolute(&binary.path))];
    for library in libraries(binary) {
        let name = Path::new(&library).file_name().expect("library has a name");
        files.push((name.display().to_string(), absolute(&library)));
    }
    if let (Some(shell), Some(library)) = (&windows.shell_extension, shell_libraries.first()) {
        files.push((shell_extension_library(shell), absolute(library)));
    }

    let dir = format!("{}/nsis", app.dir);
    remove_path_if_exists(&dir);
    fs::create_dir_all(&dir).expect("Failed to create NSIS directory");
    // The files of cargo-bundle-assets, which the program reads from the Assets folder next to it
    let assets_dir = format!("{dir}/Assets");
    let mut program = fs::read(&binary.path).expect("Failed to read the program");
    let has_assets = !assets::copy_resources(&mut program, &assets_dir).is_empty();
    let output = format!("{}/{}-setup.exe", app.dir, app.bundle.name);
    remove_path_if_exists(&output);
    let setup = Setup {
        app,
        icon: (windows.nsis_icon.as_ref())
            .or(windows.icon.as_ref())
            .map(|icon| absolute(&app.path(icon))),
        assets: has_assets.then(|| absolute(&assets_dir)),
        output: std::path::absolute(&output)
            .expect("Absolute setup path")
            .display()
            .to_string(),
        files,
        is_64_bit: binary
            .target
            .as_ref()
            .is_some_and(|target| matches!(target.arch(), "x86_64" | "aarch64")),
    };
    fs::write(format!("{dir}/bob.nsh"), setup.header()).expect("Failed to write bob.nsh");
    let script = match &windows.nsis_script {
        Some(script) => absolute(&app.path(script)),
        None => {
            let script = format!("{dir}/installer.nsi");
            fs::write(&script, DEFAULT_SCRIPT).expect("Failed to write NSIS script");
            script
        }
    };
    let status = Command::new("makensis")
        .arg("-V2")
        .arg(format!("-X!addincludedir {}", quote(&absolute(&dir))))
        .arg(&script)
        .status()
        .unwrap_or_else(|error| fail(&format!("Can't run makensis, is NSIS installed? {error}")));
    if !status.success() {
        fail(&format!("makensis failed to create {output}"));
    }
    println!("Created {output}");
}

fn absolute(path: &str) -> String {
    canonicalize(path)
        .unwrap_or_else(|error| fail(&format!("Can't find {path}: {error}")))
        .display()
        .to_string()
}

struct Setup<'a> {
    app: &'a App<'a>,
    icon: Option<String>,
    /// The folder with the assets of the program
    assets: Option<String>,
    output: String,
    /// The installed files by their name and source, the program first
    files: Vec<(String, String)>,
    is_64_bit: bool,
}

impl Setup<'_> {
    /// The `bob.nsh` with the details of the app, and macros that install and remove its files
    fn header(&self) -> String {
        let app = self.app;
        let mut s = String::new();
        let mut define = |name: &str, value: &str| {
            _ = writeln!(s, "!define {name} {}", quote(&literal(value)));
        };
        define("NAME", &app.bundle.name);
        define("VERSION", app.version);
        define("PRODUCT_VERSION", &package_version(app.version, 0));
        define("EXECUTABLE", &self.files[0].0);
        define("OUTPUT", &self.output);
        if let Some(description) = app.description {
            define("DESCRIPTION", description.trim_end_matches('.'));
        }
        if let Some(author) = app.authors.first() {
            define(
                "PUBLISHER",
                author.split('<').next().unwrap_or(author).trim(),
            );
        }
        if let Some(repository) = app.repository {
            define("URL", repository);
        }
        if let Some(copyright) = &app.bundle.copyright {
            define(
                "COPYRIGHT",
                &copyright.lines().collect::<Vec<_>>().join(", "),
            );
        }
        if let Some(icon) = &self.icon {
            define("ICON", icon);
        }
        if self.is_64_bit {
            s.push_str("!define X64\n!define PROGRAM_FILES \"$PROGRAMFILES64\"\n");
        } else {
            s.push_str("!define PROGRAM_FILES \"$PROGRAMFILES\"\n");
        }
        s.push_str(MACROS);

        s.push_str("\n!macro INSTALL_FILES\n    SetOutPath \"$INSTDIR\"\n");
        for (file, source) in &self.files {
            _ = writeln!(
                s,
                "    File {} {}",
                quote(&format!("/oname={}", literal(file))),
                quote(&literal(source))
            );
        }
        if let Some(assets) = &self.assets {
            let assets = format!("{assets}{}*", std::path::MAIN_SEPARATOR);
            s.push_str("    SetOutPath \"$INSTDIR\\Assets\"\n");
            _ = writeln!(s, "    File /r {}", quote(&literal(&assets)));
            s.push_str("    SetOutPath \"$INSTDIR\"\n");
        }
        s.push_str("!macroend\n\n");
        s.push_str(
            "; A running program and a library that Explorer has loaded go at the next restart\n",
        );
        s.push_str("!macro UNINSTALL_FILES\n");
        for (file, _) in &self.files {
            _ = writeln!(
                s,
                "    Delete /REBOOTOK {}",
                quote(&format!(r"$INSTDIR\{}", literal(file)))
            );
        }
        if self.assets.is_some() {
            s.push_str("    RMDir /r \"$INSTDIR\\Assets\"\n");
        }
        s.push_str("!macroend\n");
        s
    }
}

/// Text for an NSIS script, in which `$` starts a variable
fn literal(value: &str) -> String {
    value.replace('$', "$$")
}

/// A string for an NSIS script, which can use variables
fn quote(value: &str) -> String {
    let escaped = value.replace('"', r#"$\""#).replace('\n', r"$\r$\n");
    format!("\"{escaped}\"")
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::Args;
    use crate::manifest::Manifest;

    const VIEWER: &str = r#"
[package]
name = "viewer"
version = "1.2.3"
authors = ["Bob <bob@example.com>"]
description = "Views $PNG images."
repository = "https://example.com/viewer"

[bundle]
name = "Viewer"
copyright = "Copyright (c) 2014 Alice\nCopyright (c) 2026 Bob"

[bundle.windows]
executable = "view"
"#;

    fn header(source: &str, is_64_bit: bool) -> String {
        let manifest: Manifest = basic_toml::from_str(source).unwrap();
        let package = &manifest.package;
        let app = App {
            args: &Args::default(),
            version: &package.version,
            authors: &package.authors,
            description: package.description.as_deref(),
            repository: package.repository.as_deref(),
            package: &package.name,
            bundle: manifest.app_bundle(),
            dir: String::new(),
            binaries: Vec::new(),
        };
        Setup {
            files: vec![
                (executable_name(&app), "/build/app.exe".to_string()),
                ("lib.dll".to_string(), "/build/lib.dll".to_string()),
            ],
            app: &app,
            icon: None,
            assets: Some("/build/Assets".to_string()),
            output: "/out/Viewer-setup.exe".to_string(),
            is_64_bit,
        }
        .header()
    }

    #[test]
    fn defines_the_details_of_the_app() {
        let header = header(VIEWER, false);
        for line in [
            r#"!define NAME "Viewer""#,
            r#"!define VERSION "1.2.3""#,
            r#"!define PRODUCT_VERSION "1.2.3.0""#,
            r#"!define EXECUTABLE "view.exe""#,
            r#"!define DESCRIPTION "Views $$PNG images""#,
            r#"!define PUBLISHER "Bob""#,
            r#"!define URL "https://example.com/viewer""#,
            r#"!define COPYRIGHT "Copyright (c) 2014 Alice, Copyright (c) 2026 Bob""#,
            r#"!define PROGRAM_FILES "$PROGRAMFILES""#,
        ] {
            assert!(header.contains(line), "{line}");
        }
        assert!(!header.contains("!define X64") && !header.contains("!define ICON"));
    }

    #[test]
    fn installs_and_removes_the_files_of_the_app() {
        let header = header("[package]\nname = \"app\"\nversion = \"0.1.0\"\n", false);
        assert!(header.contains(
            "!macro INSTALL_FILES\n    SetOutPath \"$INSTDIR\"\n    File \"/oname=app.exe\" \
             \"/build/app.exe\"\n    File \"/oname=lib.dll\" \"/build/lib.dll\"\n"
        ));
        assert!(header.contains(r#"Delete /REBOOTOK "$INSTDIR\lib.dll""#));
        assert!(header.contains(r#"RMDir /r "$INSTDIR\Assets""#));
        // Without them there is no description, publisher or URL
        for missing in ["DESCRIPTION", "PUBLISHER", "URL", "COPYRIGHT"] {
            assert!(!header.contains(&format!("!define {missing}")), "{missing}");
        }
    }

    #[test]
    fn a_64_bit_setup_uses_the_64_bit_program_files() {
        let header = header(VIEWER, true);
        assert!(header.contains("!define X64\n!define PROGRAM_FILES \"$PROGRAMFILES64\"\n"));
    }

    #[test]
    fn quotes_strings_for_nsis() {
        assert_eq!(
            quote(r#""$INSTDIR\a.exe" "%1""#),
            r#""$\"$INSTDIR\a.exe$\" $\"%1$\"""#
        );
        assert_eq!(quote("a\nb"), r#""a$\r$\nb""#);
        assert_eq!(literal("$5"), "$$5");
    }

    /// Compiles the default script, run with `--ignored` where NSIS is installed
    #[test]
    #[ignore = "needs makensis"]
    fn makensis_compiles_the_default_script() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().display().to_string();
        for file in ["app.exe", "lib.dll", "Assets/a.txt"] {
            let file = dir.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, b"MZ").unwrap();
        }
        fs::write(dir.path().join("installer.nsi"), DEFAULT_SCRIPT).unwrap();
        for is_64_bit in [false, true] {
            let header = header(VIEWER, is_64_bit)
                .replace("/build", &path)
                .replace("/out", &path);
            fs::write(dir.path().join("bob.nsh"), header).unwrap();
            let status = Command::new("makensis")
                .arg("-V2")
                .arg(dir.path().join("installer.nsi"))
                .status();
            assert!(status.unwrap().success());
        }
    }
}
