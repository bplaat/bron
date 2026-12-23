/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use directories::{BaseDirs, UserDirs};
use regex::Regex;
use serde_json::Value;

use crate::metadata::{InstallableApp, has_target_kind, packages, supports_os, web_apps};
use crate::process::{capture, npm_program, run};
use crate::utils::{copy_directory, remove_path_if_exists};
use crate::{Os, Xtask};

fn cargo_install_path(path: &str) -> Result<()> {
    let mut offline = Command::new("cargo");
    offline.args([
        "install",
        "--locked",
        "--offline",
        "--force",
        "--path",
        path,
    ]);
    if run(&mut offline).is_ok() {
        return Ok(());
    }

    println!("Locked dependencies are not fully cached; retrying with network access...");
    let mut online = Command::new("cargo");
    online.args(["install", "--locked", "--force", "--path", path]);
    run(&mut online)
}

const ERROR_CANCELLED: i32 = 1223;

/// The signed APK of a bob release build: `target/release/<name>-<version>.apk`.
// An app signed with another key can't be updated, so it is uninstalled with its data first
fn install_apk(adb: &Path, device: &str, apk: &Path) -> Result<()> {
    let install = || {
        let mut command = Command::new(adb);
        command.args(["-s", device, "install", "-r"]).arg(apk);
        command
    };
    let output = install().output()?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let package = stderr
        .split_once("Existing package ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .filter(|_| stderr.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE"))
        .with_context(|| format!("failed to install {} on {device}\n{stderr}", apk.display()))?;
    run(Command::new(adb).args(["-s", device, "uninstall", package]))?;
    run(&mut install())
}

fn bob_release(bob: &Path, project: &Path, args: &[&str]) -> Result<()> {
    run(Command::new(bob)
        .args(["build", "--release", "-C"])
        .arg(project)
        .args(args))
}

