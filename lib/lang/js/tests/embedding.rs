/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Host integration, collection and execution boundaries.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use js::{Context, Value};

#[test]
fn rust_objects_and_callbacks() -> Result<(), String> {
    let mut ctx = Context::new();
    let level = Rc::new(Cell::new(0.0));
    let state = level.clone();
    let light = ctx.object();
    let set = ctx.function(move |args| {
        let Some(Value::Number(n)) = args.first() else {
            return Err("expected level".into());
        };
        state.set(*n);
        Ok(Value::Undefined)
    });
    ctx.set_property(&light, "set", set)?;
    ctx.set_property(&light, "id", 3)?;
    let lights = ctx.array(vec![light])?;
    ctx.set("lights", lights)?;
    ctx.add_function("double", |args| Ok((args[0].to_number() * 2.0).into()))?;
    let log = Rc::new(RefCell::new(String::new()));
    let output = log.clone();
    ctx.set_logger(move |line| *output.borrow_mut() = line.into());
    ctx.eval(
        "
        function update(t){
            lights.forEach(light=>light.set(double(t)));
            console.log('frame',t);
            return { ids:lights.map(light=>light.id) };
        }
    ",
    )?;
    let result = ctx.call("update", &[0.25.into()])?;
    assert_eq!(level.get(), 0.5);
    assert_eq!(log.borrow().as_str(), "frame 0.25");
    assert_eq!(
        result.get("ids").and_then(|v| v.elements()),
        Some(vec![3.into()])
    );
    assert_eq!(
        ctx.eval("try { lights[0].set('x'); } catch(e) { e.message; }")?,
        "expected level".into()
    );
    Ok(())
}

#[test]
fn reload_keeps_host_and_recovers_after_failure() -> Result<(), String> {
    let mut ctx = Context::new();
    ctx.set("start", 10)?;
    let script = "let n=start; function next(){ return ++n; }";
    ctx.reload("first.js", script)?;
    assert_eq!(ctx.call("next", &[])?, 11.into());
    assert!(ctx.reload("broken.js", "throw 'stop'").is_err());
    assert_eq!(ctx.call("next", &[])?, 12.into());
    ctx.reload("second.js", script)?;
    assert_eq!(ctx.call("next", &[])?, 11.into());
    Ok(())
}

#[test]
fn collector_traces_external_handles_and_releases_cycles() -> Result<(), String> {
    let mut ctx = Context::new();
    ctx.eval("function make(n) { let a={n}; a.self=a; a.get=()=>a.n; return a; }")?;
    ctx.collect_garbage();
    let held = ctx.call("make", &[42.into()])?;
    ctx.collect_garbage();
    assert_eq!(held.get("n"), Some(42.into()));
    let getter = held.get("get").expect("closure");
    drop(held);
    for _ in 0..1000 {
        ctx.call("make", &[1.into()])?;
    }
    ctx.collect_garbage();
    ctx.eval("function invoke(f){ return f(); }")?;
    assert_eq!(ctx.call("invoke", &[getter])?, 42.into());
    assert!(ctx.collect_garbage() >= 3);
    assert_eq!(ctx.collect_garbage(), 0);
    Ok(())
}

#[test]
fn teardown_drops_host_captures() -> Result<(), String> {
    let token = Rc::new(());
    let weak = Rc::downgrade(&token);
    let mut ctx = Context::new();
    ctx.add_function("callback", move |_| {
        let _ = &token;
        Ok(Value::Undefined)
    })?;
    let global = ctx.eval("globalThis.loop=globalThis; globalThis")?;
    assert!(Context::new().set("foreign", global.clone()).is_err());
    drop(ctx);
    assert!(weak.upgrade().is_none());
    assert!(global.get("callback").is_none());
    Ok(())
}

#[test]
fn repeated_ticks_keep_only_live_state() -> Result<(), String> {
    let mut ctx = Context::new();
    ctx.eval(
        "
        class Actor {
            constructor(x) { this.x=x; }
            update(dt) { this.x += dt; }
        }
        let actors=[new Actor(0),new Actor(5)];
        function tick(dt) {
            actors.forEach(a=>a.update(dt));
            actors=actors.filter(a=>a.x<10);
            if(!actors.length) actors.push(new Actor(0));
            return actors[0].x;
        }
    ",
    )?;
    for _ in 0..10_000 {
        ctx.call("tick", &[0.25.into()])?;
    }
    assert_eq!(ctx.call("tick", &[0.25.into()])?, 0.25.into());
    ctx.collect_garbage();
    assert_eq!(ctx.collect_garbage(), 0);
    Ok(())
}

