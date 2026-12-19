/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Regressions and script combinations outside the selected Test262 cases.

use js::{Context, Value};

fn assert_js(expected: Value, script: &str) {
    let result = Context::new()
        .eval(script)
        .unwrap_or_else(|e| panic!("{script}: {e}"));
    assert_eq!(result, expected, "{script}");
}

#[test]
fn declarations() {
    assert_js(42.into(), "let n = f(); function f(){ return 42; } n");
    assert_js(
        Value::Undefined,
        "let x=2; function f(){ return x; if(false){var x=1;} } f()",
    );
    assert_js(3.into(), "const o={n:1}; o.n += 2; o.n");
    assert_js(4.into(), "var x=4; var x; x");
    for (script, error) in [
        ("const x=1; x++", "TypeError"),
        ("const x=1; x += 2", "TypeError"),
        ("const x;", "SyntaxError"),
        ("var x=1; let x=2;", "SyntaxError"),
        ("let x=1; let x;", "SyntaxError"),
        ("let x=1; { typeof x; let x=2; }", "ReferenceError"),
        ("let x=x;", "ReferenceError"),
        ("function f(a){ let a=3; } f(1)", "SyntaxError"),
        ("for(const n of [1]){ n=3; }", "TypeError"),
    ] {
        let message = Context::new().eval(script).expect_err(script);
        assert!(message.contains(error), "{script} gave {message}");
    }
}

#[test]
fn expressions_and_references() {
    assert_js(
        "okr3".into(),
        "
        let trace='';
        const o={x:1};
        function get(){ trace+='o'; return o; }
        function key(){ trace+='k'; return 'x'; }
        function rhs(){ trace+='r'; return 2; }
        get()[key()] += rhs();
        trace + o.x",
    );
    assert_js(
        true.into(),
        "let a={}; let b=a; a===b && a!=={} && null==undefined && '2'==2 && !('2'===2)",
    );
    assert_js(
        0.into(),
        "let i=0; false && ++i; true || ++i; 0 ?? ++i; null?.[i++].x; i",
    );
    assert_js(7.into(), "null?.foo.bar() ?? 7");
    assert_js(
        42.into(),
        "let obj={n:41, f(x){return this.n+x;}}; obj.f?.(1)",
    );
    assert_js(1.into(), "let a=[]; a[2]=3; a.length=1; a.length");
    assert_js(
        true.into(),
        "let a=[]; a[2]=undefined; a['01']=4; a.length===3 && a[1]===undefined && a['01']===4 && Object.keys(a).join()==='2,01'",
    );
    assert_js(4.into(), "let i=1\nlet a=2\n++i\na+i");
    assert_js(2147483647.into(), "-1 >>> 1");
}

#[test]
fn modern_syntax() {
    assert_js(
        "x:3,4,5".into(),
        "
        const pack = (x='x',...rest) => ({x,rest});
        const data = {...pack(undefined,...[3,4]), y:5};
        `${data.x}:${[...data.rest,data.y].join(',')}`",
    );
    assert_js(
        10.into(),
        "function add(a,b=a,...xs){return a+b+xs.length;} add(4,undefined,1,2)",
    );
    assert_js("a3b".into(), "`a${`${1+2}`}b`");
    assert_js(
        6.into(),
        "const n=3; const o={n, f(){return this.n*2}}; o.f()",
    );
}

#[test]
fn constructors_and_calls() {
    assert_js(
        14.into(),
        "
        class Enemy {
            constructor(x,speed=2){this.x=x;this.speed=speed;}
            update(dt){ this.x+=this.speed*dt; }
        }
        let enemy=new Enemy(10);
        enemy.update(2);
        enemy instanceof Enemy ? enemy.x : 0",
    );
    assert_js(
        9.into(),
        "function A(x){this.x=x;} A.prototype.get=function(){return this.x;}; const a=new A(9); a.get()",
    );
    assert_js(
        13.into(),
        "function f(x,y){return this.n+x+y;} const o={n:1}; f.call(o,2,3)+f.apply(o,[3,3])",
    );
}

#[test]
fn arrays() {
    assert_js(
        "5:2,3:1,4".into(),
        "
        let a=[2,3]; a.unshift(1); a.push(4,5);
        const n=a.pop(); const b=a.splice(1,2);
        n+':'+b.join()+':'+a.join()",
    );
    assert_js(
        "3,2,1".into(),
        "const a=[1,2,3]; a.shift(); a.concat(1).sort((a,b)=>a-b).reverse().slice(-3).join()",
    );
    assert_js(
        true.into(),
        "let a=[NaN,2]; Array.isArray(a) && a.includes(NaN) && a.indexOf(NaN)===-1 && a.indexOf(2)===1",
    );
    assert_js(
        10.into(),
        "[1,2,3].map(x=>x*2).filter(x=>x>2).reduce((a,b)=>a+b,0)",
    );
    assert_js(
        true.into(),
        "let a=[1,2,3]; a.find(x=>x>1)===2 && a.some(x=>x===1) && a.every(x=>x<4)",
    );
    assert_js(
        "012".into(),
        "let s=''; [1,2,3].forEach((x,i,a)=>{s+=i;a.push(x);}); s",
    );
    assert_js(
        "2,6".into(),
        "let a=[1,2]; a.map((x,i)=>{a[1]=3;return x*2}).join()",
    );
    assert_js(
        "TypeError".into(),
        "try { [].reduce((a,b)=>a+b); } catch(e) { e.name; }",
    );
}

