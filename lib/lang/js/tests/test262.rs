/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Non-strict script cases from the pinned upstream Test262 checkout.

use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

use js::Context;

const REPOSITORY: &str = "https://github.com/tc39/test262.git";
const REVISION: &str = "61dc4de40b466df629a796773055b825e7a9e8fe";
const CASES: &str = include_str!("data/test262-cases.txt");

// Clones the pinned commit once to .cache/git/js/test262/<commit>/, which outlives target/
fn checkout() -> PathBuf {
    let cache = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.cache/git/js/test262");
    let checkout = cache.join(REVISION);
    if checkout.is_dir() {
        return checkout;
    }
    fs::create_dir_all(&cache).expect("create the Test262 cache");
    // The tests run at the same time, also in other processes, so the first one clones
    let lock = File::create(cache.join(".lock")).expect("create the Test262 lock");
    lock.lock().expect("lock the Test262 cache");
    if checkout.is_dir() {
        return checkout;
    }
    assert!(
        env::var_os("BRON_OFFLINE").is_none_or(|value| value != "1"),
        "Test262 {REVISION} isn't cached and BRON_OFFLINE=1 is set"
    );
    let part = cache.join(format!("{REVISION}.part"));
    if part.exists() {
        fs::remove_dir_all(&part).expect("remove the unfinished Test262 clone");
    }
    let status = Command::new("git")
        .args(["clone", "--quiet", "--depth=1", "--revision", REVISION])
        .args(["--config", "core.autocrlf=false"])
        .args(["--config", "core.longpaths=true", REPOSITORY])
        .arg(&part)
        .status()
        .expect("Test262 requires git");
    assert!(status.success(), "Test262 clone failed: {REPOSITORY}");
    fs::rename(&part, &checkout).expect("save the Test262 clone");
    checkout
}

fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()))
}

fn check(file: &str, source: &str, assert_js: &str, sta_js: &str, compare_array_js: &str) {
    let metadata = source
        .split_once("/*---")
        .expect("Test262 metadata start")
        .1
        .split_once("---*/")
        .expect("Test262 metadata end")
        .0;
    let mut ctx = Context::new();
    ctx.eval_named("sta.js", sta_js).expect("load sta.js");
    ctx.eval_named("assert.js", assert_js)
        .expect("load assert.js");
    for line in metadata.lines() {
        let Some((directive, list)) = line
            .split_once(": [")
            .filter(|(directive, _)| matches!(*directive, "includes" | "flags"))
        else {
            continue;
        };
        for item in list.trim_end_matches(']').split(',').map(str::trim) {
            match (directive, item) {
                ("includes", "compareArray.js") => {
                    ctx.eval_named("compareArray.js", compare_array_js)
                        .expect("load compareArray.js");
                }
                ("flags", "generated" | "noStrict") => {}
                _ => panic!("{file}: unsupported Test262 directive {line}"),
            }
        }
    }

    // The upstream $DONOTEVALUATE sentinel throws if a parse-negative
    // script reaches execution. Only a parser SyntaxError is expected.
    if metadata.contains("negative:") {
        assert!(
            metadata.contains("phase: parse")
                && metadata.contains("type: SyntaxError")
                && source.contains("$DONOTEVALUATE()"),
            "{file}"
        );
        let result = ctx.eval_named(file, source);
        assert!(
            result
                .as_ref()
                .is_err_and(|e| e.starts_with("SyntaxError:")),
            "{file}: expected SyntaxError, got {result:?}"
        );
    } else {
        ctx.eval_named(file, source)
            .unwrap_or_else(|e| panic!("{file}: {e}"));
    }
}

fn run(prefix: &str) -> usize {
    let checkout = checkout();
    let harness = checkout.join("harness");
    let assert_js = read(&harness.join("assert.js"));
    let sta_js = read(&harness.join("sta.js"));
    let compare_array_js = read(&harness.join("compareArray.js"));
    let tests = checkout.join("test");
    let mut count = 0;
    for file in CASES.lines().filter(|file| file.starts_with(prefix)) {
        let source = read(&tests.join(file));
        check(file, &source, &assert_js, &sta_js, &compare_array_js);
        count += 1;
    }
    count
}

#[test]
fn builtins() {
    assert_eq!(run("built-ins/"), 1740);
}

#[test]
fn expressions() {
    assert_eq!(run("language/expressions/"), 2313);
}

#[test]
fn statements() {
    assert_eq!(run("language/statements/"), 1958);
}

#[test]
fn literals_and_comments() {
    assert_eq!(run("language/literals/"), 113);
    assert_eq!(run("language/comments/"), 8);
}
