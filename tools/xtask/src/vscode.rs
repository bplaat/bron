/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};
use regex::{Captures, regex};
use serde::Serialize;
use serde_json::ser::PrettyFormatter;
use serde_json::{Serializer, Value, json};

use crate::Xtask;
use crate::checks::NIGHTLY;
use crate::metadata::platform_exclude_paths;
use crate::process::{capture, program_exists, run};

const EXTENSIONS: &str = include_str!("vscode/extensions.json");
const TASKS: &str = include_str!("vscode/tasks.json");

// Command line tools of VS Code and VSCodium, with the macOS apps that don't add them to the PATH
const EDITORS: &[&str] = cfg_select! {
    windows => &["code.cmd", "codium.cmd"],
    target_os = "macos" => &[
        "code",
        "codium",
        "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code",
        "/Applications/VSCodium.app/Contents/Resources/app/bin/codium",
    ],
    _ => &["code", "codium"],
};

impl Xtask {
    pub(crate) fn configure_vscode(&self) -> Result<()> {
        let directory = self.root.join(".vscode");
        fs::create_dir_all(&directory)
            .with_context(|| format!("failed to create {}", directory.display()))?;
        self.write_vscode_settings(&directory.join("settings.json"))?;
        let extensions_path = directory.join("extensions.json");
        write_if_missing(&extensions_path, EXTENSIONS)?;
        // The editor runs this task when it opens the folder, so only the first setup opens the editor
        let first_setup = write_if_missing(&directory.join("tasks.json"), TASKS)?;

        install_editor_tools()?;
        self.ensure_npm_deps()?;
        self.build_dprint_plugins()?;

        let Some(editor) = EDITORS.iter().find(|editor| program_exists(editor)) else {
            println!("VS Code not found, install it and run this task again to add the extensions");
            return Ok(());
        };
        install_extensions(editor, &read_json(&extensions_path)?)?;
        if first_setup {
            run(Command::new(editor).arg(&self.root))?;
        }
        Ok(())
    }

    fn write_vscode_settings(&self, path: &Path) -> Result<()> {
        let excludes = platform_exclude_paths(&self.cargo_metadata()?, self.os, &self.root)?;
        let mut settings = if path.exists() {
            read_json(path)?
        } else {
            json!({})
        };
        merge_json(&mut settings, workspace_settings(excludes));

        let mut output = Vec::new();
        let formatter = PrettyFormatter::with_indent(b"    ");
        settings.serialize(&mut Serializer::with_formatter(&mut output, formatter))?;
        output.push(b'\n');
        fs::write(path, output).with_context(|| format!("failed to write {}", path.display()))
    }
}

// Tools that rust-analyzer, the dprint extension and the dprint plugins need
fn install_editor_tools() -> Result<()> {
    run(Command::new("rustup").args(["component", "add", "rust-src"]))?;
    run(Command::new("rustup").args(["target", "add", "wasm32-unknown-unknown"]))?;
    let nightly = NIGHTLY.trim_start_matches('+');
    if capture(Command::new("rustup").args(["run", nightly, "rustfmt", "--version"])).is_err() {
        run(Command::new("rustup")
            .args(["toolchain", "add", nightly])
            .args(["--component", "rust-src", "--component", "rustfmt"]))?;
    }
    if !program_exists("dprint") {
        run(Command::new("cargo").args(["install", "--locked", "dprint"]))?;
    }
    Ok(())
}

fn install_extensions(editor: &str, extensions: &Value) -> Result<()> {
    let output = capture(Command::new(editor).arg("--list-extensions"))?;
    let missing = missing_extensions(extensions, &String::from_utf8_lossy(&output.stdout))?;
    for extension in missing {
        // A marketplace can lack an extension, the other ones still work
        if let Err(error) = run(Command::new(editor).args(["--install-extension", extension])) {
            println!("Skipped extension {extension}: {error}");
        }
    }
    Ok(())
}

fn missing_extensions<'a>(extensions: &'a Value, installed: &str) -> Result<Vec<&'a str>> {
    Ok(extensions["recommendations"]
        .as_array()
        .context("VS Code extensions.json has no recommendations")?
        .iter()
        .filter_map(Value::as_str)
        .filter(|extension| {
            !installed
                .lines()
                .any(|line| line.trim().eq_ignore_ascii_case(extension))
        })
        .collect())
}

fn write_if_missing(path: &Path, contents: &str) -> Result<bool> {
    if path.exists() {
        return Ok(false);
    }
    fs::write(path, contents).with_context(|| format!("failed to write {}", path.display()))?;
    Ok(true)
}

fn read_json(path: &Path) -> Result<Value> {
    let contents =
        fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    parse_json_with_comments(&contents)
        .with_context(|| format!("failed to parse {}", path.display()))
}

fn parse_json_with_comments(contents: &str) -> Result<Value, serde_json::Error> {
    let comments = regex!(r#"(?s)("(?:\\.|[^"\\])*")|//[^\r\n]*|/\*.*?\*/"#);
    let json = comments.replace_all(contents, |captures: &Captures<'_>| {
        captures
            .get(1)
            .map_or_else(String::new, |string| string.as_str().to_owned())
    });
    serde_json::from_str(&json)
}

