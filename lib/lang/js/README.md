# js

A small, synchronous JavaScript interpreter for Rust applications. Load a script
once, then call its functions when the game advances or a lighting cue arrives.
Rust supplies time, input and I/O.

## Embedding

```rust
use std::cell::Cell;
use std::rc::Rc;

use js::{Context, Value};

let mut js = Context::new();
let intensity = Rc::new(Cell::new(0.0));
let output = intensity.clone();
js.add_function("setIntensity", move |args| {
    let Some(Value::Number(level)) = args.first() else {
        return Err("expected a number".into());
    };
    output.set(level.clamp(0.0, 1.0));
    Ok(Value::Undefined)
})?;

js.eval_named("pulse.js", r#"
    let phase = 0;
    function update(dt, speed = 1) {
        phase += dt * speed;
        setIntensity((Math.sin(phase) + 1) / 2);
    }
"#)?;
js.call("update", &[0.0.into()])?;
assert_eq!(intensity.get(), 0.5);
js.call("update", &[0.25.into(), 2.0.into()])?;
assert!(intensity.get() > 0.5);
# Ok::<(), String>(())
```

Use `Context::object`, `array`, `function` and `set_property` to build host
objects. Register globals with `set`. Read returned data with `Value::get`,
`keys` and `elements`. A callback returning `Err` throws a JS Error.
`set_logger` redirects console output and `inspect` formats values like a
developer console.

## Execution model

- Each context has its own globals and lexical bindings. Repeated `eval` calls
  share them. `reload` starts with fresh script state and registered host globals.
  On failure the previous script stays active. Host calls and mutations of
  shared objects can still take effect during a failed load.
- Scripts run on the calling thread. Ordinary calls use the global object as
  the default receiver. Detached class methods receive `undefined` unless the
  caller supplies a receiver. Arrows capture `this` and `arguments`. Assigning
  an undeclared name creates a global. There is no separate strict mode.
- Semicolons can be omitted at statement boundaries before a newline, closing
  brace or end of input. A newline after `return` ends the return statement.
  A following `(` or `[` can continue an expression across lines.
- A context owns its objects, arrays and functions. Cloning a handle preserves
  identity. Rust-held handles keep values alive during collection. Dropping
  the context clears its objects. Handles cannot cross contexts.
- Collection runs periodically during allocation. Call `collect_garbage` to
  reclaim unreachable cycles explicitly.
- `set_limits` sets the step and call budgets per evaluation or host call.
  Defaults are 1,000,000 steps and 32 nested calls. Limit failures bypass JS
  exception handlers. Syntax nesting, execution depth and array growth have
  additional limits. Host functions run to completion. The interpreter has no
  memory or wall-clock isolation and is intended for trusted scripts.

## Language subset

The [tests](tests/) cover lexical closures, loops, plain objects, constructors,
prototype lookup, default and rest parameters, spread, templates, optional
chaining, nullish coalescing, exceptions and common builtins. Also covered:

- Array and object destructuring in declarations, parameters, loop heads,
  catch clauses and assignments.
- Classes with `extends`, `super`, static members, accessors, public fields
  and `#private` members. A class can extend a function, `Error` or `Map`.
- Object literal accessors, `delete`, tagged templates with raw strings,
  numeric separators and Unicode escapes in identifiers.
- `JSON`, `Map`, `Set`, `bind`, `String.raw`, `Date.now` and the common ES2015 to ES2022
  `Object`, `Array`, `String`, `Number` and `Math` functions.

Strings use Unicode scalar indexing. Some coercions, property enumeration,
sparse arrays, prototype details and syntax errors differ from ECMAScript.
Private names are hidden properties without brand checks. Map and Set
`keys`, `values` and `entries` return arrays. `JSON.stringify` has no replacer
and `JSON.parse` has no reviver. `Object.defineProperty` supports values,
accessors and enumerability. Array methods require an array receiver and
there are no primitive wrapper objects such as `new Number(1)`.
Generators, iterator protocols, symbols, modules, promises, regular
expressions, `Date` objects, dynamic code evaluation and browser APIs are
outside the subset.

Run `cargo run -p js` for the REPL or `cargo run -p js -- 'Math.sqrt(9)'`
for a single expression.

## Checking the scripting baseline

`cargo xtask check-rust` clones the Test262 revision pinned in
[tests/data/test262-revision.txt](tests/data/test262-revision.txt) into
`.cache/git/js/test262/<commit>/`, which `cargo xtask clean` keeps. The first
clone requires internet access and Git with `git clone --revision` support.
Once the checkout exists, `cargo test -p js` runs the full suite, including the
6,132 selected Test262 scripts, host integration, execution limits and
regression tests.

The [runner](tests/test262.rs) evaluates each script in a fresh context with
the upstream assertion helpers. It runs non-strict scripts only, including
537 cases that must fail to parse. Every selected case must pass.

Cases come from the directories of supported syntax and builtins. A case is
left out when its metadata requires strict mode, modules, async code, an
unsupported feature or a harness file other than `compareArray.js`. Cases that
depend on a documented difference are also left out, such as property
descriptors, regular expressions, symbols, `eval`, primitive wrapper objects,
array methods on array-like objects, private name brand checks and early
errors for private names and class field initializers.

The runner reads the scripts and harness directly from the checkout. To extend
coverage, check the script's harness requirements, add its path relative to the
upstream `test/` directory to the sorted [case list](tests/data/test262-cases.txt)
and update the counts in the runner.

### Optional stress and comparison tests

Run from the workspace root with Node.js available.

```sh
cargo test --release -p js --lib --test baseline -- --ignored --nocapture
```

- [Node comparisons](tests/data/differential.mjs) check 100,000 distinct seeded
  programs for matching primitive results or error names. Programs expose
  mutations and callback order through their return values.
- One million seeded token sequences exercise parsing and bounded execution.
  Each context must still evaluate a known expression afterwards.
- One million game ticks and 10,000 reloads check state and live object counts
  after garbage collection. Process memory is not measured.

## License

Copyright © 2023-2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
