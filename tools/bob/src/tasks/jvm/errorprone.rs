/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Checks Java code with Error Prone and NullAway, which run as a plugin of javac.

use std::collections::BTreeSet;

use super::maven::{self, Coordinate};
use super::{CLASSPATH_SEPARATOR, get_module_name, jdk_bin};
use crate::Bobje;
use crate::command::Cmd;
use crate::utils::write_file_when_different;

const ERROR_PRONE: &str = "com.google.errorprone:error_prone_core:2.53.0";
const NULLAWAY: &str = "com.uber.nullaway:nullaway:0.14.4";

/// The internals of javac that Error Prone uses
const JAVAC_EXPORTS: [&str; 8] = [
    "api",
    "file",
    "main",
    "model",
    "parser",
    "processing",
    "tree",
    "util",
];
const JAVAC_OPENS: [&str; 2] = ["code", "comp"];

/// A javac command that runs Error Prone, and the file with its arguments
pub(super) struct ErrorProne {
    pub javac: Cmd,
    pub args_path: String,
}

impl ErrorProne {
    /// Returns `None` when the package disables Error Prone
    pub(super) fn new(bobje: &Bobje) -> Option<Self> {
        let build = &bobje.manifest.build;
        if !build.errorprone.unwrap_or(true) {
            return None;
        }
        let nullaway = build.nullaway.unwrap_or(true);

        let mut plugins = vec![ERROR_PRONE];
        if nullaway {
            plugins.push(NULLAWAY);
        }
        let roots = plugins
            .into_iter()
            .map(|plugin| Coordinate::parse(plugin).expect("valid coordinate"))
            .collect::<Vec<_>>();
        let processor_path = maven::resolve(&roots)
            .into_iter()
            .filter_map(|artifact| artifact.jar)
            .collect::<Vec<_>>()
            .join(CLASSPATH_SEPARATOR);

        let args = vec![
            "-XDcompilePolicy=simple".to_string(),
            "--should-stop=ifError=FLOW".to_string(),
            // JDK 21 only reads the type annotations of class files with this flag
            "-XDaddTypeAnnotationsToSymbol=true".to_string(),
            "-proc:none".to_string(),
            "-processorpath".to_string(),
            processor_path,
            plugin_arg(&bobje.source_files, nullaway),
        ];
        let args_path = format!("{}/{}-errorprone.args", bobje.out_dir(), bobje.name);
        write_file_when_different(&args_path, &args_file(&args))
            .expect("Can't write Error Prone arguments");

        let mut javac = Cmd::new(jdk_bin("javac"));
        for (flag, packages) in [
            ("add-exports", JAVAC_EXPORTS.as_slice()),
            ("add-opens", JAVAC_OPENS.as_slice()),
        ] {
            javac = javac.args(packages.iter().map(|package| {
                format!("-J--{flag}=jdk.compiler/com.sun.tools.javac.{package}=ALL-UNNAMED")
            }));
        }
        Some(Self {
            javac: javac.arg(format!("@{args_path}")),
            args_path,
        })
    }
}

fn plugin_arg(source_files: &[String], nullaway: bool) -> String {
    let mut plugin = [
        "-Xplugin:ErrorProne",
        "-XepExcludedPaths:.*/R[.]java",
        "-Xep:Varifier:ERROR",
    ]
    .join(" ");
    if nullaway {
        let packages = source_files
            .iter()
            .filter(|path| path.ends_with(".java"))
            .map(|path| get_module_name(path))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(",");
        plugin.push_str(&format!(
            " -Xep:NullAway:ERROR -Xep:RequireExplicitNullMarking:OFF \
            -XepOpt:NullAway:AnnotatedPackages={packages} \
            -XepOpt:NullAway:JSpecifyMode=true"
        ));
    }
    plugin
}

/// Quotes the arguments for a javac argument file, where a backslash is an escape
fn args_file(args: &[String]) -> String {
    args.iter()
        .map(|arg| format!("\"{}\"\n", arg.replace('\\', "\\\\")))
        .collect()
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_the_nullness_of_each_java_package_once() {
        let source_files = [
            "./src/com/example/Main.java",
            "./src/com/example/Other.java",
            "./src/com/example/models/Person.java",
            "./src/com/kotlin/Main.kt",
        ]
        .map(str::to_string);
        assert!(
            plugin_arg(&source_files, true)
                .contains("AnnotatedPackages=com.example,com.example.models ")
        );
        // Error Prone rejects the checks of NullAway when it isn't loaded
        assert!(!plugin_arg(&source_files, false).contains("Null"));
    }

    #[test]
    fn quotes_arguments_with_spaces_and_backslashes() {
        let args = ["-processorpath", r"C:\Users\A B\a.jar"].map(str::to_string);
        assert_eq!(
            args_file(&args),
            "\"-processorpath\"\n\"C:\\\\Users\\\\A B\\\\a.jar\"\n"
        );
    }
}
