/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::hash::{BuildHasher, RandomState};
use std::rc::Rc;

use indexmap::IndexMap;

use crate::Value;
use crate::heap::{Data, Heap, Kind, Object};
use crate::interpreter::{Flow, Run};
use crate::lexer::Location;
use crate::parser::parse;

/// Persistent, single-threaded JavaScript execution context.
pub struct Context {
    pub(crate) heap: Heap,
    pub(crate) global: Object,
    pub(crate) root: Object,
    pub(crate) prototypes: IndexMap<&'static str, Object>,
    pub(crate) last: Value,
    pub(crate) location: Option<Location>,
    pub(crate) stack: Vec<String>,
    pub(crate) remaining: usize,
    pub(crate) depth_limit: usize,
    pub(crate) random: u64,
    pub(crate) logger: Box<dyn Fn(&str)>,
    hosts: IndexMap<String, Value>,
    depth: usize,
    steps: usize,
    verbose: bool,
}

impl Default for Context {
    fn default() -> Self {
        Self::new()
    }
}

impl Context {
    /// Create an isolated context with the standard builtins.
    pub fn new() -> Self {
        let mut heap = Heap::default();
        let global = heap.alloc(Data::default());
        let root = heap.alloc(Data {
            kind: Kind::Scope,
            parent: Some(global.clone()),
            ..Data::default()
        });
        let mut ctx = Self {
            heap,
            global,
            root,
            prototypes: IndexMap::new(),
            hosts: IndexMap::new(),
            last: Value::Undefined,
            location: None,
            stack: Vec::new(),
            remaining: 0,
            depth_limit: 32,
            random: RandomState::new().hash_one(()) | 1,
            logger: Box::new(|line| println!("{line}")),
            depth: 0,
            steps: 1_000_000,
            verbose: false,
        };
        ctx.install();
        ctx
    }

    /// Print parsed syntax when evaluating source.
    pub const fn set_verbose(&mut self, verbose: bool) {
        self.verbose = verbose;
    }

    /// Set per-evaluation step and call limits. The native stack imposes a hard ceiling.
    pub fn set_limits(&mut self, steps: usize, calls: usize) {
        self.steps = steps;
        self.depth_limit = calls.min(32);
    }

    /// Route console output to the host.
    pub fn set_logger(&mut self, logger: impl Fn(&str) + 'static) {
        self.logger = Box::new(logger);
    }

    /// Reclaim unreachable objects and return the number released.
    pub fn collect_garbage(&mut self) -> usize {
        self.heap.collect()
    }

    /// Create a plain object.
    pub fn object(&mut self) -> Value {
        self.heap.alloc(Data::default()).into()
    }

    /// Create an array of values from this context.
    pub fn array(&mut self, values: Vec<Value>) -> Result<Value, String> {
        self.check(&values)?;
        Ok(self.make_array(values))
    }

    pub(crate) fn make_array(&mut self, values: Vec<Value>) -> Value {
        self.array_slots(values.into_iter().map(Some).collect())
    }

    pub(crate) fn array_slots(&mut self, items: Vec<Option<Value>>) -> Value {
        self.heap
            .alloc(Data {
                kind: Kind::Array(items),
                ..Data::default()
            })
            .into()
    }

    /// Create a stateful host callback. An error becomes a catchable JS Error.
    pub fn function(
        &mut self,
        callback: impl Fn(&[Value]) -> Result<Value, String> + 'static,
    ) -> Value {
        self.heap
            .alloc(Data {
                kind: Kind::Host(Rc::new(callback)),
                ..Data::default()
            })
            .into()
    }

    /// Register a global callback.
    pub fn add_function(
        &mut self,
        name: &str,
        callback: impl Fn(&[Value]) -> Result<Value, String> + 'static,
    ) -> Result<(), String> {
        let value = self.function(callback);
        self.set(name, value)
    }

