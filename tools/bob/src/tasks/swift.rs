/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Swift code for Apple platforms. All files of a package are compiled to one object file, which is
//! linked just like the ones of C.

use std::path::Path;
use std::process::exit;

use crate::args::Profile;
use crate::bobje::Bobje;
use crate::command::{Cmd, split_flags};
use crate::executor::ExecutorBuilder;
use crate::target::Os;
use crate::tasks::cx::{dependency_headers, sdk_path, xcrun};

fn is_swift(source_file: &str) -> bool {
    source_file.ends_with(".swift")
}

pub(crate) fn detect_swift(source_files: &[String]) -> bool {
    source_files.iter().any(|path| is_swift(path))
}

/// The object file with all Swift code of a package
pub(crate) fn swift_object_path(bobje: &Bobje) -> String {
    format!(
        "{}/objects/{}/swift.o",
        bobje.out_dir_with_target(),
        bobje.name
    )
}

pub(crate) fn generate_swift_task(bobje: &Bobje, executor: &mut ExecutorBuilder) {
    let os = bobje.os();
    if !os.is_apple() {
        eprintln!(
            "{} has Swift code, bob can only build that for macOS and iOS",
            bobje.name
        );
        exit(1);
    }
    if bobje.is_main && bobje.profile == Profile::Test {
        eprintln!("bob can't run tests of Swift projects");
        exit(1);
    }

    let mut command = Cmd::new("swiftc")
        .args(["-emit-object", "-whole-module-optimization"])
        .args(["-warnings-as-errors", "-module-name"])
        .arg(bobje.name.replace('-', "_"))
        .args(split_flags(match bobje.profile {
            Profile::Release => "-Osize -D RELEASE",
            _ => "-g -Onone -D DEBUG",
        }))
        // The headers of dependencies for a bridging header
        .args([
            "-Xcc",
            &format!("-I{}/include", bobje.out_dir_with_target()),
        ]);
    // Only a main.swift has code outside of functions, others have a type with @main
    if !bobje
        .source_files
        .iter()
        .any(|path| path.ends_with("/main.swift"))
    {
        command = command.arg("-parse-as-library");
    }
    if let Some(target) = &bobje.target {
        command = command.args(["-target", &target.clang()]);
    }
    if os == Os::Ios {
        command = command.args(["-sdk", &sdk_path(os)]);
    }
    let sources = bobje
        .source_files
        .iter()
        .filter(|path| is_swift(path))
        .cloned()
        .collect::<Vec<_>>();
    let headers = bobje
        .source_files
        .iter()
        .filter(|path| path.ends_with(".h"));
    let object = swift_object_path(bobje);
    executor.add_task_cmd(
        command
            .args(split_flags(&bobje.manifest.build.swiftc_flags))
            .args(&sources)
            .args(["-o", &object]),
        [
            sources.iter().chain(headers).cloned().collect(),
            dependency_headers(bobje),
        ]
        .concat(),
        vec![object],
    );
}

/// The flags to link the Swift runtime of the system, and the parts of it that older versions of
/// the system don't have
pub(crate) fn swift_runtime_flags(os: Os) -> Vec<String> {
    let swiftc = xcrun(&["--find", "swiftc"]);
    let toolchain = Path::new(&swiftc)
        .ancestors()
        .nth(2)
        .expect("swiftc is in a toolchain");
    let platform = if os == Os::Ios {
        "iphonesimulator"
    } else {
        "macosx"
    };
    vec![
        format!("-L{}/usr/lib/swift", sdk_path(os)),
        format!("-L{}/lib/swift/{platform}", toolchain.display()),
        "-Wl,-rpath,/usr/lib/swift".to_string(),
    ]
}