#[test]
fn strings_numbers_and_objects() {
    assert_js(
        "Hello".into(),
        "let s=' hello '.trim(); s.charAt(0).toUpperCase()+s.slice(1)",
    );
    assert_js(
        true.into(),
        "'A,b'.toLowerCase().split(',')[0]==='a' && 'abc'.includes('bc') && 'ab'[1]==='b' && 'ab'.length===2",
    );
    assert_js(
        true.into(),
        "Number('  ')===0 && Boolean('0') && String([1,2])==='1,2' && parseInt('0xff')===255 && parseFloat('1.2e2px')===120",
    );
    assert_js(
        true.into(),
        "Number.isNaN(NaN) && !Number.isNaN('a') && !Number.isFinite('2') && Number.isFinite(1)",
    );
    assert_js(
        "ab:3,5:a,3".into(),
        "let o={a:3,b:5}; Object.keys(o).join('')+':'+Object.values(o).join()+':'+Object.entries(o)[0].join()",
    );
    assert_js(
        true.into(),
        "const n=Math.random(); n>=0 && n<1 && Math.round(-1.5)===-1 && Math.sin(Math.PI/2)===1 && Math.sqrt(9)===3 && Math.pow(2,3)===8 && Math.min(1,2)===1 && Math.max(1,2)===2",
    );
}

#[test]
fn exceptions() {
    assert_js(
        "boom!".into(),
        "let s='';try{throw 'boom'}catch(e){s=e}finally{s+='!'} s",
    );
    assert_js(
        2.into(),
        "function f(){try{return 1;}finally{return 2;}} f()",
    );
    assert_js(
        "TypeError:bad".into(),
        "try{throw new TypeError('bad')}catch(e){e.name+':'+e.message}",
    );
    let mut ctx = Context::new();
    let error = ctx
        .eval_named(
            "game.js",
            "function inner(){\n  missing();\n}\nfunction update(){inner()}\nupdate()",
        )
        .expect_err("missing");
    assert!(
        error.contains("game.js:2:3") && error.contains("inner") && error.contains("update"),
        "{error}"
    );
    assert!(
        ctx.eval_named("bad.js", "\nconst x = ;")
            .expect_err("syntax")
            .contains("bad.js:2:11")
    );
}

#[test]
fn prototype_and_method_references() {
    assert_js(
        true.into(),
        "[] instanceof Array && [] instanceof Object && {} instanceof Object && !(1 instanceof Object)",
    );
    assert_js(2.into(), "let a=2; let o={a(){return a}};o.a()");
    assert_js(
        7.into(),
        "let o={value:7,get(){return this.value}};(o.get)()",
    );
    assert_js(
        true.into(),
        "function A(){} A.prototype.n=3; const a=new A(); 'n' in a && a.n===3",
    );
    assert_js(
        true.into(),
        "try { null.x } catch(e) { e instanceof TypeError && e instanceof Error }",
    );
}

#[test]
fn live_array_iteration() {
    assert_js(
        "134".into(),
        "const a=[1,2]; let s=''; for(const n of a){s+=n; if(n===1){a[1]=3; a.push(4)}} s",
    );
    assert_js(
        1.into(),
        "let a=[1,2,3], sum=0; for(let n of a){sum+=n; a.length=0} sum",
    );
}

#[test]
fn loop_and_switch_initialization() {
    for source in [
        "let x=[1]; for(const x of x) {}",
        "let x=2; switch(1){ case 0:let x=3; break; case 1:x; }",
    ] {
        assert!(
            Context::new()
                .eval(source)
                .expect_err(source)
                .contains("ReferenceError")
        );
    }
}

#[test]
fn invalid_assignments_are_syntax_errors() {
    for source in [
        "this=42",
        "let a={x:{}}; a?.x.y=3",
        "if(false){1++}",
        "function f(){++null}",
    ] {
        assert!(
            Context::new()
                .eval(source)
                .expect_err(source)
                .contains("SyntaxError")
        );
    }
}