/// The name and version of a bob package
fn bob_package(app: &Path) -> Result<(String, String)> {
    let manifest = fs::read_to_string(app.join("bob.toml"))?;
    // The [package] table comes first, so its keys are the first matches
    let key = |key: &str| {
        Regex::new(&format!(r#"(?m)^{key}\s*=\s*"([^"]+)""#))
            .ok()
            .and_then(|regex| regex.captures(&manifest))
            .map(|captures| captures[1].to_owned())
            .with_context(|| format!("{} has no package {key}", app.display()))
    };
    Ok((key("name")?, key("version")?))
}

fn bob_release_apk(app: &Path) -> Result<PathBuf> {
    let (name, version) = bob_package(app)?;
    Ok(app.join(format!("target/release/{name}-{version}.apk")))
}

/// The `app_name` in the strings of an Android app
fn app_title(strings: &str) -> Result<String> {
    Regex::new(r#"<string name="app_name"[^>]*>([^<]+)<"#)?
        .captures(strings)
        .map(|captures| captures[1].to_owned())
        .context("strings.xml has no app_name")
}

fn page_link(package: &str, title: &str, description: &str) -> String {
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let title = escape(title);
    let description = escape(description);
    format!(r#"<li><a href="./{package}/">{title}</a> {description}</li>"#)
}

fn powershell_quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "''"))
}

fn freedesktop_identity(path: &Path) -> Result<Option<(String, String)>> {
    if !path.exists() {
        return Ok(None);
    }
    let contents = fs::read_to_string(path)?;
    let executable = contents.lines().find_map(|line| {
        let value = line.strip_prefix("Exec=")?.trim().trim_start_matches('"');
        let value = value.strip_prefix("$BIN_DIR/")?;
        value.split(['"', ' ']).next().map(str::to_owned)
    });
    let identifier = contents
        .lines()
        .find_map(|line| line.strip_prefix("Icon=").map(str::to_owned));
    Ok(executable.zip(identifier))
}

impl Xtask {
    pub(crate) fn build_dprint_plugins(&self) -> Result<()> {
        run(Command::new("cargo")
            .args([
                "build",
                "--release",
                "--locked",
                "-p",
                "dprint-plist",
                "-p",
                "dprint-toml",
                "--target",
                "wasm32-unknown-unknown",
                "--target-dir",
            ])
            .arg(self.root.join("target")))
    }

    pub(crate) fn build_pages(&self) -> Result<()> {
        let pages = self.root.join("target/pages");
        let apps = web_apps(&self.cargo_metadata()?)?;
        self.ensure_npm_deps()?;
        let bob = self.build_bob()?;
        for app in &apps {
            bob_release(&bob, &app.directory, &["--web"])?;
        }
        let plasma = self.root.join("tools/bob/examples/bin/web-c");
        bob_release(&bob, &plasma, &["--web"])?;
        run(Command::new(npm_program(self.os)).args([
            "run",
            "build-release",
            "--workspace",
            "plaatui-showcase",
        ]))?;

        remove_path_if_exists(&pages)?;
        copy_directory(
            &self.root.join("lib/ui/plaatui/examples/showcase/dist"),
            &pages.join("plaatui"),
        )?;
        copy_directory(
            &plasma.join("target/bundle/plasma/web"),
            &pages.join("plasma"),
        )?;
        let mut links = BTreeMap::new();
        links.insert(
            "plaatui",
            page_link("plaatui", "PlaatUI", "A showcase of all PlaatUI components"),
        );
        links.insert(
            "plasma",
            page_link("plasma", "Plasma", "A plasma effect made with C and Rust"),
        );
        for app in &apps {
            copy_directory(
                &self
                    .root
                    .join("target/bundle")
                    .join(&app.package)
                    .join("web"),
                &pages.join(&app.package),
            )?;
            links.insert(
                &app.package,
                page_link(&app.package, &app.bundle_name, &app.description),
            );
        }
        let links = links
            .into_values()
            .collect::<Vec<_>>()
            .join("\n            ");
        let index = include_str!("pages/index.html").replace("<!-- links -->", &links);
        fs::write(pages.join("index.html"), index)?;
        Ok(())
    }

    pub(crate) fn build_bundle(&self) -> Result<()> {
        let apps = self.installable_apps(true)?;
        self.build_bundles(&apps, &[])
    }

    fn build_bundles(&self, apps: &[InstallableApp], args: &[&str]) -> Result<()> {
        if apps.is_empty() {
            return Ok(());
        }
        let bob = self.build_bob()?;
        for app in apps {
            bob_release(&bob, &app.directory, args)?;
        }
        Ok(())
    }

    pub(crate) fn install(&self, selected: Option<&str>) -> Result<()> {
        let apps: Vec<_> = self
            .installable_apps(false)?
            .into_iter()
            .filter(|app| selected.is_none_or(|selected| app.package == selected))
            .collect();
        if let Some(selected) = selected
            && apps.is_empty()
        {
            bail!(
                "application bundle is not installable on {}: {selected}",
                self.os.name()
            );
        }

        if selected.is_none() {
            for path in ["tools/bob", "tools/ccontinue", "apps/desktop/music-dl"] {
                cargo_install_path(path)?;
            }
        }

        match self.os {
            Os::Macos => {
                if !apps.is_empty() {
                    self.build_bundles(&apps, &[])?;
                }
                for app in apps {
                    let source = self.bundle_output(&app, "", "app")?;
                    let destination = Path::new("/Applications").join(
                        source
                            .file_name()
                            .context("application bundle has no file name")?,
                    );
                    remove_path_if_exists(&destination)?;
                    copy_directory(&source, &destination)?;
                }
            }
            Os::Windows => {
                if !apps.is_empty() {
                    self.build_bundles(&apps, &[])?;
                    let packages = apps
                        .iter()
                        .map(|app| self.bundle_output(app, "", "msixbundle"))
                        .collect::<Result<Vec<_>>>()?;
                    self.install_msix_packages(&packages)?;
                }
                // Remove executables that older versions of this task copied to the desktop
                let desktop = UserDirs::new()
                    .context("home directory is not available")?
                    .desktop_dir()
                    .to_owned();
                for app in apps {
                    remove_path_if_exists(&desktop.join(format!("{}.exe", app.name)))?;
                }
            }
            Os::Linux => {
                let base_dirs = BaseDirs::new().context("home directory is not available")?;
                let data = base_dirs.data_dir();
                let bin = base_dirs
                    .executable_dir()
                    .context("executable directory is not available")?;
                let applications = data.join("applications");
                let icons = data.join("icons/hicolor");
                let mime_packages = data.join("mime/packages");
                let thumbnailers = data.join("thumbnailers");
                fs::create_dir_all(&bin)?;
                fs::create_dir_all(&applications)?;
                fs::create_dir_all(&mime_packages)?;
                for app in apps {
                    run(Command::new("cargo").args(["build", "--release", "--bin", &app.package]))?;
                    let executable = bin.join(&app.name);
                    fs::copy(
                        self.root.join(format!("target/release/{}", app.package)),
                        &executable,
                    )?;
                    let desktop_template =
                        fs::read_to_string(app.directory.join("meta/freedesktop/.desktop"))?;
                    let desktop_entry =
                        desktop_template.replace("$BIN_DIR", &bin.to_string_lossy());
                    fs::write(
                        applications.join(format!("{}.desktop", app.identifier)),
                        desktop_entry,
                    )?;
                    let thumbnailer = app.directory.join("meta/freedesktop/.thumbnailer");
                    if thumbnailer.exists() {
                        fs::create_dir_all(&thumbnailers)?;
                        fs::write(
                            thumbnailers.join(format!("{}.thumbnailer", app.identifier)),
                            fs::read_to_string(thumbnailer)?
                                .replace("$BIN_DIR", &bin.to_string_lossy()),
                        )?;
                    }
                    let mime_package = app.directory.join("meta/freedesktop/mime.xml");
                    if mime_package.exists() {
                        fs::copy(
                            mime_package,
                            mime_packages.join(format!("{}.xml", app.identifier)),
                        )?;
                    }
                    for size in [16, 24, 32, 48, 64, 128, 256, 512] {
                        let destination = icons.join(format!("{size}x{size}/apps"));
                        fs::create_dir_all(&destination)?;
                        fs::copy(
                            app.directory
                                .join(format!("meta/freedesktop/icons/{size}x{size}.png")),
                            destination.join(format!("{}.png", app.identifier)),
                        )?;
                    }
                }
                run(Command::new("update-mime-database").arg(data.join("mime")))?;
                run(Command::new("update-desktop-database").arg(&applications))?;
                run(Command::new("gtk-update-icon-cache")
                    .args(["--force", "--ignore-theme-index"])
                    .arg(&icons))?;
            }
        }
        Ok(())
    }

    pub(crate) fn install_ios(&self, selected: Option<&str>) -> Result<()> {
        if self.os != Os::Macos {
            bail!("iOS apps can only be installed on macOS");
        }
        let apps: Vec<_> = self
            .installable_apps(true)?
            .into_iter()
            .filter(|app| app.ios && selected.is_none_or(|selected| app.package == selected))
            .collect();
        if let Some(selected) = selected
            && apps.is_empty()
        {
            bail!("no iOS application bundle: {selected}");
        }

        let output =
            capture(Command::new("xcrun").args(["simctl", "list", "devices", "booted", "--json"]))?;
        let devices: Value = serde_json::from_slice(&output.stdout)?;
        let simulators: Vec<_> = devices
            .get("devices")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|runtimes| runtimes.values())
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(|device| device.get("udid").and_then(Value::as_str))
            .collect();
        if simulators.is_empty() {
            bail!("no booted iOS simulator, start one with Simulator.app");
        }

        self.build_bundles(&apps, &["--ios"])?;
        for app in apps {
            let source = self.bundle_output(&app, "ios", "app")?;
            for simulator in &simulators {
                run(Command::new("xcrun")
                    .args(["simctl", "install", simulator])
                    .arg(&source))?;
            }
        }
        Ok(())
    }

    pub(crate) fn install_android(&self, selected: Option<&str>) -> Result<()> {
        let apps: Vec<_> = self
            .installable_apps(true)?
            .into_iter()
            .filter(|app| app.android && selected.is_none_or(|selected| app.package == selected))
            .collect();
        let bob_apps: Vec<_> = self
            .bob_apps()?
            .into_iter()
            .filter(|app| selected.is_none_or(|selected| app.ends_with(selected)))
            .collect();
        if let Some(selected) = selected
            && apps.is_empty()
            && bob_apps.is_empty()
        {
            bail!("no Android application: {selected}");
        }

        let adb = build_utils::android::adb();
        let output = capture(Command::new(&adb).arg("devices"))?;
        let devices: Vec<_> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .skip(1)
            .filter_map(|line| line.strip_suffix("\tdevice").map(str::to_owned))
            .collect();
        if devices.is_empty() {
            bail!("no Android device connected, start an emulator or connect a device");
        }

        self.build_bundles(&apps, &["--android"])?;
        let mut apks = apps
            .iter()
            .map(|app| self.bundle_output(app, "", "apk"))
            .collect::<Result<Vec<_>>>()?;
        if !bob_apps.is_empty() {
            let bob = self.build_bob()?;
            for app in bob_apps {
                bob_release(&bob, &app, &[])?;
                apks.push(bob_release_apk(&app)?);
            }
        }
        for device in &devices {
            for apk in &apks {
                install_apk(&adb, device, apk)?;
                println!("Installed {} on {device}", apk.display());
            }
        }
        Ok(())
    }

    /// Builds a bob app signed with its own key and publishes it as a GitHub release
    pub(crate) fn release_android(&self, selected: Option<&str>) -> Result<()> {
        let selected = selected.context("release-android needs the name of an app")?;
        let app = self
            .bob_apps()?
            .into_iter()
            .find(|app| app.ends_with(selected))
            .with_context(|| format!("no Android application: {selected}"))?;
        // Without it bob signs with the debug key
        if !app.join("keystore.jks").is_file() {
            bail!("{selected} has no keystore.jks to sign the release with");
        }
        let git = |args: &[&str]| -> Result<String> {
            let output = capture(Command::new("git").args(args))?;
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        };
        // The tag must point to the code that is in the APK
        if !git(&["status", "--porcelain"])?.is_empty() {
            bail!("commit all changes before a release");
        }
        if git(&["branch", "--remotes", "--contains", "HEAD"])?.is_empty() {
            bail!("push the current commit before a release");
        }
        let commit = git(&["rev-parse", "HEAD"])?;
        let title = app_title(&fs::read_to_string(app.join("res/values/strings.xml"))?)?;
        let (name, version) = bob_package(&app)?;

        bob_release(&self.build_bob()?, &app, &[])?;
        run(Command::new("gh")
            .args(["release", "create", &format!("{name}/v{version}")])
            .args(["--target", &commit])
            .args(["--title", &format!("{title} v{version}")])
            .args([
                "--notes",
                "Download the `.apk` file and open it to install the application",
            ])
            .arg(bob_release_apk(&app)?))
    }

    fn bundle_output(
        &self,
        app: &InstallableApp,
        subdirectory: &str,
        extension: &str,
    ) -> Result<PathBuf> {
        let output = self
            .root
            .join(format!("target/bundle/{}", app.package))
            .join(subdirectory)
            .join(format!("{}.{extension}", app.bundle_name));
        fs::metadata(&output).with_context(|| format!("bundle output {}", output.display()))?;
        Ok(output)
    }

    fn install_msix_packages(&self, packages: &[PathBuf]) -> Result<()> {
        // Unsigned packages with executables can only be installed by an administrator, so all
        // packages are installed from one elevated PowerShell to only show one UAC prompt
        let log = self.root.join("target/bundle/install-msix.log");
        let script = self.root.join("target/bundle/install-msix.ps1");
        remove_path_if_exists(&log)?;
        // Windows fails to reinstall a bundle with the installed version, while the version only
        // stays the same when the contents didn't change, so those bundles are skipped
        let mut contents = format!(
            r"$ErrorActionPreference = 'Stop'
trap {{ $_ | Out-File -LiteralPath {} -Encoding utf8; exit 1 }}
Add-Type -AssemblyName System.IO.Compression.FileSystem
function Install-Bundle($Path) {{
    $zip = [IO.Compression.ZipFile]::OpenRead($Path)
    try {{
        $reader = New-Object IO.StreamReader($zip.GetEntry('AppxMetadata/AppxBundleManifest.xml').Open())
        $identity = ([xml]$reader.ReadToEnd()).Bundle.Identity
    }} finally {{
        $zip.Dispose()
    }}
    if ((Get-AppxPackage -Name $identity.Name).Version -ne $identity.Version) {{
        Add-AppxPackage -Path $Path -AllowUnsigned -ForceApplicationShutdown -ForceUpdateFromAnyVersion
    }}
}}
",
            powershell_quote(&log)
        );
        for package in packages {
            contents.push_str(&format!("Install-Bundle {}\n", powershell_quote(package)));
        }
        fs::write(&script, contents.replace('\n', "\r\n"))?;

        println!("Installing MSIX packages, accept the UAC prompt to continue...");
        let elevate = format!(
            "try {{ $process = Start-Process powershell.exe -Verb RunAs -Wait -PassThru \
             -WindowStyle Hidden -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','\"{}\"' }} \
             catch {{ exit {ERROR_CANCELLED} }}; exit $process.ExitCode",
            script.display().to_string().replace('\'', "''")
        );
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &elevate])
            .status()
            .context("failed to start PowerShell")?;
        match status.code() {
            Some(0) => Ok(()),
            Some(ERROR_CANCELLED) => {
                bail!("failed to install MSIX packages: the UAC prompt was declined")
            }
            code => {
                let error = fs::read_to_string(&log)
                    .unwrap_or_else(|_| format!("elevated PowerShell exited with {code:?}"));
                bail!("failed to install MSIX packages: {}", error.trim())
            }
        }
    }

    fn installable_apps(&self, bundle_only: bool) -> Result<Vec<InstallableApp>> {
        let metadata = self.cargo_metadata()?;
        let mut apps = Vec::new();
        for package in packages(&metadata)? {
            if !supports_os(package, self.os) {
                continue;
            }
            let manifest = package
                .get("manifest_path")
                .and_then(Value::as_str)
                .context("Cargo package has no manifest path")?;
            let package_directory = Path::new(manifest)
                .parent()
                .context("Cargo manifest has no parent directory")?;
            let is_example = package_directory
                .components()
                .any(|component| component.as_os_str() == "examples");
            if !has_target_kind(package, &["bin"]) || is_example {
                continue;
            }
            let bundle = package.pointer("/metadata/bob/bundle");
            let uses_windowing = package
                .get("dependencies")
                .and_then(Value::as_array)
                .is_some_and(|dependencies| {
                    dependencies.iter().any(|dependency| {
                        matches!(
                            dependency.get("name").and_then(Value::as_str),
                            Some("bwindow" | "bwebview")
                        )
                    })
                });
            if bundle_only && bundle.is_none() || bundle.is_none() && !uses_windowing {
                continue;
            }
            let package_name = package
                .get("name")
                .and_then(Value::as_str)
                .context("Cargo package has no name")?;
            let mut name_characters = package_name.chars();
            let default_name = name_characters
                .next()
                .map(|first| first.to_uppercase().chain(name_characters).collect())
                .unwrap_or_default();
            let identity =
                freedesktop_identity(&package_directory.join("meta/freedesktop/.desktop"))?;
            let (name, identifier) = identity.unwrap_or_else(|| {
                let identifier = package_name.to_owned();
                (default_name, identifier)
            });
            let bundle_name = bundle
                .and_then(|bundle| bundle.get("name"))
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .unwrap_or(package_name);
            apps.push(InstallableApp {
                package: package_name.to_owned(),
                directory: package_directory.to_path_buf(),
                identifier,
                name,
                bundle_name: bundle_name.to_owned(),
                ios: bundle.is_some_and(|bundle| bundle.get("ios").is_some()),
                android: bundle.is_some_and(|bundle| bundle.get("android").is_some()),
            });
        }
        Ok(apps)
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_links_escape_metadata() {
        assert_eq!(
            page_link("example", "A & B", "Play <here>"),
            r#"<li><a href="./example/">A &amp; B</a> Play &lt;here&gt;</li>"#
        );
    }

    #[test]
    fn bob_release_apk_uses_package_name_and_version() -> Result<()> {
        let temp = tempfile::tempdir()?;
        fs::write(
            temp.path().join("bob.toml"),
            "[package]\nname = \"example\"\nid = \"nl.bplaat.example\"\nversion = \"1.2.0\"\n\n\
             [dependencies]\nlib = { path = \"../lib\", version = \"0.1.0\" }\n",
        )?;
        assert_eq!(
            bob_release_apk(temp.path())?,
            temp.path().join("target/release/example-1.2.0.apk")
        );
        Ok(())
    }

    #[test]
    fn app_title_reads_app_name() -> Result<()> {
        let strings = r#"<string name="other">Other</string>
            <string name="app_name" translatable="false">RFID Viewer</string>"#;
        assert_eq!(app_title(strings)?, "RFID Viewer");
        assert!(app_title("<resources/>").is_err());
        Ok(())
    }

    #[test]
    fn bundle_output_uses_configured_name_when_old_bundle_exists() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let directory = root.join("target/bundle/bastiaan-app");
        let expected = directory.join("Bastiaan.app");
        fs::create_dir_all(directory.join("bastiaan-app.app"))?;
        fs::create_dir_all(&expected)?;

        let xtask = Xtask {
            root: root.to_path_buf(),
            os: Os::Macos,
        };
        let app = InstallableApp {
            package: "bastiaan-app".to_owned(),
            directory: PathBuf::new(),
            name: "Bastiaan".to_owned(),
            bundle_name: "Bastiaan".to_owned(),
            identifier: "nl.bplaat.Bastiaan".to_owned(),
            ios: false,
            android: false,
        };
        assert_eq!(xtask.bundle_output(&app, "", "app")?, expected);
        Ok(())
    }
}