const DPRINT_LANGUAGES: &[&str] = &[
    "css",
    "dockercompose",
    "dockerfile",
    "html",
    "javascript",
    "javascriptreact",
    "json",
    "jsonc",
    "markdown",
    "toml",
    "typescript",
    "typescriptreact",
    "xml",
    "yaml",
];
const CLANG_LANGUAGES: &[&str] = &["c", "cpp", "java", "objective-c", "objective-cpp"];
const XML_FILE_PATTERNS: [&str; 5] = ["*.entitlements", "*.manifest", "*.plist", "*.svg", "*.xaml"];

fn workspace_settings(rust_analyzer_excludes: impl IntoIterator<Item = String>) -> Value {
    let generated = json!({
        "**/.cache/**": true,
        "**/dist/**": true,
        "**/node_modules/**": true,
        "**/sqlite3/**": true,
        "**/target/**": true
    });
    let mut settings = json!({
        "editor.defaultFormatter": "dprint.dprint",
        "editor.formatOnSave": true,
        "files.watcherExclude": generated,
        "search.exclude": generated,
        "rust-analyzer.check.overrideCommand": ["cargo", "xtask", "check-editor"],
        "rust-analyzer.files.exclude": rust_analyzer_excludes.into_iter().collect::<Vec<_>>(),
        "rust-analyzer.rustfmt.extraArgs": [NIGHTLY]
    });
    for pattern in XML_FILE_PATTERNS {
        settings["files.associations"][pattern] = "xml".into();
    }
    // Language-specific user settings override general workspace defaults.
    for (languages, formatter) in [
        (DPRINT_LANGUAGES, "dprint.dprint"),
        (CLANG_LANGUAGES, "xaver.clang-format"),
        (&["rust"], "rust-lang.rust-analyzer"),
        (&["swift"], "swiftlang.swift-vscode"),
    ] {
        for language in languages {
            settings[format!("[{language}]")] = json!({
                "editor.defaultFormatter": formatter,
                "editor.formatOnSave": true
            });
        }
    }
    settings
}

// Merges objects recursively and replaces every other value
fn merge_json(target: &mut Value, source: Value) {
    match (target, source) {
        (Value::Object(target), Value::Object(source)) => {
            for (key, value) in source {
                merge_json(target.entry(key).or_insert(Value::Null), value);
            }
        }
        (target, source) => *target = source,
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_with_comments_is_parsed_without_changing_strings() -> Result<()> {
        let settings = parse_json_with_comments(
            r#"{
                // Line comment
                "url": "https://example.com/path/*-literal",
                /* Block comment */
                "enabled": true
            }"#,
        )?;
        assert_eq!(
            settings,
            json!({
                "url": "https://example.com/path/*-literal",
                "enabled": true
            })
        );
        Ok(())
    }

    #[test]
    fn workspace_settings_override_managed_and_keep_other_settings() {
        let mut settings = json!({
            "[html]": { "editor.defaultFormatter": "esbenp.prettier-vscode", "editor.tabSize": 4 },
            "[python]": { "editor.defaultFormatter": "example.formatter" },
            "[toml]": { "editor.formatOnSave": false },
            "editor.fontSize": 14,
            "files.associations": { "*.inc": "nasm" },
            "rust-analyzer.files.exclude": ["bin/old"]
        });
        merge_json(
            &mut settings,
            workspace_settings(["bin/current".to_owned()]),
        );

        assert_eq!(
            settings["[html]"],
            json!({
                "editor.defaultFormatter": "dprint.dprint",
                "editor.formatOnSave": true,
                "editor.tabSize": 4
            })
        );
        assert_eq!(settings["[toml]"]["editor.formatOnSave"], true);
        for (language, formatter) in [
            ("java", "xaver.clang-format"),
            ("rust", "rust-lang.rust-analyzer"),
            ("swift", "swiftlang.swift-vscode"),
            ("python", "example.formatter"),
        ] {
            assert_eq!(
                settings[format!("[{language}]")]["editor.defaultFormatter"],
                formatter
            );
        }
        assert_eq!(settings["editor.fontSize"], 14);
        assert_eq!(settings["files.associations"]["*.inc"], "nasm");
        assert_eq!(settings["files.associations"]["*.plist"], "xml");
        assert_eq!(
            settings["rust-analyzer.files.exclude"],
            json!(["bin/current"])
        );
    }

    #[test]
    fn missing_extensions_ignores_case_of_installed_extensions() -> Result<()> {
        let extensions = json!({ "recommendations": ["EditorConfig.EditorConfig", "a.b"] });
        assert_eq!(
            missing_extensions(&extensions, "editorconfig.editorconfig\r\na.bc\r\n")?,
            ["a.b"]
        );
        Ok(())
    }

    #[test]
    fn templates_are_valid_and_keep_existing_files() -> Result<()> {
        assert!(!missing_extensions(&serde_json::from_str(EXTENSIONS)?, "")?.is_empty());
        serde_json::from_str::<Value>(TASKS)?;

        let temp = tempfile::tempdir()?;
        let path = temp.path().join("tasks.json");
        assert!(write_if_missing(&path, TASKS)?);
        fs::write(&path, "{}")?;
        assert!(!write_if_missing(&path, TASKS)?);
        assert_eq!(read_json(&path)?, json!({}));
        Ok(())
    }
}
