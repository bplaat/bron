/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Packages native programs as apps. The programs are built like all others, in any language, so
//! each platform only has to put them in the right layout.

use std::path::Path;
use std::process::exit;

use crate::args::{Args, Platform, Profile, Subcommand};
use crate::bobje::Bobje;
use crate::executor::ExecutorBuilder;
use crate::manifest::{BundleMetadata, Manifest};
use crate::target::{Os, Target};
use crate::tasks::cx::NativeLinks;

mod android;
pub(crate) mod apple;
pub(crate) mod assets;
mod support;
mod web;
pub(crate) mod windows;

pub(crate) struct App<'a> {
    pub args: &'a Args,
    pub version: &'a str,
    pub authors: &'a [String],
    pub description: Option<&'a str>,
    pub repository: Option<&'a str>,
    /// The name of the package, the bundle has the name of the app
    pub package: &'a str,
    pub bundle: BundleMetadata,
    /// The directory for the app and its intermediate files
    pub dir: String,
    /// The program for each target
    pub binaries: Vec<Binary>,
}

/// A program or library with the dynamic libraries that it needs
pub(crate) struct Binary {
    pub target: Option<Target>,
    pub path: String,
    pub libraries: Vec<String>,
}

impl Binary {
    fn new(bobje: &Bobje, path: String) -> Self {
        Self {
            target: bobje.target.clone(),
            path,
            libraries: NativeLinks::new(bobje)
                .dynamic_libraries()
                .cloned()
                .collect(),
        }
    }

    /// Adds the build of a program
    fn build(
        args: &Args,
        dir: &str,
        target: Option<Target>,
        executor: &mut ExecutorBuilder,
    ) -> Self {
        let args = Args {
            target,
            ..args.clone()
        };
        let bobje = Bobje::new(&args, dir, executor, true);
        if !bobje.is_native() || !bobje.r#type.is_binary() {
            eprintln!("{} is not a program that can be packaged", bobje.name);
            exit(1);
        }
        Self::new(&bobje, bobje.binary_path())
    }
}

/// The platform to package an app for. Without an option that is the computer itself, but Windows
/// can't run a package without installing it.
pub(crate) fn platform(args: &Args, manifest: &Manifest) -> Option<Platform> {
    if args.platform.is_some() {
        return args.platform;
    }
    if args.nsis {
        return Some(Platform::Windows);
    }
    // A project with its own target isn't for this computer
    let is_app = manifest.bundle.as_ref().is_some_and(|bundle| {
        bundle.jar.is_none()
            && manifest.library.is_none()
            && args.target.is_none()
            && manifest.build.target.is_none()
    });
    match args.subcommand {
        Subcommand::Build | Subcommand::Run if is_app && Os::HOST == Os::Macos => {
            Some(Platform::Macos)
        }
        Subcommand::Build
            if is_app
                && Os::HOST == Os::Windows
                && args.profile == Profile::Release
                && manifest
                    .bundle
                    .as_ref()
                    .is_some_and(|bundle| bundle.windows.is_some()) =>
        {
            Some(Platform::Windows)
        }
        _ => None,
    }
}

