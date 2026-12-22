/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Build and test examples test

use std::fs::File;
use std::path::Path;
use std::process::Command;

use zip::ZipArchive;

include!(concat!(env!("OUT_DIR"), "/generated_tests.rs"));

fn test_example(dir: &str) {
    let name = Path::new(dir)
        .file_name()
        .and_then(|name| name.to_str())
        .expect("example has a name");

    // Apps for other platforms than the computer itself
    let platform: &[&str] = match name {
        "android-c" => &["--android"],
        "ios-objc" => &["--ios"],
        "web-c" => &["--web"],
        "windows-c" | "windows-c-resources" => &["--release"],
        _ => &[],
    };
    assert_bob(dir, &[&["rebuild"], platform].concat());

    // Android apps contain the native libraries of all their dependencies
    if name == "android-native-interop" {
        let apk = File::open(format!("{dir}/target/debug/hello-0.1.0.apk")).expect("open APK");
        let mut apk = ZipArchive::new(apk).expect("read APK");
        let names = (0..apk.len())
            .map(|index| apk.by_index(index).expect("read file").name().to_string())
            .collect::<Vec<_>>();
        for abi in ["arm64-v8a", "x86_64"] {
            for library in ["hello", "rust-jni-lib", "calculator", "device"] {
                let path = format!("lib/{abi}/lib{library}.so");
                assert!(names.contains(&path), "no {path}");
            }
        }
    }

    // Programs that print something and stop
    let expected = expected_output(name);
    if !expected.is_empty() {
        let output = assert_bob(dir, &["run"]);
        for line in expected {
            assert!(
                output.contains(line),
                "{name} didn't print {line:?}:\n{output}"
            );
        }
    }
    if name.contains("-with-tests") || name == "rust-c-cpp-interop" {
        assert_bob(dir, &["retest"]);
    }
}

fn expected_output(name: &str) -> &'static [&'static str] {
    match name {
        "asm" => &["assembler!"],
        "c-asm-interop" | "c-nasm-interop" => &["Hello add 3!"],
        "c-rust-interop" => &["Hello Bastiaan from Rust!", "Hello add 7!"],
        "c-sqlite" => &["- ID: 1, Name: Alice, Age: 30"],
        "c-with-tests" => &["Hello add 3!", "Hello sub 3!", "Hello mul 12!"],
        "cpp-c-interop" | "objcpp-c-interop" => &["Hello Bastiaan!", "Hello mul 12!"],
        "objc-c-interop" => &["Hello mul 12!"],
        "cpp-with-tests" | "java-kotlin-interop" | "java-with-tests" => {
            &["Hello Bastiaan!", "Miauw said Mittens!", "Woof said Rover!"]
        }
        "java-native-interop" => &["Hello add 7 from Rust!", "Hello multiply 12 from C!"],
        "java-native-lib-interop" => &["Hello subtract 3 from C in a library!"],
        "kotlin-java-interop" => &["Hello, my name is Alice", "House name is My House!"],
        "kotlin-with-tests" => &["2 + 2 = 4", "Miauw said Mittens!", "Woof said Rover!"],
        "swift" | "objc" | "objcpp" => &["Miauw said Whiskers!"],
        "objcpp-cpp-interop" => &["Miauw said Mittens!", "Woof said Rover!"],
        "swift-c-interop" => &["Hello mul 12 from C!"],
        "rust-c-cpp-interop" => &["Hello mul 12 from C!", "Hello 9 letters from C++!"],
        _ => &[],
    }
}

/// Runs bob, which must succeed, and returns what it prints
fn assert_bob(dir: &str, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_bob"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("Failed to execute bob");
    let text = [output.stdout, output.stderr]
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .concat();
    assert!(
        output.status.success(),
        "bob {args:?} failed in {dir}:\n{text}"
    );
    text
}
