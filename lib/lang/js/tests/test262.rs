/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Non-strict script cases from the pinned upstream Test262 checkout.

use std::fs;
use std::path::{Path, PathBuf};

use js::Context;

const CASES: &str = include_str!("data/test262-cases.txt");
const REVISION: &str = include_str!("data/test262-revision.txt");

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
    let checkout = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.cache/git/js/test262")
        .join(REVISION.trim());
    assert!(
        checkout.is_dir(),
        "Test262 checkout is missing. Run `cargo xtask check-rust` from the workspace root."
    );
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
