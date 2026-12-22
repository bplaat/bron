/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::Os;
use crate::utils::{normalize_path, relative_slash};

pub(crate) struct InstallableApp {
    pub(crate) package: String,
    pub(crate) directory: PathBuf,
    pub(crate) name: String,
    pub(crate) bundle_name: String,
    pub(crate) identifier: String,
    /// Has a [package.metadata.bob.bundle.ios] table
    pub(crate) ios: bool,
    /// Has a [package.metadata.bob.bundle.android] table
    pub(crate) android: bool,
}

pub(crate) fn packages(metadata: &Value) -> Result<&[Value]> {
    metadata
        .get("packages")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .context("cargo metadata has no packages")
}

fn package_names(metadata: &Value, filter: impl Fn(&Value) -> bool) -> BTreeSet<String> {
    packages(metadata)
        .unwrap_or_default()
        .iter()
        .filter(|package| filter(package))
        .filter_map(|package| {
            package
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect()
}

pub(crate) fn platform_excludes(metadata: &Value, os: Os) -> BTreeSet<String> {
    package_names(metadata, |package| !supports_os(package, os))
}

/// Packages without a target that cargo can doc test, such as cdylib-only libraries
pub(crate) fn doctest_excludes(metadata: &Value) -> BTreeSet<String> {
    package_names(metadata, |package| {
        !package
            .get("targets")
            .and_then(Value::as_array)
            .is_some_and(|targets| {
                targets
                    .iter()
                    .any(|target| target.get("doctest").and_then(Value::as_bool) == Some(true))
            })
    })
}

pub(crate) fn platform_exclude_paths(
    metadata: &Value,
    os: Os,
    root: &Path,
) -> Result<BTreeSet<String>> {
    packages(metadata)?
        .iter()
        .filter(|package| !supports_os(package, os))
        .map(|package| {
            let manifest = package
                .get("manifest_path")
                .and_then(Value::as_str)
                .context("Cargo package has no manifest path")?;
            let directory = normalize_path(Path::new(manifest), root)
                .parent()
                .context("Cargo package manifest has no parent directory")?
                .to_owned();
            Ok(relative_slash(root, &directory))
        })
        .collect()
}

/// An app with a [package.metadata.bob.bundle.web] table, which the pages run in the browser.
pub(crate) struct WebApp {
    pub(crate) description: String,
    pub(crate) package: String,
    pub(crate) directory: PathBuf,
    pub(crate) bundle_name: String,
}

pub(crate) fn web_apps(metadata: &Value) -> Result<Vec<WebApp>> {
    packages(metadata)?
        .iter()
        .filter_map(|package| {
            let bundle = package.pointer("/metadata/bob/bundle")?;
            bundle.get("web")?;
            Some((package, bundle))
        })
        .map(|(package, bundle)| {
            let name = package
                .get("name")
                .and_then(Value::as_str)
                .context("Cargo package has no name")?;
            let manifest = package
                .get("manifest_path")
                .and_then(Value::as_str)
                .context("Cargo package has no manifest path")?;
            Ok(WebApp {
                description: package["description"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                package: name.to_owned(),
                directory: Path::new(manifest)
                    .parent()
                    .context("Cargo manifest has no parent directory")?
                    .to_path_buf(),
                bundle_name: bundle
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(name)
                    .to_owned(),
            })
        })
        .collect()
}

pub(crate) fn supports_os(package: &Value, os: Os) -> bool {
    package
        .pointer("/metadata/platforms")
        .and_then(Value::as_array)
        .is_none_or(|platforms| {
            platforms
                .iter()
                .any(|platform| platform.as_str() == Some(os.name()))
        })
}

pub(crate) fn add_excludes(command: &mut Command, excludes: &BTreeSet<String>) {
    for package in excludes {
        command.args(["--exclude", package]);
    }
}

/// The features of a package other than `default` and its swap feature, qualified with the
/// package name so the features of several packages can go in one `--features` argument.
pub(crate) fn features_without_swap(
    metadata: &Value,
    package_name: &str,
    swap_feature: &str,
) -> Result<Vec<String>> {
    let package = packages(metadata)?
        .iter()
        .find(|package| package.get("name").and_then(Value::as_str) == Some(package_name))
        .with_context(|| format!("package not found in cargo metadata: {package_name}"))?;
    let features = package
        .get("features")
        .and_then(Value::as_object)
        .context("Cargo package has no features object")?;
    Ok(features
        .keys()
        .filter(|feature| feature.as_str() != "default" && feature.as_str() != swap_feature)
        .map(|feature| format!("{package_name}/{feature}"))
        .collect())
}

/// The `--features` argument for the features, if there are any.
pub(crate) fn features_args(features: &[String]) -> Vec<String> {
    if features.is_empty() {
        Vec::new()
    } else {
        vec!["--features".to_owned(), features.join(",")]
    }
}

pub(crate) fn has_target_kind(package: &Value, kinds: &[&str]) -> bool {
    package
        .get("targets")
        .and_then(Value::as_array)
        .is_some_and(|targets| {
            targets.iter().any(|target| {
                target
                    .get("kind")
                    .and_then(Value::as_array)
                    .is_some_and(|target_kinds| {
                        target_kinds
                            .iter()
                            .filter_map(Value::as_str)
                            .any(|kind| kinds.contains(&kind))
                    })
            })
        })
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::env;

    use serde_json::json;

    use super::*;

    #[test]
    fn platform_support_defaults_to_every_os() {
        let package = json!({ "metadata": {} });
        assert!(supports_os(&package, Os::Linux));
        assert!(supports_os(&package, Os::Macos));
        assert!(supports_os(&package, Os::Windows));
    }

    #[test]
    fn platform_support_uses_cargo_metadata() {
        let package = json!({ "metadata": { "platforms": ["linux", "windows"] } });
        assert!(supports_os(&package, Os::Linux));
        assert!(!supports_os(&package, Os::Macos));
        assert!(supports_os(&package, Os::Windows));
    }

    #[test]
    fn backend_swap_feature_is_excluded() -> Result<()> {
        let metadata = json!({
            "packages": [{
                "name": "example",
                "features": {
                    "default": [],
                    "bundled": [],
                    "jiff": [],
                    "uuid": []
                }
            }]
        });
        assert_eq!(
            features_without_swap(&metadata, "example", "bundled")?,
            ["example/jiff", "example/uuid"]
        );
        assert_eq!(
            features_args(&features_without_swap(&metadata, "example", "bundled")?),
            ["--features", "example/jiff,example/uuid"]
        );
        Ok(())
    }

    #[test]
    fn backend_swap_can_leave_no_features() -> Result<()> {
        let metadata = json!({
            "packages": [{
                "name": "example",
                "features": { "default": [], "vendored": [] }
            }]
        });
        assert!(features_without_swap(&metadata, "example", "vendored")?.is_empty());
        assert!(features_args(&[]).is_empty());
        Ok(())
    }

    #[test]
    fn platform_excludes_lists_unsupported_packages() {
        let metadata = json!({
            "packages": [
                { "name": "everywhere", "metadata": {} },
                { "name": "unix-only", "metadata": { "platforms": ["linux", "macos"] } },
                { "name": "win-only", "metadata": { "platforms": ["windows"] } }
            ]
        });
        let excludes = platform_excludes(&metadata, Os::Windows);
        assert!(excludes.contains("unix-only"));
        assert!(!excludes.contains("everywhere"));
        assert!(!excludes.contains("win-only"));
    }

    #[test]
    fn platform_exclude_paths_lists_unsupported_package_directories() -> Result<()> {
        let root = env::temp_dir().join("workspace");
        let metadata = json!({
            "packages": [
                {
                    "manifest_path": root.join("bin/macos-app/Cargo.toml"),
                    "metadata": { "platforms": ["macos"] }
                },
                {
                    "manifest_path": "bin/windows-app/Cargo.toml",
                    "metadata": { "platforms": ["windows"] }
                }
            ]
        });
        assert_eq!(
            platform_exclude_paths(&metadata, Os::Linux, &root)?,
            ["bin/macos-app".to_owned(), "bin/windows-app".to_owned()]
                .into_iter()
                .collect()
        );
        Ok(())
    }

    #[test]
    fn doctest_excludes_lists_packages_without_doc_tests() {
        let metadata = json!({
            "packages": [
                { "name": "library", "targets": [{ "kind": ["lib"], "doctest": true }] },
                { "name": "plugin", "targets": [{ "kind": ["cdylib"], "doctest": false }] },
                { "name": "tool", "targets": [{ "kind": ["bin"], "doctest": false }] }
            ]
        });
        assert_eq!(
            doctest_excludes(&metadata),
            ["plugin".to_owned(), "tool".to_owned()].into()
        );
    }

    #[test]
    fn web_apps_include_libraries_and_binaries_with_web_metadata() -> Result<()> {
        let metadata = json!({"packages": [
            {"name": "native", "metadata": {"bob": {"bundle": {"android": {}}}}},
            {"name": "demo", "manifest_path": "demo/Cargo.toml", "targets": [{"kind": ["cdylib"]}],
             "metadata": {"bob": {"bundle": {"name": "Demo", "web": {"public_dir": "public"}}}}},
            {"name": "game", "manifest_path": "game/Cargo.toml", "targets": [{"kind": ["bin"]}],
             "description": "A game", "metadata": {"bob": {"bundle": {"web": {}}}}}
        ]});
        let apps = web_apps(&metadata)?;
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].bundle_name, "Demo");
        assert_eq!(apps[1].bundle_name, "game");
        assert_eq!(apps[1].description, "A game");
        Ok(())
    }

    #[test]
    fn packages_errors_when_absent() {
        assert!(packages(&json!({})).is_err());
    }

    #[test]
    fn add_excludes_appends_flags_in_order() {
        let mut command = Command::new("cargo");
        let excludes = ["alpha".to_owned(), "beta".to_owned()]
            .into_iter()
            .collect::<BTreeSet<_>>();
        add_excludes(&mut command, &excludes);
        let args = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(args, ["--exclude", "alpha", "--exclude", "beta"]);
    }

    #[test]
    fn has_target_kind_matches_any_requested_kind() {
        let package = json!({ "targets": [{ "kind": ["bin"] }, { "kind": ["proc-macro"] }] });
        assert!(has_target_kind(&package, &["lib", "proc-macro"]));
        assert!(has_target_kind(&package, &["bin"]));
        assert!(!has_target_kind(&package, &["lib"]));
        assert!(!has_target_kind(&json!({}), &["bin"]));
    }
}