#[test]
fn short_circuit_and_exponentiation_grammar() {
    for source in [
        "null ?? false || true",
        "1 && 2 ?? 3",
        "null ?? 2 && 3",
        "1 || 2 ?? 3",
        "-2 ** 2",
        "!false ** 2",
    ] {
        assert!(
            Context::new()
                .eval(source)
                .expect_err(source)
                .contains("SyntaxError")
        );
    }
    assert_js(0.5.into(), "true?.5:0");
    assert_js(true.into(), "null ?? (false || true)");
    assert_js(1.into(), "(null ?? 4) && 1");
    assert_js(4.into(), "(-2) ** 2");
    assert_js(0.25.into(), "2 ** -2");
}

#[test]
fn loop_initializer_capture() {
    assert_js(
        0.into(),
        "let get; for(let i=0,read=()=>i;i<1;i++){get=read;i=4;} get()",
    );
}

#[test]
fn sparse_literals_and_sort_mutations() {
    assert_js(
        "1,2".into(),
        "let a=[,undefined,3,,]; Object.keys(a).join()",
    );
    assert_js(2.into(), "[,,].length");
    assert_js("0".into(), "Object.keys([...[,]]).join()");
    assert_js(1.into(), "[,2,,].reduce((n,v)=>n+1,0)");
    assert_js(
        "1,2,3".into(),
        "let a=[2,1]; a.sort((x,y)=>{a[2]=3;return x-y}); a.join()",
    );
    assert_js(
        3.into(),
        "let a=[1,2,3]; a.length=5;a.sort((x,y)=>{a.length=0;return y-x});a.length",
    );
}

#[test]
fn method_receivers_and_construction() {
    assert_js(
        true.into(),
        "class C{read(){return this}} const f=new C().read; f()===undefined && f.call(null)===null",
    );
    assert_js("undefined".into(), "const o={f(){}}; typeof o.f.prototype");
    for source in [
        "const o={f(){}}; new o.f()",
        "class C{f(){}} new C.prototype.f()",
    ] {
        assert!(
            Context::new()
                .eval(source)
                .expect_err(source)
                .contains("TypeError")
        );
    }
}

#[test]
fn fixed_global_properties() {
    assert_js(
        true.into(),
        "undefined=3;globalThis.Infinity=4;NaN=0;undefined===void 0 && Infinity>10 && isNaN(NaN)",
    );
    assert_js(3.into(), "function f(){let Infinity=3;return Infinity}f()");
    assert!(
        Context::new()
            .eval("let Infinity=1")
            .expect_err("restricted global")
            .contains("SyntaxError")
    );
}

#[test]
fn numeric_conversions_and_rounding() {
    for source in [
        "1 ** Infinity",
        "Math.pow(-1,-Infinity)",
        "Math.pow(1,NaN)",
        "Number('inf')",
        "Number('0x+1')",
        "parseFloat('--Infinity')",
    ] {
        assert_js(true.into(), &format!("Number.isNaN({source})"));
    }
    assert_js(
        true.into(),
        "1/Math.max(-0,+0)===Infinity && 1/Math.max(+0,-0)===Infinity && 1/Math.min(+0,-0)===-Infinity && 1/Math.min(-0,+0)===-Infinity",
    );
    assert_js(42.into(), r"Number('\uFEFF42')");
    assert_js(2.into(), "parseInt('10',4294967298)");
    assert_js(3.into(), "'abc'.split('',-1).length");
    assert_js(1.into(), "'abc'.split('',4294967297).length");
    assert_js("1e-7,0.000001,1e+21".into(), "[1e-7,1e-6,1e21].join()");
}

#[test]
fn enumerable_properties() {
    assert_js(
        0.into(),
        "Object.keys(Math).length + Object.keys(Array.prototype).length",
    );
    assert_js(
        0.into(),
        "class C { method() {} } Object.keys({...C.prototype}).length",
    );
    assert_js(
        "own,extra".into(),
        "
        function Item() { this.own=1; }
        Item.prototype.own=2;
        Item.prototype.extra=3;
        let item=new Item();
        let names=[];
        for (const key in item) names.push(key);
        names.join()
    ",
    );
    assert_js(
        "extra".into(),
        "function F(){} F.prototype.extra=1; Object.keys(F.prototype).join()",
    );
    assert_js(
        "own".into(),
        "function F(){this.own=1} F.prototype.extra=1; Object.keys(new F()).join()",
    );
}

#[test]
fn function_arguments_and_constructors() {
    assert_js(
        5.into(),
        "function sum(a,b){return a+b} sum.apply(null,{0:2,1:3,length:2})",
    );
    assert_js(
        0.into(),
        "function argc(){return arguments.length} argc.apply(null,{})",
    );
    assert_js(1.into(), "function f(a,b=2,c=3){} f.length");
    assert_js(2.into(), "((x,y,...rest)=>0).length");
    assert_js(
        "1,2,3".into(),
        "let a=[1,2]; a.push.apply(a,{0:3,length:1}); a.join()",
    );
    assert_js(
        "RangeError".into(),
        "try { Math.max.apply(null,{length:Infinity}) } catch(e) { e.name }",
    );
    for source in [
        "new Math.sin(2)",
        "new Number.isFinite(1)",
        "Math.max.apply(null,'abc')",
    ] {
        assert!(
            Context::new()
                .eval(source)
                .expect_err(source)
                .contains("TypeError")
        );
    }
}