    pub(crate) fn fixed_global(name: &str) -> bool {
        matches!(name, "undefined" | "Infinity" | "NaN")
    }

    /// Register a host global that survives script reload.
    pub fn set(&mut self, name: &str, value: impl Into<Value>) -> Result<(), String> {
        let value = value.into();
        self.check(std::slice::from_ref(&value))?;
        if Self::fixed_global(name) {
            return Err(format!("cannot replace {name}"));
        }
        self.global.put(name, value.clone());
        self.hosts.insert(name.into(), value);
        Ok(())
    }

    /// Set an object property or an array element.
    pub fn set_property(
        &mut self,
        obj: &Value,
        name: &str,
        value: impl Into<Value>,
    ) -> Result<(), String> {
        let value = value.into();
        self.check(&[obj.clone(), value.clone()])?;
        self.write(obj, name, value).map_err(Flow::message)
    }

    fn check(&self, values: &[Value]) -> Result<(), String> {
        if values.iter().all(|v| self.heap.owns(v)) {
            Ok(())
        } else {
            Err("value belongs to another context".into())
        }
    }

    /// Evaluate a script in the current environment.
    pub fn eval(&mut self, text: &str) -> Result<Value, String> {
        self.eval_named("<script>", text)
    }

    /// Evaluate source with a filename for diagnostics.
    pub fn eval_named(&mut self, file: &str, text: &str) -> Result<Value, String> {
        let (body, vars) = parse(file, text)?;
        if self.verbose {
            println!("{body:#?}");
        }
        self.begin();
        let scope = self.root.clone();
        let result = self.run_body(&scope, &body, &vars);
        let last = std::mem::take(&mut self.last);
        result.map(|()| last).map_err(Flow::message)
    }

    /// Load a replacement script in fresh globals. Restore the prior script on error.
    /// External effects and mutations of host objects are not rolled back.
    pub fn reload(&mut self, file: &str, text: &str) -> Result<Value, String> {
        let global = self.heap.alloc(Data::default());
        let root = self.scope(&global);
        let old_global = std::mem::replace(&mut self.global, global);
        let old_root = std::mem::replace(&mut self.root, root);
        let old_prototypes = std::mem::take(&mut self.prototypes);
        self.install();
        for (name, value) in &self.hosts {
            self.global.put(name, value.clone());
        }
        let result = self.eval_named(file, text);
        if result.is_err() {
            self.global = old_global;
            self.root = old_root;
            self.prototypes = old_prototypes;
        }
        result
    }

    /// Call a loaded function without reparsing its source.
    pub fn call(&mut self, name: &str, args: &[Value]) -> Result<Value, String> {
        self.check(args)?;
        self.begin();
        let root = self.root.clone();
        let f = self.lookup(&root, name).map_err(Flow::message)?;
        self.invoke(f, Value::Undefined, args.to_vec(), false)
            .map_err(Flow::message)
    }

    fn begin(&mut self) {
        self.remaining = self.steps;
        self.last = Value::Undefined;
        self.location = None;
    }

    // Bound the combined depth of blocks, expressions and callback dispatch.
    // Counting JS calls alone misses deeply nested code inside a recursive call.
    pub(crate) fn nested<T>(&mut self, run: impl FnOnce(&mut Self) -> Run<T>) -> Run<T> {
        if self.depth >= 96 {
            return Err(Flow::Limit(self.report("nesting limit exceeded")));
        }
        self.depth += 1;
        let result = run(self);
        self.depth -= 1;
        result
    }

    pub(crate) fn step(&mut self) -> Run<()> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| Flow::Limit(self.report("execution limit exceeded")))?;
        Ok(())
    }

    pub(crate) fn report(&self, message: &str) -> String {
        let mut text = message.to_owned();
        if let Some(at) = &self.location {
            text.push_str(&format!(" at {at}"));
        }
        for frame in self.stack.iter().rev() {
            text.push_str(&format!("\n    at {frame}"));
        }
        text
    }
}
