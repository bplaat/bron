/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::git::GitDependency;
use crate::target::Os;

#[derive(Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Manifest {
    pub package: Package,
    #[serde(rename = "lib")]
    pub library: Option<Library>,
    pub build: Build,
    pub bundle: Option<BundleMetadata>,
    pub dependencies: BTreeMap<String, Dependency>,
}

// MARK: Package
#[derive(Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Package {
    pub name: String,
    pub id: Option<String>,
    pub version: String,
    pub authors: Vec<String>,
    pub description: Option<String>,
    pub license: Option<String>,
    pub repository: Option<String>,
}

// MARK: Bundle
/// How a program is packaged as an app, for each platform
#[derive(Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BundleMetadata {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub identifier: String,
    pub copyright: Option<String>,
    pub resources_dir: Option<String>,
    pub icon: Option<String>,
    pub info_plist: Option<String>,
    #[serde(default)]
    pub macos: MacosMetadata,
    #[serde(default)]
    pub ios: IosMetadata,
    pub windows: Option<WindowsMetadata>,
    pub android: Option<AndroidMetadata>,
    pub jar: Option<JarMetadata>,
    #[serde(default)]
    pub web: Option<WebMetadata>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WebMetadata {
    pub public_dir: String,
}

impl MacosMetadata {
    pub(crate) fn minimal_os_version(&self) -> &str {
        self.minimal_os_version.as_deref().unwrap_or("11.0")
    }
}

impl BundleMetadata {
    pub(crate) fn macos_icon(&self) -> Option<&str> {
        self.macos.icon.as_deref().or(self.icon.as_deref())
    }
}

/// The entitlements that an app is signed with
#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum Entitlements {
    File(String),
    Table(BTreeMap<String, Entitlement>),
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum Entitlement {
    Boolean(bool),
    String(String),
    Array(Vec<String>),
}