#[test]
fn binary_conversion_order() {
    assert_js(
        "ab:8".into(),
        "
        let log = '';
        let a = {valueOf(){log += 'a'; return 2}};
        let b = {valueOf(){return {}}, toString(){log += 'b'; return '2'}};
        let result = a << b;
        log + ':' + result
    ",
    );
    assert_js(
        true.into(),
        "
        let obj = {valueOf(){throw 'left'}};
        let other = {valueOf(){throw 'right'}};
        let same = obj === obj && obj != other && obj != null;
        try { obj + other } catch (e) { same && e === 'left' }
    ",
    );
    assert_js(
        true.into(),
        "
        try { 1 * {valueOf(){return {}}, toString(){return {}}} }
        catch (e) { e instanceof TypeError }
    ",
    );
}

#[test]
fn builtin_constants_and_errors() {
    assert_js(
        true.into(),
        "
        Number.MIN_VALUE > 0 && Number.MIN_VALUE / 2 === 0 &&
        Number.isFinite(Number.MAX_VALUE) && Number.isNaN(Number.NaN) &&
        Math.round(0.5 - Number.EPSILON / 4) === 0 &&
        Math.max.length === 2 && Math.random.length === 0
    ",
    );
    assert_js(
        "Error,TypeError: bad,URIError: 1".into(),
        "
        [Error(undefined), new TypeError('bad'), URIError(1)].map(e => e.toString()).join()
    ",
    );
}

#[test]
fn reserved_identifiers() {
    for source in ["catch", "finally", "let x = else", "const in = 1"] {
        assert!(
            Context::new()
                .eval(source)
                .unwrap_err()
                .starts_with("SyntaxError:"),
            "{source}"
        );
    }
    assert_js(42.into(), "({catch: 42}).catch");
}

#[test]
fn lexical_scope() {
    assert_js(
        Value::Number(1.0),
        "let x = 1; function read() { return x; } function caller() { let x = 2; return read(); } caller()",
    );
}

#[test]
fn captured_state() {
    assert_js(
        Value::Number(13.0),
        "
        function counter(n) {
            return { inc() { n++; }, read() { return n; } };
        }
        let a = counter(1);
        let b = counter(10);
        a.inc();
        b.inc();
        a.read() + b.read()
    ",
    );
    assert_js(
        Value::Boolean(false),
        "function make() { return x => x; } make() === make()",
    );
}

#[test]
fn arrow_bindings() {
    assert_js(
        Value::Boolean(true),
        "const f = () => this; f() === globalThis",
    );
    assert_js(
        Value::Number(42.0),
        "let obj = { x: 40, make() { return () => this.x + arguments[0]; } }; let f = obj.make(2); f()",
    );
}

#[test]
fn loop_bindings() {
    assert_js(
        Value::Number(12.0),
        "let a = []; for (let i = 0; i < 3; i++) { a.push(() => i); continue; } a[1]() * 10 + a[2]()",
    );
    assert_js(
        Value::Number(3.0),
        "let a = []; for (const n of [1, 2]) { a.push(() => n); } a[0]() + a[1]()",
    );
    assert_js(
        Value::String(String::from("ab")),
        "let a = []; for (let k in {a: 1, b: 2}) { a.push(() => k); } a[0]() + a[1]()",
    );
    assert_js(
        Value::Number(2.0),
        "let a = []; for (var i = 0; i < 2; i++) { a.push(() => i); } a[0]()",
    );
}

#[test]
fn function_expressions() {
    assert_js(
        Value::Number(120.0),
        "const f = function fact(n) { return n ? n * fact(n - 1) : 1; }; f(5)",
    );
    assert_js(
        Value::Number(5.0),
        "function make(x) { return function(y) { return x + y; }; } make(2)(3)",
    );
}

#[test]
fn receiver_evaluated_once() {
    assert_js(
        Value::Number(1.0),
        "let calls = 0; function get() { calls++; return { read() { return calls; } }; } get().read()",
    );
}

#[test]
fn escaped_strings() {
    assert_js(
        "\n\t\\\"'\r\x08\x0c\x0b\0AA".into(),
        r#""\n\t\\\"\'\r\b\f\v\0\x41\u0041""#,
    );
    assert_js(
        true.into(),
        "typeof null === 'object' && typeof '' === 'string'",
    );
}

#[test]
fn expression_precedence_and_line_breaks() {
    assert_js(47.into(), "5 + 6 * 7");
    assert_js(1.5.into(), "6.5 % 2.5");
    assert_js(16.into(), "8.9 << 1.1");
    assert_js(3.into(), "let a = 0\na ||= 5\na &&= 3\na");
    assert_js(7.into(), "let a = 4\na *= 2;\n(a--, a)");
    assert_js(25.into(), "5 > 3 \n? (true ? 25 : 0) : 1");
    assert_js(
        42.into(),
        "var \n a = 10\nlet b = 12\nconst c = \n20\na + b + c",
    );
}

