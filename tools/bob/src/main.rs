/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::path::Path;
use std::process::exit;
use std::time::Instant;
use std::{env, fs};

use crate::args::{Platform, Profile, Subcommand, parse_args, subcommand_help};
use crate::bobje::{Bobje, read_manifest};
use crate::executor::ExecutorBuilder;
use crate::tasks::android::{detect_android, is_android_dir, run_android_apk};
use crate::tasks::cargo::{clean_crate, run_cargo};
use crate::tasks::cx::run_binary;
use crate::tasks::jvm::{detect_jar, detect_java_kotlin, run_jar, run_java_class, run_junit_tests};
use crate::utils::{cache_dir, canonicalize, format_bytes, index_files};

mod args;
mod artifacts;
mod bobje;
mod bundle;
mod command;
mod executor;
mod git;
mod log;
mod manifest;
mod target;
mod tasks;
mod utils;
mod xml;

// MARK: Subcommands
fn print_dir_remove_stats(path: &str) {
    let files = index_files(path);
    let total_size: u64 = files
        .iter()
        .map(|file| fs::metadata(file).expect("Can't read file metadata").len())
        .sum();
    println!(
        "Removed {} files, {} total",
        files.len(),
        format_bytes(total_size)
    );
}

fn subcommand_clean(target_dir: &str, print: bool) {
    if !Path::new(target_dir).exists() {
        if print {
            println!("Removed 0 files");
        }
        return;
    }

    if print {
        print_dir_remove_stats(target_dir);
    }
    fs::remove_dir_all(target_dir).expect("Can't remove target directory");
}

fn subcommand_clean_cache() {
    let cache_dir = cache_dir();
    if !Path::new(&cache_dir).exists() {
        println!("Removed 0 files");
        return;
    }

    print_dir_remove_stats(&cache_dir.display().to_string());
    fs::remove_dir_all(cache_dir).expect("Can't remove bob directory");
}

fn subcommand_version() {
    println!("bob v{}", env!("CARGO_PKG_VERSION"));
}

// MARK: Main
fn main() {
    #[cfg(windows)]
    {
        _ = enable_ansi_support::enable_ansi_support();
    }

    let start_time = Instant::now();

    let mut args = parse_args();
    if args.subcommand == Subcommand::CleanCache {
        subcommand_clean_cache();
        return;
    }
    if args.subcommand == Subcommand::Help {
        subcommand_help();
        return;
    }
    if args.subcommand == Subcommand::Version {
        subcommand_version();
        return;
    }

    // Find the bob.toml or Cargo.toml and change directory to its location
    let mut bob_dir = canonicalize(&args.manifest_dir).unwrap_or_else(|_| {
        eprintln!(
            "Can't find or access manifest directory: {}",
            args.manifest_dir
        );
        exit(1);
    });
    while !bob_dir.join("bob.toml").exists() && !bob_dir.join("Cargo.toml").exists() {
        if let Some(parent) = bob_dir.parent() {
            bob_dir = parent.to_path_buf();
        } else {
            eprintln!(
                "Can't find bob.toml or Cargo.toml in current or any parent directory (starting from {})",
                args.manifest_dir
            );
            exit(1);
        }
    }
    env::set_current_dir(bob_dir).expect("Failed to change working directory");

    // Read the .env file of the project, a missing file is fine but a broken one would silently leave
    // variables empty
    if let Err(err) = dotenvy::from_path(".env")
        && !err.not_found()
    {
        eprintln!("Can't read .env file: {err}");
        exit(1);
    }

    args.manifest_dir = ".".to_string();
    let (manifest, source_files, krate) = read_manifest(&args, ".", true, false);
    if args.target_dir.is_empty() {
        args.target_dir = krate
            .as_ref()
            .map_or("target", |krate| &krate.target_directory)
            .to_string();
    }

    // The target directory of a workspace is also for other projects
    let is_shared = krate.as_ref().is_some_and(|krate| krate.is_workspace);
    if is_shared && (args.clean_first || args.subcommand == Subcommand::Clean) {
        let bundle_dir = format!("{}/bundle/{}", args.target_dir, manifest.package.name);
        subcommand_clean(&bundle_dir, false);
        clean_crate(&manifest.package.name);
        args.clean_first = false;
    } else if args.subcommand == Subcommand::Clean {
        subcommand_clean(&args.target_dir, true);
    }
    if args.subcommand == Subcommand::Clean {
        return;
    }

    // Clean first if requested
    if args.clean_first {
        subcommand_clean(&args.target_dir, false);
    }

    // Check target directory
    if !Path::new(&args.target_dir).exists() {
        fs::create_dir_all(&args.target_dir).expect("Failed to create target directory");
    }

    // Java and Kotlin apps for Android are built completely by their tasks
    let is_java = detect_java_kotlin(&source_files);
    if is_java && args.platform == Some(Platform::Android) && is_android_dir(".") {
        args.platform = None;
    }
    if is_java && args.platform.is_some() {
        eprintln!("Java and Kotlin projects can only be packaged as a JAR or Android app");
        exit(1);
    }

    // Package a native app
    if !is_java && let Some(platform) = bundle::platform(&args, &manifest) {
        bundle::bundle(&args, &manifest, platform);
        return;
    }
    if args.device.is_some() || args.zip || args.dmg || args.nsis {
        eprintln!("--device, --zip, --dmg and --nsis are only for apps");
        exit(1);
    }
    if args.aab && !(is_java && is_android_dir(".") && args.profile == Profile::Release) {
        eprintln!("--aab is only for release builds of Android apps with Java or Kotlin");
        exit(1);
    }

    // A crate that only uses other crates doesn't need bob
    if krate.is_some() && manifest.dependencies.is_empty() {
        run_cargo(&args);
    }

    // Build main bobje
    let mut executor = ExecutorBuilder::new();
    let bobje = Bobje::new(&args, ".", &mut executor, true);
    let executor = executor.build(&format!("{}/bob.log", args.target_dir));

    executor.execute(args.verbose, args.thread_count);

    // Show time taken
    if executor.total_tasks() > 0 && args.show_time {
        println!(
            "[{}/{}] Execute time: {:.2?}",
            executor.total_tasks(),
            executor.total_tasks(),
            Instant::now().duration_since(start_time)
        );
    }

    // Run build artifact
    if args.subcommand == Subcommand::Run {
        if detect_jar(&bobje) {
            run_jar(&bobje);
        }
        if detect_android(&bobje) {
            run_android_apk(&bobje);
        }
        if bobje.is_native() {
            run_binary(&bobje);
        }
        if detect_java_kotlin(&bobje.source_files) {
            run_java_class(&bobje);
        }
        eprintln!("No build artifact to run");
    }

    // Run unit tests
    if args.subcommand == Subcommand::Test {
        if bobje.is_native() {
            run_binary(&bobje);
        }
        if detect_java_kotlin(&bobje.source_files) {
            run_junit_tests(&bobje);
        }
        eprintln!("No test artifact to run");
    }
}