#[test]
fn declarations_across_evaluations() -> Result<(), String> {
    let mut ctx = Context::new();
    ctx.eval("var n=2; function add(x){return x+n;}")?;
    assert!(ctx.eval("const n=7").is_err());
    assert_eq!(ctx.eval("add(3)")?, 5.into());
    assert!(ctx.eval("if(false){let q;var q;}").is_err());
    assert!(
        ctx.eval("let b=1;function f(a=b,b=2){return a;} f()")
            .expect_err("parameter order")
            .contains("ReferenceError")
    );
    Ok(())
}

#[test]
fn rejected_declarations_leave_context_usable() -> Result<(), String> {
    let mut ctx = Context::new();
    ctx.eval("let taken=1; function read(){return taken}")?;
    assert!(ctx.eval("let fresh=2; let taken=3;").is_err());
    assert_eq!(ctx.eval("let fresh=4; fresh")?, 4.into());
    assert!(ctx.eval("function read(){return 0} var taken;").is_err());
    assert_eq!(ctx.call("read", &[])?, 1.into());
    Ok(())
}

#[test]
fn call_from_rust() -> Result<(), String> {
    let mut context = Context::new();
    let script =
        "let x = 1; const update = dt => x += dt; function fail() { let x = 99; missing(); }";
    context.eval(script)?;
    assert_eq!(
        context.call("update", &[Value::Number(2.0)])?,
        Value::Number(3.0)
    );
    assert!(context.call("fail", &[]).is_err());
    assert_eq!(
        context.call("update", &[Value::Number(4.0)])?,
        Value::Number(7.0)
    );
    assert_eq!(context.eval("x")?, Value::Number(7.0));
    let mut other = Context::default();
    assert!(other.call("update", &[]).is_err());
    other.eval(script)?;
    assert_eq!(
        other.call("update", &[Value::Number(1.0)])?,
        Value::Number(2.0)
    );
    Ok(())
}

#[test]
fn grid_and_tile() {
    let mut ctx = Context::new();
    ctx.eval_named(
        "grid.js",
        include_str!("../../../../games/game2048/web/js/grid.js"),
    )
    .expect("grid");
    ctx.eval_named(
        "tile.js",
        include_str!("../../../../games/game2048/web/js/tile.js"),
    )
    .expect("tile");
    let result = ctx
        .eval(
            "
        const g=new Grid(4);
        const t=new Tile({x:1,y:2},8);
        g.insertTile(t);
        const copy=new Grid(4,g.serialize().cells);
        g.removeTile(t);
        g.availableCells().length===16 && copy.availableCells().length===15 &&
            copy.cellContent({x:1,y:2}).value===8
    ",
        )
        .expect("grid operations");
    assert_eq!(result, true.into());
}

#[test]
fn inspect_formats_like_a_console() -> Result<(), String> {
    let mut ctx = Context::new();
    let log = Rc::new(RefCell::new(String::new()));
    let output = log.clone();
    ctx.set_logger(move |line| *output.borrow_mut() = line.into());
    ctx.eval("console.log('score', {a: 1, list: [1, 'x']}, new Set([1]))")?;
    assert_eq!(
        log.borrow().as_str(),
        "score { a: 1, list: [ 1, 'x' ] } Set(1) { 1 }"
    );
    for (script, expected) in [
        (
            "[1, , , 'a', [2, [3, [4]]]]",
            "[ 1, <2 empty items>, 'a', [ 2, [ 3, [Array] ] ] ]",
        ),
        (
            "class P { x = 1; get y() { return 2; } } new P()",
            "P { x: 1 }",
        ),
        (
            "({'a-b': -0, get g() { return 1; }, f() {}})",
            "{ 'a-b': -0, g: [Getter], f: [Function: f] }",
        ),
        ("new Map([['k', {v: 1}]])", "Map(1) { 'k' => { v: 1 } }"),
        ("const o = {}; o.self = o; o", "{ self: [Circular] }"),
        ("Object.create(null)", "[Object: null prototype] {}"),
        ("class A {} A", "[class A]"),
    ] {
        let value = ctx.eval(script)?;
        assert_eq!(ctx.inspect(&value), expected, "{script}");
    }
    let obj = ctx.eval("({ plain: 1, get computed() { return 2; } })")?;
    assert_eq!(obj.get("plain"), Some(1.into()));
    assert_eq!(obj.get("computed"), None);
    Ok(())
}