/// Builds and packages the app in the current directory, and runs it when asked
pub(crate) fn bundle(args: &Args, manifest: &Manifest, platform: Platform) {
    check_args(args, platform);
    let args = &Args {
        platform: Some(platform),
        // These packages are only for distribution
        profile: match platform {
            Platform::Web | Platform::Windows => Profile::Release,
            _ => args.profile,
        },
        ..args.clone()
    };
    let bundle = manifest.app_bundle();
    support::check_file_name(&bundle.name, "The bundle name");
    println!("Bundling {} v{}", bundle.name, manifest.package.version);
    let mut app = App {
        args,
        version: &manifest.package.version,
        authors: &manifest.package.authors,
        description: manifest.package.description.as_deref(),
        repository: manifest.package.repository.as_deref(),
        package: &manifest.package.name,
        dir: format!("{}/bundle/{}", args.target_dir, manifest.package.name),
        bundle,
        binaries: Vec::new(),
    };

    let targets = match platform {
        Platform::Macos => app.macos_targets(),
        Platform::Ios => vec![Some(Target::new("aarch64-apple-ios-sim", IOS_VERSION))],
        Platform::Android => android::targets(&app),
        Platform::Web => vec![Some(Target::parse("wasm32-unknown-unknown"))],
        // A setup wizard has one program, MSIX bundles one for each architecture
        Platform::Windows if args.nsis => vec![Some(args.target.clone().unwrap_or_else(|| {
            Target::parse(
                manifest
                    .build
                    .target
                    .as_deref()
                    .unwrap_or("x86_64-pc-windows-msvc"),
            )
        }))],
        Platform::Windows => ["x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"]
            .map(|triple| Some(Target::parse(triple)))
            .to_vec(),
    };
    let mut executor = ExecutorBuilder::new();
    app.binaries = targets
        .into_iter()
        .map(|target| Binary::build(args, ".", target, &mut executor))
        .collect();
    match platform {
        Platform::Macos => {
            let extensions = apple::macos::prepare(&app, &mut executor);
            execute(args, executor);
            apple::macos::bundle(&app, &extensions);
        }
        Platform::Ios => {
            apple::ios::prepare(&app, &mut executor);
            execute(args, executor);
            apple::ios::bundle(&app);
        }
        Platform::Windows => {
            let extensions = windows::prepare(&app, &mut executor);
            execute(args, executor);
            if args.nsis {
                windows::nsis::bundle(&app, &extensions);
            } else {
                windows::bundle(&app, &extensions);
            }
        }
        Platform::Android => {
            execute(args, executor);
            android::bundle(&app);
        }
        Platform::Web => {
            execute(args, executor);
            web::bundle(&app);
        }
    }
}

/// The lowest iOS version that apps support
const IOS_VERSION: &str = "15.0";

fn check_args(args: &Args, platform: Platform) {
    let error = if platform == Platform::Ios && Os::HOST != Os::Macos {
        "iOS apps can only be built on macOS with Xcode"
    } else if platform == Platform::Android && Os::HOST == Os::Windows {
        "Android apps can only be built on macOS and Linux"
    } else if args.subcommand == Subcommand::Test {
        "Tests can only be run on the computer itself"
    } else if platform == Platform::Web && args.is_run() {
        "Web apps can't be run, build them and serve their directory over HTTP"
    } else if (args.zip || args.dmg) && platform != Platform::Macos {
        "--zip and --dmg are only supported for macOS apps"
    } else if args.aab {
        "--aab is only supported for Android apps with Java or Kotlin"
    } else if args.device.is_some() && !(platform == Platform::Ios && args.is_run()) {
        "--device is only supported for running with --ios"
    } else if args.nsis && (platform != Platform::Windows || args.is_run()) {
        "--nsis is only supported for building Windows apps"
    } else if args.nsis
        && args
            .target
            .as_ref()
            .is_some_and(|target| target.os() != Os::Windows)
    {
        "--nsis needs a Windows target"
    } else if args.target.is_some() && !args.nsis {
        "--target can't be used for apps, a platform has its own targets, except with --nsis"
    } else {
        return;
    };
    eprintln!("{error}");
    exit(1);
}

fn execute(args: &Args, executor: ExecutorBuilder) {
    executor
        .build(&format!("{}/bob.log", args.target_dir))
        .execute(args.verbose, args.thread_count);
}

impl App<'_> {
    /// A release is universal, but running it only needs this computer
    fn macos_targets(&self) -> Vec<Option<Target>> {
        let args = self.args;
        if args.profile != Profile::Release || (args.is_run() && !args.zip && !args.dmg) {
            return vec![None];
        }
        let version = self.bundle.macos.minimal_os_version();
        let triples = ["x86_64-apple-darwin", "aarch64-apple-darwin"];
        triples
            .into_iter()
            .filter(|triple| {
                self.bundle.macos.lipo.unwrap_or(true) || triple.starts_with(std::env::consts::ARCH)
            })
            .map(|triple| Some(Target::new(triple, version)))
            .collect()
    }

    /// A path in the project
    fn path(&self, path: &str) -> String {
        Path::new(&self.args.manifest_dir)
            .join(path)
            .display()
            .to_string()
    }
}