#[test]
fn statement_completion_values() {
    assert_js(40.into(), "20; 30; 40");
    assert_js(20.into(), "if (false) { 10 } else { 20 }");
    assert_js(30.into(), "switch (3) { case 3: 30; break; default: 0; }");
    assert_js(15.into(), "let i=0, sum=0; while(i<5) { sum += ++i; }");
    assert_js(
        12.into(),
        "let i=0, sum=0; do { if (++i === 3) continue; sum += i; } while (i<5)",
    );
}

#[test]
fn global_object_in_methods() {
    assert_js(
        42.into(),
        "globalVar = 42; ({read(){return globalThis.globalVar}}).read()",
    );
    assert_js(
        123.into(),
        "globalThis = 123; ({read(){return globalThis}}).read()",
    );
}

#[test]
fn nested_objects_and_sparse_arrays() {
    assert_js(
        42.into(),
        "
        const key = 'x';
        const rows = [[{[key]: 40, add(n) { this.x += n; return this.x; }}]];
        rows[0][0].add(2)
    ",
    );
    assert_js(
        true.into(),
        "
        const a = [];
        a[10] = 42;
        const size = a.length;
        a.length = 3;
        size === 11 && a.length === 3 && a[10] === undefined && !(0 in a)
    ",
    );
    assert_js("02".into(), "let s=''; for (var k in [1,,3]) s+=k; s");
}

#[test]
fn nested_loop_control() {
    assert_js(
        3.into(),
        "
        let n=0;
        outer: for (let i=0; i<3; i++) {
            for (let j=0; j<3; j++) {
                if (j === 1) continue outer;
                n++;
            }
        }
        n
    ",
    );
    assert_js(
        "ab".into(),
        "
        let s='';
        outer: for (const row of [['a','b'],['c']]) {
            for (var k in row) {
                s += row[k];
                if (k === '1') break outer;
            }
        }
        s
    ",
    );
}

#[test]
fn lexical_this_with_explicit_receiver() {
    assert_js(
        true.into(),
        "
        function F(){ this.read = () => this; }
        const f = new F();
        f.read() === f && f.read.call({}) === f && f.read.apply({}) === f
    ",
    );
}

#[test]
fn nested_variable_scopes() {
    assert_js(
        42.into(),
        "
        const x=1;
        function outer(x) {
            var n=1;
            { let n=2; x += n; }
            return () => x + n;
        }
        outer(38)() + x
    ",
    );
}

fn assert_error(script: &str, error: &str) {
    let message = Context::new().eval(script).expect_err(script);
    assert!(message.contains(error), "{script} gave {message}");
}

#[test]
fn destructuring() {
    assert_js(
        "1,5,x2y3".into(),
        "let {a, b: {c = 5} = {}, ...r} = {a:1, x:2, y:3}; [a, c, Object.entries(r).join('').replaceAll(',', '')].join()",
    );
    assert_js(
        "2,1,3,4".into(),
        "let a=1, b=2, rest; [a, b, ...rest] = [b, a, 3, 4]; [a, b, ...rest].join()",
    );
    assert_js(6.into(), "const f = ({x, y=2}, [z]=[3]) => x+y+z; f({x:1})");
    assert_js(
        "a1b2".into(),
        "let s=''; for (const [k, v] of Object.entries({a:1, b:2})) s += k + v; s",
    );
    assert_js(
        3.into(),
        "const fs=[]; for (const {n} of [{n:1},{n:2}]) fs.push(() => n); fs[0]() + fs[1]()",
    );
    assert_js(
        "boom".into(),
        "try { throw new Error('boom') } catch ({message}) { message }",
    );
    assert_js(
        "1,2,3".into(),
        "const o={}; [o.a, [o.b], {c: o.c=0}] = [1, [2], {c:3}]; [o.a, o.b, o.c].join()",
    );
    assert_js(
        "x,b".into(),
        "let [, second] = 'ab'; const {length, 0: first='z'} = ['x']; [first, second].join()",
    );
    assert_js(
        2.into(),
        "var [p, q] = [1, 2]; function f(){ return q } f()",
    );
    for (script, error) in [
        ("let [a];", "SyntaxError"),
        ("[a + 1] = [1]", "SyntaxError"),
        ("({a: 1} = {})", "SyntaxError"),
        ("({a = 1})", "SyntaxError"),
        ("let {a} = null", "TypeError"),
        ("let [a] = 1", "TypeError"),
        ("let [x, x] = [1, 2]", "SyntaxError"),
    ] {
        assert_error(script, error);
    }
}