impl From<Entitlement> for plist::Value {
    fn from(entitlement: Entitlement) -> Self {
        match entitlement {
            Entitlement::Boolean(value) => value.into(),
            Entitlement::String(value) => value.into(),
            Entitlement::Array(values) => Self::Array(values.into_iter().map(Into::into).collect()),
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AppexMetadata {
    pub name: String,
    pub identifier: String,
    pub package: String,
    pub minimal_os_version: Option<String>,
    pub info_plist: String,
    pub entitlements: Option<Entitlements>,
}

#[derive(Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MacosMetadata {
    pub minimal_os_version: Option<String>,
    pub lipo: Option<bool>,
    pub icon: Option<String>,
    pub iconset: Option<String>,
    pub icns: Option<String>,
    pub info_plist: Option<String>,
    pub entitlements: Option<Entitlements>,
    pub hardened_runtime: Option<bool>,
    /// The certificate to sign with instead of ad-hoc, a stable one keeps the Keychain access and
    /// permissions of the app after a rebuild
    pub signing_identity: Option<String>,
    pub appex: Option<Vec<AppexMetadata>>,
}

#[derive(Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IosMetadata {
    pub info_plist: Option<String>,
    pub entitlements: Option<Entitlements>,
}

#[derive(Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WindowsMetadata {
    /// The logos of the MSIX
    pub assets: Option<String>,
    /// The name of the installed executable without `.exe`, the package name by default
    pub executable: Option<String>,
    /// An AppxManifest.xml that is merged into the generated one
    pub manifest: Option<String>,
    /// The icon of the executable, which is resource 1
    pub icon: Option<String>,
    /// More icons for the executable by their resource id
    #[serde(default)]
    pub icons: BTreeMap<String, String>,
    /// The dynamic libraries of other packages by their name, which go next to the executable
    #[serde(default)]
    pub libraries: BTreeMap<String, String>,
    /// The icon of the setup wizard, the icon of the executable by default
    pub nsis_icon: Option<String>,
    /// An NSIS script that replaces the generated one
    pub nsis_script: Option<String>,
    pub sandbox: Option<bool>,
    pub virtualization: Option<bool>,
    pub capabilities: Option<Vec<String>>,
    pub file_types: Option<Vec<FileTypeMetadata>>,
    pub shell_extension: Option<ShellExtensionMetadata>,
    pub windows_app_sdk: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShellExtensionMetadata {
    pub package: String,
    pub library: String,
    pub thumbnail_handler: Option<String>,
    pub preview_handler: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileTypeMetadata {
    pub name: String,
    pub extensions: Vec<String>,
    pub perceived_type: Option<String>,
    pub icon: Option<FileTypeIcon>,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum FileTypeIcon {
    Resource(u16),
    File(String),
}

#[derive(Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct JarMetadata {
    pub main_class: Option<String>,
    /// A MANIFEST.MF that replaces the generated one
    pub manifest: Option<String>,
    pub proguard_keep: Vec<String>,
    /// A file with more ProGuard rules
    pub proguard_rules: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct AndroidMetadata {
    pub min_sdk_version: u16,
    pub target_sdk_version: u16,
    /// An AndroidManifest.xml that is merged into the generated one of a native app
    pub manifest: Option<String>,
    pub main_activity: String,
    pub keystore_file: String,
    pub key_alias: String,
    pub keystore_password: String,
    pub key_password: String,
    pub resources_dir: Option<String>,
    pub assets_dir: Option<String>,
    pub proguard_keep: Vec<String>,
    /// A file with more ProGuard rules
    pub proguard_rules: Option<String>,
}

impl Default for AndroidMetadata {
    fn default() -> Self {
        Self {
            min_sdk_version: 26,
            target_sdk_version: 37,
            main_activity: ".MainActivity".to_string(),
            keystore_file: "keystore.jks".to_string(),
            key_alias: "android".to_string(),
            keystore_password: "android".to_string(),
            key_password: "android".to_string(),
            manifest: None,
            resources_dir: None,
            assets_dir: None,
            proguard_keep: Vec::new(),
            proguard_rules: None,
        }
    }
}

impl Manifest {
    pub(crate) fn android(&self) -> AndroidMetadata {
        let bundle = self.bundle.as_ref();
        bundle
            .and_then(|bundle| bundle.android.clone())
            .unwrap_or_default()
    }

    pub(crate) fn jar(&self) -> Option<&JarMetadata> {
        self.bundle.as_ref()?.jar.as_ref()
    }

    /// The bundle with a name and identifier
    pub(crate) fn app_bundle(&self) -> BundleMetadata {
        let mut bundle = self.bundle.clone().unwrap_or_default();
        let package = &self.package;
        if bundle.name.is_empty() {
            bundle.name.clone_from(&package.name);
        }
        if bundle.identifier.is_empty() {
            bundle.identifier = package
                .id
                .clone()
                .unwrap_or_else(|| format!("nl.bplaat.{}", package.name));
        }
        bundle
    }
}

// MARK: Library
#[derive(Default, Copy, Clone, PartialEq, Eq, Deserialize)]
pub(crate) enum LibraryType {
    #[default]
    #[serde(rename = "staticlib")]
    Static,
    #[serde(rename = "dylib")]
    Dynamic,
}

#[derive(Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Library {
    pub r#type: LibraryType,
}

// MARK: Build
#[derive(Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Build {
    // Platform specific
    pub macos: Option<Box<Build>>,
    pub ios: Option<Box<Build>>,
    pub android: Option<Box<Build>>,
    pub web: Option<Box<Build>>,
    pub windows: Option<Box<Build>>,
    pub linux: Option<Box<Build>>,

    pub asflags: String,
    pub cflags: String,
    pub ldflags: String,
    pub target: Option<String>,
    pub entry: Option<String>,
    pub javac_flags: String,
    /// Check Java code with Error Prone, enabled by default
    pub errorprone: Option<bool>,
    /// Check the nullness of Java code with NullAway in Error Prone, enabled by default
    pub nullaway: Option<bool>,
    pub kotlinc_flags: String,
    pub swiftc_flags: String,
    pub nasm_flags: String,
    pub classpath: Vec<String>,
}

impl Build {
    /// Uses the settings of the OS that the package is built for
    pub(crate) fn merge_os(&mut self, os: Os) {
        let build = match os {
            Os::Macos => self.macos.take(),
            Os::Ios => self.ios.take(),
            Os::Android => self.android.take(),
            Os::Web => self.web.take(),
            Os::Windows => self.windows.take(),
            Os::Linux => self.linux.take(),
        };
        if let Some(build) = build {
            self.merge(*build);
        }
    }

