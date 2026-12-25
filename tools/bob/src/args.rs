/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env;
use std::fmt::{self, Display, Formatter};
use std::process::exit;

use crate::target::Target;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Subcommand {
    Build,
    Clean,
    CleanCache,
    Help,
    Run,
    Test,
    Version,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Profile {
    Debug,
    Release,
    Test,
}

impl Display for Profile {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        match self {
            Profile::Debug => write!(f, "debug"),
            Profile::Release => write!(f, "release"),
            Profile::Test => write!(f, "test"),
        }
    }
}

/// A platform to package an app for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Platform {
    Macos,
    Windows,
    Ios,
    Android,
    Web,
}

#[derive(Clone)]
pub(crate) struct Args {
    pub subcommand: Subcommand,
    pub manifest_dir: String,
    /// Empty for the default of the project
    pub target_dir: String,
    pub profile: Profile,
    pub target: Option<Target>,
    pub verbose: bool,
    pub thread_count: Option<usize>,
    pub clean_first: bool,
    pub show_time: bool,
    pub platform: Option<Platform>,
    pub device: Option<String>,
    pub zip: bool,
    pub dmg: bool,
    pub aab: bool,
    pub nsis: bool,
}

impl Args {
    pub(crate) fn is_run(&self) -> bool {
        self.subcommand == Subcommand::Run
    }

    fn set_platform(&mut self, platform: Platform) {
        if self
            .platform
            .replace(platform)
            .is_some_and(|other| other != platform)
        {
            eprintln!("Choose only one of --ios, --android or --web");
            exit(1);
        }
    }
}

impl Default for Args {
    fn default() -> Self {
        Args {
            subcommand: Subcommand::Help,
            manifest_dir: ".".to_string(),
            target_dir: String::new(),
            profile: Profile::Debug,
            target: None,
            verbose: false,
            thread_count: None,
            clean_first: false,
            show_time: false,
            platform: None,
            device: None,
            zip: false,
            dmg: false,
            aab: false,
            nsis: false,
        }
    }
}

pub(crate) fn parse_args() -> Args {
    let mut args = Args::default();
    let mut args_iter = env::args().skip(1);
    while let Some(arg) = args_iter.next() {
        match arg.as_str() {
            "clean" => args.subcommand = Subcommand::Clean,
            "clean-cache" => args.subcommand = Subcommand::CleanCache,
            "build" => args.subcommand = Subcommand::Build,
            "rebuild" => {
                args.subcommand = Subcommand::Build;
                args.clean_first = true;
            }
            "help" | "-h" | "--help" => args.subcommand = Subcommand::Help,
            "run" => args.subcommand = Subcommand::Run,
            "rerun" => {
                args.subcommand = Subcommand::Run;
                args.clean_first = true;
            }
            "test" => {
                args.subcommand = Subcommand::Test;
                args.profile = Profile::Test;
            }
            "retest" => {
                args.subcommand = Subcommand::Test;
                args.profile = Profile::Test;
                args.clean_first = true;
            }
            "version" | "--version" => args.subcommand = Subcommand::Version,
            "-C" | "--manifest-dir" => {
                args.manifest_dir = args_iter.next().expect("Invalid argument")
            }
            "-t" | "--time" => args.show_time = true,
            "-T" | "--target-dir" => {
                args.target_dir = args_iter.next().expect("Invalid argument");
            }
            "--target" => {
                let target = args_iter.next().expect("Invalid argument");
                args.target = Some(Target::parse(&target));
            }
            "-r" | "--release" => args.profile = Profile::Release,
            "-v" | "--verbose" => args.verbose = true,
            "-1" | "--single-threaded" => args.thread_count = Some(1),
            "-j" | "--jobs" | "--thread-count" => {
                args.thread_count = args_iter.next().and_then(|s| s.parse::<usize>().ok());
            }
            "--ios" => args.set_platform(Platform::Ios),
            "--android" => args.set_platform(Platform::Android),
            "--web" => args.set_platform(Platform::Web),
            "--device" => args.device = Some(args_iter.next().expect("Invalid argument")),
            "--zip" => args.zip = true,
            "--dmg" => args.dmg = true,
            "--aab" => args.aab = true,
            "--nsis" => args.nsis = true,
            _ => {
                eprintln!("Unknown argument: {arg}");
                exit(1);
            }
        }
    }
    args
}

pub(crate) fn subcommand_help() {
    println!(
        r"Usage: bob [SUBCOMMAND] [OPTIONS]

Options:
  -C <dir>, --manifest-dir              Change to directory <dir> before doing anything
  -T <dir>, --target-dir                Write artifacts to directory <dir>
  -r, --release                         Build artifacts in release mode
  -t, --time                            Show time taken for the build
  -v, --verbose                         Print verbose output
  --target <target>                     Build for the specified target (e.g., x86_64-unknown-linux-gnu)
  -1, --single-threaded                 Run tasks single threaded
  -j, --jobs, --thread-count <count>    Use <count> threads for building (default: number of available cores)

Options for apps:
  --ios                                 Build an iOS app for the simulator
  --android                             Build an Android APK
  --web                                 Build a static website
  --device <name-or-UDID>               Select the simulator for running with --ios
  --zip                                 Also create a zip archive of the macOS app
  --dmg                                 Also create a DMG installer of the macOS app
  --aab                                 Also create an Android App Bundle of a release Java or Kotlin app
  --nsis                                Build an NSIS setup wizard of a Windows app, for --target or x64"
    );

    println!(
        r"
Subcommands:
  clean                                 Remove build artifacts
  clean-cache                           Clean global bob cache
  build                                 Build the project
  rebuild                               Clean and build the project
  help                                  Print this help message
  run                                   Build and run the build artifact
  rerun                                 Clean, build and run the build artifact
  test                                  Build and run the unit tests
  retest                                Clean, build and run the unit tests
  version                               Print the version number"
    );
}