#[test]
fn class_inheritance() {
    assert_js(
        "21,8,true,B".into(),
        "
        class A {
            constructor(x) { this.x = x; }
            get double() { return this.x * 2; }
            static make() { return new this(4); }
        }
        class B extends A {
            constructor() { super(10); this.y = 1; }
            get double() { return super.double + 1; }
        }
        [new B().double, A.make().double, new B() instanceof A, B.name].join()",
    );
    assert_js(
        "base:child,3".into(),
        "
        class Base { describe() { return 'base'; } static count() { return 1; } }
        class Child extends Base {
            describe() { return super.describe() + ':child'; }
            static count() { return super.count() + 2; }
        }
        [new Child().describe(), Child.count()].join()",
    );
    assert_js(
        "7,3".into(),
        "class P { constructor(a, b) { this.sum = a + b; } } class C extends P {} [new C(3, 4).sum, C.length + P.length + 1].join()",
    );
    assert_js(
        "E: boom,true,true".into(),
        "
        class E extends Error { constructor(m) { super(m); this.name = 'E'; } }
        try { throw new E('boom'); } catch (e) { [String(e), e instanceof E, e instanceof Error].join(); }",
    );
    assert_js(
        "2,1,true".into(),
        "class Registry extends Map {} const r = new Registry([[1, 2]]); [r.get(1), r.size, r instanceof Map].join()",
    );
    assert_js(
        3.into(),
        "function Legacy(n) { this.n = n; } class Modern extends Legacy { constructor() { super(2); this.n++; } } new Modern().n",
    );
    assert_js(
        "Counter,2".into(),
        "const K = class Counter { static self() { return Counter; } }; [K.self().name, 2].join()",
    );
    for (script, error) in [
        ("class A {} A()", "TypeError"),
        ("class A extends 5 {}", "TypeError"),
        ("function f() { return super.x } f()", "SyntaxError"),
        ("class A { constructor(){} constructor(){} }", "SyntaxError"),
    ] {
        assert_error(script, error);
    }
}

