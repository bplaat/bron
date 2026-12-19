/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Execution budgets and malformed input.

use js::Context;

#[test]
fn budgets_are_not_catchable() -> Result<(), String> {
    let mut ctx = Context::new();
    ctx.set_limits(500, 8);
    for script in [
        "while (true) {}",
        "try { for (;;) {} } catch (e) { 0 } finally { 1 }",
        "function recurse(){try { return recurse(); } catch(e) { return 1; }} recurse()",
        "function loop(){return [0].map(loop)} loop()",
    ] {
        let error = ctx.eval(script).expect_err(script);
        assert!(error.contains("limit exceeded"), "{error}");
        assert_eq!(ctx.eval("1+2")?, 3.into());
    }
    Ok(())
}

#[test]
fn malformed_scripts_fail_cleanly() {
    for source in [
        "{",
        "}",
        "(",
        "x +",
        "let x =",
        "function f(",
        "class A {",
        "/*",
        "'bad",
        "`bad${1",
        "foo?.",
        "a[",
        "try {}",
        "1e+",
        "0x",
        "...x",
        "(a+b)=>x",
        "let x = [1 2]",
        "if (true)",
        "function f(){ return 1",
        "throw\n1",
        "let a=[]; a.length=-1;",
        "let a=[];a[4294967294]=1;",
    ] {
        assert!(Context::new().eval(source).is_err(), "{source}");
    }
    for source in [
        "(".repeat(1000),
        "{".repeat(1000),
        "!".repeat(1000),
        "1+".repeat(1000),
    ] {
        assert!(Context::new().eval(&source).is_err());
    }
}

#[test]
fn nested_execution_stops_at_a_limit() {
    for source in [
        "function f(){ return f(); } f()",
        "function f(){ return f.call(null); } f()",
        "function f(){ return [1].map(f); } f()",
        "function f(){ if(true){ while(true){try{f()}catch(e){}} }} f()",
    ] {
        let message = Context::new().eval(source).expect_err(source);
        assert!(message.contains("limit exceeded"), "{message}");
    }
}
