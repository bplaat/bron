/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::checks::{NIGHTLY, host_target};
use crate::metadata::{packages, platform_excludes};
use crate::process::run;
use crate::{Os, Xtask};

/// SanitizerCoverage counters that guide the libfuzzer-sys replacement
const COVERAGE_FLAGS: &str = "-Cpasses=sancov-module -Cllvm-args=-sanitizer-coverage-level=3 \
                              -Cllvm-args=-sanitizer-coverage-inline-8bit-counters";

impl Xtask {
    /// Fuzz every fuzz target, or those of one package, for `seconds` each.
    pub(crate) fn fuzz(&self, package: Option<&str>, seconds: Option<&str>) -> Result<()> {
        let seconds: u64 = seconds
            .unwrap_or("60")
            .parse()
            .context("fuzz seconds must be a number")?;
        let metadata = self.cargo_metadata()?;
        let excludes = platform_excludes(&metadata, self.os);
        let targets = fuzz_targets(&metadata)?
            .into_iter()
            .filter(|target| package.is_none_or(|package| package == target.package))
            .filter(|target| !excludes.contains(&target.package))
            .collect::<Vec<_>>();
        if targets.is_empty() {
            bail!("no fuzz targets found");
        }

        // The address sanitizer needs nightly and isn't supported with MSVC
        let sanitize = self.os != Os::Windows;
        let toolchain = if sanitize { NIGHTLY } else { "+stable" };
        let target = host_target(toolchain)?;
        let seed = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let mut failures = Vec::new();
        for FuzzTarget {
            package,
            test,
            features,
        } in targets
        {
            println!("Fuzzing {package} {test} for {seconds}s...");
            let mut command = Command::new("cargo");
            command.env(
                "RUSTFLAGS",
                if sanitize {
                    format!("{COVERAGE_FLAGS} -Zsanitizer=address")
                } else {
                    COVERAGE_FLAGS.to_owned()
                },
            );
            command.env("ASAN_OPTIONS", "detect_leaks=0");
            command.args([
                toolchain,
                "test",
                "--profile",
                "fuzz",
                "--locked",
                "-p",
                &package,
            ]);
            command.args(["--test", &test, "--target", &target]);
            if !features.is_empty() {
                command.args(["--features", &features.join(",")]);
            }
            command.args(["--target-dir", "target/fuzz"]);
            command.args([
                "--",
                &format!("-max_total_time={seconds}"),
                &format!("-seed={seed}"),
            ]);
            // Keep fuzzing the other targets, the failing input is saved
            if run(&mut command).is_err() {
                failures.push(format!("{package} {test}"));
            }
        }
        if !failures.is_empty() {
            bail!("fuzzing found failing inputs in: {}", failures.join(", "));
        }
        Ok(())
    }
}

struct FuzzTarget {
    package: String,
    test: String,
    /// The features the test target requires
    features: Vec<String>,
}

/// The test targets in the fuzz folders of the packages
fn fuzz_targets(metadata: &Value) -> Result<Vec<FuzzTarget>> {
    let mut targets = Vec::new();
    for package in packages(metadata)? {
        let (Some(name), Some(manifest)) = (
            package.get("name").and_then(Value::as_str),
            package.get("manifest_path").and_then(Value::as_str),
        ) else {
            continue;
        };
        let fuzz_dir = Path::new(manifest)
            .parent()
            .context("Cargo package has no manifest directory")?
            .join("fuzz");
        for target in package
            .get("targets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let is_test = target
                .get("kind")
                .and_then(Value::as_array)
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "test"));
            let in_fuzz_dir = target
                .get("src_path")
                .and_then(Value::as_str)
                .is_some_and(|path| Path::new(path).starts_with(&fuzz_dir));
            if is_test
                && in_fuzz_dir
                && let Some(test) = target.get("name").and_then(Value::as_str)
            {
                let features = target
                    .get("required-features")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                targets.push(FuzzTarget {
                    package: name.to_owned(),
                    test: test.to_owned(),
                    features,
                });
            }
        }
    }
    Ok(targets)
}
