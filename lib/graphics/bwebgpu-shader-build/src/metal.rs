/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::{env, fs};

use crate::Result;
use crate::output::write_if_changed;

pub(crate) fn compile(source: &Path, air: &Path, library: &Path, target: &str) -> Result<()> {
    let directory = air.parent().expect("Metal AIR path has a parent");
    let temporary = tempfile::Builder::new()
        .prefix(".metal-")
        .tempdir_in(directory)
        .map_err(|e| format!("{}: create temporary directory: {e}", directory.display()))?;
    let temporary_air = temporary.path().join("shader.air");
    let temporary_library = temporary.path().join("shader.metallib");
    let mut compiler = Command::new("xcrun");
    let ios = target == "ios";
    let simulator = env::var("TARGET")
        .is_ok_and(|target| target.ends_with("-sim") || target.starts_with("x86_64-"));
    let sdk = if ios {
        if simulator {
            "iphonesimulator"
        } else {
            "iphoneos"
        }
    } else {
        "macosx"
    };
    compiler.args([
        "-sdk",
        sdk,
        "metal",
        if ios {
            "-std=ios-metal2.1"
        } else {
            "-std=macos-metal2.1"
        },
    ]);
    let deployment = if ios {
        env::var_os("IPHONEOS_DEPLOYMENT_TARGET")
    } else {
        Some(env::var_os("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|| OsString::from("11.0")))
    };
    if let Some(target) = deployment {
        let mut argument = OsString::from(if ios {
            if simulator {
                "-mios-simulator-version-min="
            } else {
                "-miphoneos-version-min="
            }
        } else {
            "-mmacosx-version-min="
        });
        argument.push(target);
        compiler.arg(argument);
    }
    compiler.arg("-c").arg(source).arg("-o").arg(&temporary_air);
    run(&mut compiler, "Metal AIR compilation")?;
    run(
        Command::new("xcrun")
            .args(["-sdk", sdk, "metallib"])
            .arg(&temporary_air)
            .arg("-o")
            .arg(&temporary_library),
        "Metal library linking",
    )?;
    let air_bytes = fs::read(&temporary_air)
        .map_err(|e| format!("{}: read compiled AIR: {e}", temporary_air.display()))?;
    let library_bytes = fs::read(&temporary_library).map_err(|e| {
        format!(
            "{}: read compiled Metal library: {e}",
            temporary_library.display()
        )
    })?;
    write_if_changed(air, &air_bytes)?;
    write_if_changed(library, &library_bytes)
}

fn run(command: &mut Command, operation: &str) -> Result<()> {
    let output = command.output().map_err(|e| {
        format!(
            "{operation}: failed to start {:?}: {e}",
            command.get_program()
        )
    })?;
    if output.status.success() {
        return Ok(());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let diagnostics = [stdout.trim(), stderr.trim()]
        .into_iter()
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    Err(format!("{operation} failed:\n{diagnostics}").into())
}
