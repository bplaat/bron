/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Opt-in checks for the embedded JavaScript subset.

use js::{Context, Value};

#[test]
#[ignore = "one million generated inputs"]
fn generated_inputs() -> Result<(), String> {
    let tokens = [
        "let ",
        "var ",
        "const ",
        "if ",
        "while ",
        "for ",
        "return ",
        "throw ",
        "function ",
        "class ",
        "try ",
        "new ",
        "x",
        "a",
        "1",
        "0",
        "true",
        "null",
        "undefined",
        "+",
        "-",
        "=",
        "===",
        "++",
        "=>",
        "...",
        "?.",
        "??",
        ".",
        ",",
        ":",
        ";",
        "(",
        ")",
        "[",
        "]",
        "{",
        "}",
        "'",
        "\n",
        "/*",
        "//",
        "\\",
        "\x60",
        "${",
        " ",
        "\u{2028}",
        "\u{feff}",
        "\u{1f600}",
    ];
    let mut seed = 0x7f4a_7c15u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize
    };
    let mut accepted = 0;
    for _ in 0..1_000_000 {
        let mut ctx = Context::new();
        ctx.set_limits(128, 6);
        let mut source = String::new();
        for _ in 0..1 + next() % 40 {
            source.push_str(tokens[next() % tokens.len()]);
        }
        if ctx.eval(&source).is_ok() {
            accepted += 1;
        }
        assert_eq!(ctx.eval("6 * 7")?, Value::Number(42.0), "{source:?}");
    }
    println!("1,000,000 inputs, {accepted} successful evaluations");
    Ok(())
}

#[test]
#[ignore = "requires Node.js"]
fn differential() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    let mut node = Command::new("node")
        .arg("tests/data/differential.mjs")
        .stdout(Stdio::piped())
        .spawn()
        .expect("start Node.js");
    let mut count = 0;
    let mut mismatches = 0;
    for line in BufReader::new(node.stdout.take().expect("stdout")).lines() {
        let line = line.expect("read case");
        let (expected, source) = line.split_once('\t').expect("expected value and source");
        let actual = match Context::new().eval(source) {
            Ok(Value::Number(n)) if n.is_nan() => expected == "number:NaN",
            Ok(Value::Number(n)) => expected
                .strip_prefix("number:")
                .and_then(|s| s.parse::<f64>().ok())
                .is_some_and(|v| v.to_bits() == n.to_bits()),
            Ok(Value::String(s)) => expected.strip_prefix("string:") == Some(&s),
            Ok(Value::Boolean(b)) => expected == if b { "boolean:true" } else { "boolean:false" },
            Ok(Value::Undefined) => expected == "undefined:undefined",
            Ok(Value::Null) => expected == "object:null",
            Ok(_) => false,
            Err(error) => expected
                .strip_prefix("error:")
                .is_some_and(|name| error.starts_with(&format!("{name}:"))),
        };
        if !actual {
            mismatches += 1;
            if mismatches <= 10 {
                eprintln!(
                    "{source} expected {expected}, got {:?}",
                    Context::new().eval(source)
                );
            }
        }
        count += 1;
    }
    assert!(node.wait().expect("Node.js status").success());
    assert_eq!(count, 100_000);
    assert_eq!(mismatches, 0, "differences from Node.js");
}