#[test]
fn class_fields_and_accessors() {
    assert_js(
        "1,2,3,x,5".into(),
        "
        class A {
            x = 1;
            #y = 2;
            static z = 3;
            static w = A.z + 2;
            get y() { return this.#y; }
        }
        const a = new A();
        [a.x, a.y, A.z, Object.keys(a).join(), A.w].join()",
    );
    assert_js(
        "1,11".into(),
        "
        class Base { base = 1; }
        class Child extends Base { child = this.base + 10; }
        const c = new Child();
        [c.base, c.child].join()",
    );
    assert_js(
        42.into(),
        "class Btn { n = 42; handle = () => this.n; } const h = new Btn().handle; h()",
    );
    assert_js(
        "7,14".into(),
        "
        class T {
            #celsius = 0;
            get value() { return this.#celsius; }
            set value(v) { this.#celsius = v * 2; }
            #half() { return this.#celsius / 2; }
            half() { return this.#half(); }
        }
        const t = new T(); t.value = 7;
        [t.half(), t.value].join()",
    );
    assert_js(
        "3,6,".into(),
        "
        const o = { _v: 3, get v() { return this._v; }, set v(n) { this._v = n * 2; } };
        const r = [o.v]; o.v = 3; r.push(o.v);
        const ro = { get only() { return 1; } }; ro.only = 5;
        r.push(Object.keys({ get x() { return 1; } }).includes('y') ? 'bad' : '');
        r.join()",
    );
    assert_js(
        "inherited".into(),
        "const p = { set name(v) { this._n = 'inherited'; } }; const c = Object.create(p); c.name = 'x'; c._n",
    );
}

#[test]
fn delete_templates_and_literals() {
    assert_js(
        "b,true,false,1".into(),
        "
        const o = {a: 1, b: 2}; delete o.a;
        const a = [1, 2]; const removed = delete a[0];
        let kept = 1;
        [Object.keys(o).join(), removed && !(0 in a), delete kept, a.length - 1].join()",
    );
    assert_js(
        "x|y|!1,2".into(),
        "function tag(s, ...v) { return s.join('|') + v.join(','); } tag`x${1}y${2}!`",
    );
    assert_js("<b>".into(), "const b = s => '<' + s[0] + '>'; b`b`");
    assert_js(1000000.into(), "1_000_000");
    assert_js(
        true.into(),
        "0xff_ff === 65535 && 0b1_0 === 2 && 1_0.5_0 === 10.5 && 1e1_0 === 1e10",
    );
    assert_error("1__0", "SyntaxError");
}

#[test]
fn object_builtins() {
    assert_js(
        "a1b2,true,false".into(),
        "
        const o = Object.assign({}, {a: 1}, {b: 2});
        const frozen = Object.freeze({x: 1}); frozen.x = 2; frozen.y = 3;
        [Object.entries(o).join('').replaceAll(',', ''), Object.isFrozen(frozen), 'y' in frozen].join()",
    );
    assert_js(
        "true,true,null,true".into(),
        "
        const proto = { hi() { return true; } };
        const o = Object.create(proto);
        const bare = Object.create(null);
        [o.hi(), Object.getPrototypeOf(o) === proto, String(Object.getPrototypeOf(bare)), !('toString' in bare)].join()",
    );
    assert_js(
        "visible|hidden,visible|3".into(),
        "
        const o = { visible: 1 };
        Object.defineProperty(o, 'hidden', { value: 2 });
        Object.defineProperty(o, 'computed', { get() { return this.visible + this.hidden; }, enumerable: false });
        [Object.keys(o).join(), Object.getOwnPropertyNames(o).filter(k => k !== 'computed').sort().join(), o.computed].join('|')",
    );
    assert_js(
        "1,true,false,true".into(),
        "
        const o = Object.fromEntries([['a', 1]]);
        [o.a, o.hasOwnProperty('a'), Object.hasOwn(o, 'toString'), Object.prototype.toString.call([]) === '[object Array]'].join()",
    );
    assert_js(
        "6,5,3".into(),
        "
        function add(a, b, c) { return this.base + a + b + c; }
        const bound = add.bind({ base: 0 }, 1, 2);
        function Point(x) { this.x = x; }
        const P = Point.bind(null, 5);
        [bound(3), new P().x, add.length].join()",
    );
}

#[test]
fn array_builtins() {
    assert_js(
        "aa,bb|0,2,4|1,2,3|1,10,2,20".into(),
        "
        [Array.from('ab', c => c + c), Array.from({length: 3}, (_, i) => i * 2),
         [[1], [2, [3]]].flat(Infinity), [1, 2].flatMap(x => [x, x * 10])].join('|')",
    );
    assert_js(
        "3,2,1,2,-1,6,0,0,0".into(),
        "
        const a = [1, 2, 3];
        [a.at(-1), a.findLast(x => x < 3), a.findIndex(x => x === 2), a.findLastIndex(x => x > 1),
         a.findIndex(x => x > 5), a.reduceRight((s, x) => s + x), new Array(3).fill(0)].join()",
    );
    assert_js(
        "2,0,-1,1,2,3".into(),
        "[[1, 2, 1].lastIndexOf(1), [1, 2].lastIndexOf(1, -2), [1].lastIndexOf(2), Array.of(1, 2, 3)].join()",
    );
    assert_js(
        "TypeError".into(),
        "try { Object.freeze([1]).push(2) } catch (e) { e.name }",
    );
    assert_js("1,2".into(), "[1, 2].toString()");
}

#[test]
fn string_and_number_builtins() {
    assert_js(
        "true,005,ababab,a+b-c,a1b3c,2,bc,97,Hi,c,é,x-".into(),
        "
        ['ab'.startsWith('a') && 'ab'.endsWith('b'), '5'.padStart(3, '0'), 'ab'.repeat(3),
         'a-b-c'.replace('-', '+'), 'a-b-c'.replaceAll('-', (m, i) => i), 'abc'.indexOf('c'),
         'abcd'.substring(3, 1), 'ab'.charCodeAt(0), String.fromCharCode(72, 105), 'abc'.at(-1),
         'aé'.at(1), 'x'.padEnd(2, '-')].join()",
    );
    assert_js(
        "-a-b-,[a],ab,1,-1,2".into(),
        "
        ['ab'.replaceAll('', '-'), 'a'.replace('a', '[$&]'), '  ab  '.trimStart().trimEnd(),
         'b'.localeCompare('a'), 'a'.localeCompare('b'), 'abcab'.lastIndexOf('ab') / 1.5].join()",
    );
    assert_js(
        "1.00,3,-2,0.10,ff,0.1,-11,true,false".into(),
        "
        [(1.005).toFixed(2), (2.5).toFixed(0), (-1.5).toFixed(0), (0.1).toFixed(2),
         (255).toString(16), (0.5).toString(2), (-3).toString(2), Number.isInteger(5),
         Number.isSafeInteger(2 ** 53)].join()",
    );
    assert_js(
        true.into(),
        "Number.parseFloat === parseFloat && Math.imul(3, 4) === 12 && Math.clz32(1) === 31 && Math.fround(5.5) === 5.5 && Date.now() > 0",
    );
    assert_error("'a'.repeat(-1)", "RangeError");
    assert_error("(1).toFixed(101)", "RangeError");
}

#[test]
fn maps_and_sets() {
    assert_js(
        "1,2,2|a1b2|3|true,false".into(),
        "
        const m = new Map([['a', 1]]);
        m.set(NaN, 1).set(-0, 2).set('b', 2);
        const values = [m.get(NaN), m.get(0), m.get('b')];
        m.delete(NaN); m.delete(0);
        let s = ''; for (const [k, v] of m) s += k + v;
        const set = new Set([1, 2, 2, 3]);
        [values.join(), s, set.size, [set.has(2), set.has(4)].join()].join('|')",
    );
    assert_js(
        "a:1,b:2|1,2,3|k,v".into(),
        "
        const m = new Map(Object.entries({a: 1, b: 2}));
        const parts = []; m.forEach((v, k) => parts.push(k + ':' + v));
        const s = new Set([3, 1]); s.add(2).delete(3); s.add(3);
        [parts.join(), [...s].sort().join(), [...new Map([['k', 'v']]).entries()][0].join()].join('|')",
    );
    assert_js(0.into(), "const m = new Map([[1, 1]]); m.clear(); m.size");
    assert_error("Map.prototype.get.call({}, 1)", "TypeError");
}

#[test]
fn json() {
    assert_js(
        r#"{"a":[1,"x\n",null,null],"b":{"c":true}}"#.into(),
        "JSON.stringify({a: [1, 'x\\n', undefined, () => 1], b: {c: true}, d: undefined})",
    );
    assert_js(
        "{\n  \"a\": [\n    1\n  ],\n  \"b\": {}\n}".into(),
        "JSON.stringify({a: [1], b: {}}, null, 2)",
    );
    assert_js(
        "1,25,é,true,null,day".into(),
        r#"const v = JSON.parse(' {"a":[1,2.5e1,"\u00e9"],"b":true,"c":null,"d":{"toJSON":1}} ');
        [v.a.join(), v.b, String(v.c), JSON.stringify({toJSON() { return 'day' }}).slice(1, -1)].join()"#,
    );
    assert_js(
        true.into(),
        "const s = {grid: [[0, 2], [4, 0]], score: 12, over: false}; JSON.stringify(JSON.parse(JSON.stringify(s))) === JSON.stringify(s)",
    );
    assert_js(Value::Undefined, "JSON.stringify(undefined)");
    for (script, error) in [
        ("const o = {}; o.o = o; JSON.stringify(o)", "TypeError"),
        ("JSON.parse('{a:1}')", "SyntaxError"),
        ("JSON.parse('[1,]')", "SyntaxError"),
        ("JSON.parse('01')", "SyntaxError"),
    ] {
        assert_error(script, error);
    }
}

#[test]
fn error_messages_name_the_callee() {
    for (script, message) in [
        ("let o = {}; o.method()", "o.method is not a function"),
        ("let o = {a: {}}; o.a.run(1)", "o.a.run is not a function"),
        ("let f = 1; f()", "f is not a function"),
        ("let o = {}; o['x y']()", r#"o["x y"] is not a function"#),
        (
            "let o = {a: {}}; o.a.b.c",
            "o.a.b is undefined, cannot access 'c'",
        ),
        (
            "let o = {}; o.list[0] = 1",
            "o.list is undefined, cannot access '0'",
        ),
        ("new 5", "5 is not a constructor"),
        ("for (const x of 5) {}", "number is not iterable"),
    ] {
        assert_error(script, message);
    }
}

#[test]
fn escapes_names_and_loop_targets() {
    assert_js(
        "ab,😀,\u{fffd},o".into(),
        r"const \u0061b = 'ab'; class C { #\u{6F} = 'o'; get o() { return this.#o; } }
        [ab, '\uD83D\uDE00', '\uD800', new C().o].join()",
    );
    assert_js(
        "f,g,arrow,C,key,x".into(),
        "
        const f = function () {}; let g; g = () => {};
        const { arrow = () => {} } = {};
        var C = class {};
        const o = { key: function () {} };
        class K { x = () => {}; }
        [f.name, g.name, arrow.name, C.name, o.key.name, new K().x.name].join()",
    );
    assert_js(
        "1,2|a,b|ab".into(),
        "
        const pairs = []; let a, b; const o = {};
        for ([a, b] of [[1, 2]]) pairs.push(a, b);
        const keys = []; for (o.key in {a: 1, b: 2}) keys.push(o.key);
        let s = ''; for ({ v: s } of [{ v: 'ab' }]) {}
        [pairs.join(), keys.join(), s].join('|')",
    );
    assert_js(
        r"a\nb|1\n2|a1b|true".into(),
        r"
        const tag = s => s.raw[0] + '|' + s[0].replace('\n', '\\n');
        [tag`a\nb`.split('|')[0], String.raw`1\n${2}`.replace('\\n', '\\n'),
         String.raw({ raw: ['a', 'b'] }, 1), Object.isFrozen((s => s)`x`)].join('|')",
    );
    assert_js(
        "EvalError,TypeError".into(),
        "
        const names = [];
        try { Function('return 1') } catch (e) { names.push(e.name) }
        try { Object.setPrototypeOf(Object.prototype, {}) } catch (e) { names.push(e.name) }
        names.join()",
    );
    assert_error(
        "const a = {}; const b = Object.create(a); Object.setPrototypeOf(a, b)",
        "TypeError",
    );
    assert_error("let \\u0030x = 1", "SyntaxError");
}