    fn merge(&mut self, other_build: Build) {
        if !other_build.asflags.is_empty() {
            self.asflags = other_build.asflags;
        }
        if !other_build.cflags.is_empty() {
            self.cflags = other_build.cflags;
        }
        if !other_build.ldflags.is_empty() {
            self.ldflags = other_build.ldflags;
        }
        if other_build.target.is_some() {
            self.target = other_build.target;
        }
        if other_build.entry.is_some() {
            self.entry = other_build.entry;
        }
        if !other_build.javac_flags.is_empty() {
            self.javac_flags = other_build.javac_flags;
        }
        if other_build.errorprone.is_some() {
            self.errorprone = other_build.errorprone;
        }
        if other_build.nullaway.is_some() {
            self.nullaway = other_build.nullaway;
        }
        if !other_build.kotlinc_flags.is_empty() {
            self.kotlinc_flags = other_build.kotlinc_flags;
        }
        if !other_build.swiftc_flags.is_empty() {
            self.swiftc_flags = other_build.swiftc_flags;
        }
        if !other_build.nasm_flags.is_empty() {
            self.nasm_flags = other_build.nasm_flags;
        }
        if !other_build.classpath.is_empty() {
            self.classpath = other_build.classpath;
        }
    }
}

// MARK: Dependencies
#[derive(Clone, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum Dependency {
    Path {
        path: String,
    },
    Git(GitDependency),
    Library {
        library: String,
    },
    PkgConfig {
        #[serde(rename = "pkg-config")]
        pkg_config: String,
    },
    Framework {
        framework: String,
    },
    Jar {
        jar: JarDependency,
    },
    Maven {
        maven: String,
    },
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct JarDependency {
    pub version: String,
    pub path: Option<String>,
    pub url: Option<String>,
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    const PACKAGE: &str = "[package]\nname = \"example-app\"\nversion = \"0.1.0\"\n";

    fn parse(source: &str) -> Result<Manifest, basic_toml::Error> {
        basic_toml::from_str(&format!("{PACKAGE}{source}"))
    }

    #[test]
    fn rejects_unknown_keys() {
        assert!(parse("").is_ok());
        for typo in [
            "[buidl]\n",
            "[build]\nclfags = \"-O3\"\n",
            "[bundle]\nidentifer = \"a.b\"\n",
            "[bundle.android]\nmin_sdk = 26\n",
            "[bundle.macos]\nicns_file = \"a\"\n",
            "[package.metadata.bundle]\n",
            "[dependencies]\na = { maven = \"a:b:1\", pth = \"../a\" }\n",
            "[dependencies]\na = { git = \"https://a.b/c\", brnch = \"main\" }\n",
        ] {
            assert!(parse(typo).is_err(), "{typo}");
        }
    }

    #[test]
    fn the_package_has_the_keys_of_a_cargo_package() {
        let source = "[package]\nname = \"app\"\nversion = \"1.0.0\"\ndescription = \"An app\"\n\
                      authors = [\"Bob\"]\nid = \"com.example.app\"\nlicense = \"MIT\"\n\
                      repository = \"https://example.com/app\"\n";
        let package = basic_toml::from_str::<Manifest>(source).unwrap().package;
        assert_eq!(package.description.as_deref(), Some("An app"));
        assert_eq!(package.license.as_deref(), Some("MIT"));
        assert_eq!(
            package.repository.as_deref(),
            Some("https://example.com/app")
        );
    }

    #[test]
    fn a_git_dependency_can_have_a_path() {
        let source = "[dependencies]\n\
                      a = { git = \"https://a.b/c\", tag = \"v1\", path = \"d\" }\n\
                      b = { path = \"../b\" }\n";
        let dependencies = parse(source).unwrap().dependencies;
        assert!(matches!(&dependencies["a"], Dependency::Git(git) if git.tag.is_some()));
        assert!(matches!(&dependencies["b"], Dependency::Path { .. }));
    }

    #[test]
    fn bundles_have_a_default_name_and_identifier() {
        let bundle = |source| parse(source).unwrap().app_bundle();
        assert_eq!(bundle("").name, "example-app");
        assert_eq!(bundle("").identifier, "nl.bplaat.example-app");
        assert_eq!(bundle("id = \"a.b\"\n").identifier, "a.b");
        let custom = bundle("id = \"a.b\"\n[bundle]\nname = \"App\"\nidentifier = \"c.d\"\n");
        assert_eq!(
            (custom.name, custom.identifier),
            ("App".into(), "c.d".into())
        );
    }

    #[test]
    fn entitlements_are_a_file_or_a_table() {
        let parse_entitlements = |source: &str| {
            let manifest = parse(&format!("[bundle.ios]\nentitlements{source}\n"));
            manifest.unwrap().app_bundle().ios.entitlements.unwrap()
        };
        assert!(matches!(
            parse_entitlements(" = \"a.plist\""),
            Entitlements::File(path) if path == "a.plist"
        ));
        let Entitlements::Table(table) =
            parse_entitlements(" = { a = true, b = \"text\", c = [\"d\", \"e\"] }")
        else {
            panic!("a table is not a file");
        };
        let expected = [
            ("a", plist::Value::from(true)),
            ("b", "text".into()),
            ("c", vec!["d".into(), "e".into()].into()),
        ];
        assert_eq!(
            plist::Dictionary::from_iter(table),
            plist::Dictionary::from_iter(expected)
        );
    }

    #[test]
    fn macos_icon_overrides_shared_icon() {
        let shared = "[bundle]\nicon = \"shared.icon\"\n";
        let bundle = parse(shared).unwrap().app_bundle();
        assert_eq!(bundle.macos_icon(), Some("shared.icon"));
        let source = format!("{shared}[bundle.macos]\nicon = \"macos.icon\"\n");
        let bundle = parse(&source).unwrap().app_bundle();
        assert_eq!(bundle.macos_icon(), Some("macos.icon"));
    }

    #[test]
    fn file_icon_resource_ids_fit_windows_resources() {
        for (id, is_valid) in [(-1, false), (2, true), (65536, false)] {
            let source = format!(
                "[bundle.windows]\n\
                 assets = \"assets\"\n\
                 file_types = [{{ name = \"Image\", extensions = [\"png\"], icon = {id} }}]\n"
            );
            assert_eq!(parse(&source).is_ok(), is_valid);
        }
    }

    #[test]
    fn uses_the_build_settings_of_the_target_os() {
        let source = "[build]\ncflags = \"-Dall\"\n[build.web]\ncflags = \"-Dweb\"\n";
        for (os, cflags) in [(Os::Web, "-Dweb"), (Os::Macos, "-Dall")] {
            let mut build = parse(source).unwrap().build;
            build.merge_os(os);
            assert_eq!(build.cflags, cflags);
        }
    }
}
