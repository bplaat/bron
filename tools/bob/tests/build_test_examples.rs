/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Build and test examples test

use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Output};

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

    // Android apps contain the native libraries of all their dependencies, also in their App Bundle
    if name == "android-native-interop" {
        let names = zip_names(&format!("{dir}/target/debug/hello-0.1.0.apk"));
        assert_bob(dir, &["build", "--release", "--aab"]);
        let bundle_names = zip_names(&format!("{dir}/target/release/hello-0.1.0.aab"));
        for abi in ["arm64-v8a", "x86_64"] {
            for library in ["hello", "rust-jni-lib", "calculator", "device"] {
                let path = format!("lib/{abi}/lib{library}.so");
                assert!(names.contains(&path), "no {path}");
                let path = format!("base/{path}");
                assert!(bundle_names.contains(&path), "no {path}");
            }
        }
        for path in [
            "BundleConfig.pb",
            "base/manifest/AndroidManifest.xml",
            "base/resources.pb",
            "base/dex/classes.dex",
        ] {
            assert!(bundle_names.contains(&path.to_string()), "no {path}");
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
    if name.contains("-with-tests") || matches!(name, "rust-c-cpp-interop" | "java-native-lib") {
        assert_bob(dir, &["retest"]);
    }
}

/// The names of the files in a ZIP archive
fn zip_names(path: &str) -> Vec<String> {
    let mut archive =
        ZipArchive::new(File::open(path).expect("open archive")).expect("read archive");
    (0..archive.len())
        .map(|index| {
            archive
                .by_index(index)
                .expect("read file")
                .name()
                .to_string()
        })
        .collect()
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

#[test]
fn builds_again_after_a_failed_build() {
    let temp = tempfile::tempdir().expect("create test directory");
    let dir = temp.path().to_str().expect("test directory path");
    let write = |path: &str, contents: &str| {
        let path = temp.path().join(path);
        fs::create_dir_all(path.parent().expect("file has a parent")).expect("create directory");
        fs::write(path, contents).expect("write file");
    };
    let main = "package one;\n\npublic class Main {\n    public static void main(String[] args) {\n        \
                System.out.println(\"Hello again!\");\n    }\n}\n";
    write(
        "bob.toml",
        "[package]\nname = \"again\"\nversion = \"0.1.0\"\n",
    );
    write("src/one/Main.java", main);
    assert_bob(dir, &["build"]);
    write("src/one/Main.java", &main.replace("String", "Strin"));
    assert!(!run_bob(dir, &["build"]).status.success());
    write("src/one/Main.java", main);
    assert!(assert_bob(dir, &["run"]).contains("Hello again!"));
}

fn run_bob(dir: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bob"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("Failed to execute bob")
}

/// Runs bob, which must succeed, and returns what it prints
fn assert_bob(dir: &str, args: &[&str]) -> String {
    let output = run_bob(dir, args);
    let text = [output.stdout, output.stderr]
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .concat();
    assert!(
        output.status.success(),
        "bob {args:?} failed in {dir}:\n{text}"
    );
    text
}
