/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fmt;
use std::rc::Rc;

use indexmap::IndexMap;

use crate::Value;
use crate::parser::Function;

pub(crate) type Host = Rc<dyn Fn(&[Value]) -> Result<Value, String>>;

#[derive(Clone, Default)]
pub(crate) enum Kind {
    #[default]
    Plain,
    Array(Vec<Option<Value>>),
    Function {
        code: Rc<Function>,
        scope: Object,
        // Object whose prototype `super` property lookups start from.
        home: Option<Object>,
    },
    Bound {
        target: Value,
        this: Value,
        args: Vec<Value>,
    },
    Builtin(&'static str),
    Host(Host),
    // Getter and setter stored as a property value.
    Accessor(Option<Value>, Option<Value>),
    // Map entries, or Set entries with the value repeated as key.
    Map {
        entries: IndexMap<Key, (Value, Value)>,
        set: bool,
    },
    Scope,
    Frame,
}

/// SameValueZero identity of a Map key or Set value.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Undefined,
    Null,
    Boolean(bool),
    Number(u64),
    String(String),
    // Entries hold the object, so its address stays unique while stored.
    Object(usize),
}

impl From<&Value> for Key {
    fn from(value: &Value) -> Self {
        match value {
            Value::Undefined => Self::Undefined,
            Value::Null => Self::Null,
            Value::Boolean(b) => Self::Boolean(*b),
            Value::Number(n) if n.is_nan() => Self::Number(f64::NAN.to_bits()),
            Value::Number(n) => Self::Number((n + 0.0).to_bits()),
            Value::String(s) => Self::String(s.clone()),
            Value::Object(obj) => Self::Object(Rc::as_ptr(&obj.0) as usize),
            Value::NativeFunction(f) => Self::Object(*f as usize),
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Data {
    pub kind: Kind,
    pub props: IndexMap<String, Value>,
    // Initial builtin, function and class properties are non-enumerable,
    // as are later properties defined without enumeration.
    pub hidden: usize,
    pub hidden_keys: HashSet<String>,
    // Prototype for objects, enclosing environment for lexical scopes.
    pub parent: Option<Object>,
    // An object without a parent inherits from its builtin prototype unless
    // it was created with a null prototype.
    pub orphan: bool,
    pub frozen: bool,
    pub lexical: IndexMap<String, bool>,
}

impl Data {
    pub(crate) fn hidden(&self, key: &str) -> bool {
        self.props
            .get_index_of(key)
            .is_some_and(|i| i < self.hidden || self.hidden_keys.contains(key))
    }

    pub(crate) fn accessor(&self, key: &str) -> Option<(Option<Value>, Option<Value>)> {
        match self.props.get(key) {
            Some(Value::Object(obj)) => match &obj.read().kind {
                Kind::Accessor(get, set) => Some((get.clone(), set.clone())),
                _ => None,
            },
            _ => None,
        }
    }
}

struct Node {
    data: RefCell<Data>,
    incoming: Cell<usize>,
    marked: Cell<bool>,
    owner: Rc<()>,
}

/// Identity of a JS object owned by a context.
#[derive(Clone)]
pub struct Object(Rc<Node>);

impl PartialEq for Object {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for Object {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Object({:p})", Rc::as_ptr(&self.0))
    }
}

impl Object {
    pub(crate) fn read(&self) -> std::cell::Ref<'_, Data> {
        self.0.data.borrow()
    }
    pub(crate) fn write(&self) -> std::cell::RefMut<'_, Data> {
        self.0.data.borrow_mut()
    }

    pub(crate) fn put(&self, key: &str, value: impl Into<Value>) {
        self.write().props.insert(key.into(), value.into());
    }

    pub(crate) fn hide_initial_properties(&self) {
        let mut data = self.write();
        data.hidden = data.props.len();
    }

    pub(crate) fn hide(&self, key: &str, hidden: bool) {
        let mut data = self.write();
        if hidden {
            data.hidden_keys.insert(key.into());
        } else {
            data.hidden_keys.remove(key);
        }
    }

    pub(crate) fn remove(&self, key: &str) -> bool {
        let mut data = self.write();
        if data.frozen {
            return false;
        }
        if let Kind::Array(items) = &mut data.kind {
            if key == "length" {
                return false;
            }
            if let Some(slot) = index(key).and_then(|i| items.get_mut(i)) {
                *slot = None;
                return true;
            }
        }
        if let Some(i) = data.props.get_index_of(key) {
            if i < data.hidden {
                data.hidden -= 1;
            }
            data.hidden_keys.remove(key);
            data.props.shift_remove_index(i);
        }
        true
    }

    pub(crate) fn own(&self, key: &str) -> Option<Value> {
        let data = self.read();
        if let Kind::Array(items) = &data.kind {
            if key == "length" {
                return Some(items.len().into());
            }
            if let Some(i) = index(key) {
                return items.get(i).cloned().flatten();
            }
        }
        let value = data.props.get(key).cloned();
        if value.is_none() && key == "name" {
            // Function names are read from their code unless reassigned.
            return match &data.kind {
                Kind::Function { code, .. } => Some(code.name.as_str().into()),
                Kind::Builtin(name) => Some(name.rsplit('.').next().unwrap_or(name).into()),
                _ => None,
            };
        }
        value
    }

    pub(crate) fn keys(&self) -> Vec<String> {
        let data = self.read();
        let mut keys = Vec::new();
        if let Kind::Array(items) = &data.kind {
            for (i, item) in items.iter().enumerate() {
                if item.is_some() {
                    keys.push(i.to_string());
                }
            }
        }
        keys.extend(
            data.props
                .keys()
                .skip(data.hidden)
                .filter(|key| !data.hidden_keys.contains(*key) && !key.starts_with('#'))
                .cloned(),
        );
        keys.sort_by_key(|key| index(key).unwrap_or(usize::MAX));
        keys
    }

    fn trace(&self, mut visit: impl FnMut(&Self)) {
        let data = self.read();
        if let Some(parent) = &data.parent {
            visit(parent);
        }
        if let Kind::Function { scope, home, .. } = &data.kind {
            visit(scope);
            if let Some(home) = home {
                visit(home);
            }
        }
        let mut values = |items: &mut dyn Iterator<Item = &Value>| {
            for item in items {
                if let Value::Object(obj) = item {
                    visit(obj);
                }
            }
        };
        match &data.kind {
            Kind::Bound { target, this, args } => {
                values(&mut [target, this].into_iter().chain(args));
            }
            Kind::Accessor(get, set) => values(&mut get.iter().chain(set)),
            Kind::Map { entries, .. } => values(&mut entries.values().flat_map(|(k, v)| [k, v])),
            Kind::Array(items) => values(&mut items.iter().flatten()),
            _ => {}
        }
        values(&mut data.props.values());
    }
}

pub(crate) fn index(key: &str) -> Option<usize> {
    if key.starts_with('+') || (key.len() > 1 && key.starts_with('0')) {
        return None;
    }
    key.parse::<u32>()
        .ok()
        .filter(|n| *n != u32::MAX)
        .map(|n| n as usize)
}

#[derive(Default)]
pub(crate) struct Heap {
    owner: Rc<()>,
    nodes: Vec<Object>,
    threshold: usize,
}

impl Heap {
    pub(crate) fn owns(&self, value: &Value) -> bool {
        !matches!(value, Value::Object(o) if !Rc::ptr_eq(&self.owner,&o.0.owner))
    }

    pub(crate) fn alloc(&mut self, data: Data) -> Object {
        if self.nodes.len() >= self.threshold {
            self.collect();
        }
        let obj = Object(Rc::new(Node {
            data: RefCell::new(data),
            incoming: Cell::new(0),
            marked: Cell::new(false),
            owner: self.owner.clone(),
        }));
        self.nodes.push(obj.clone());
        obj
    }

    // Subtract heap edges from the strong counts. Remaining references are
    // roots held by Rust, including the interpreter stack and host handles.
    pub(crate) fn collect(&mut self) -> usize {
        for obj in &self.nodes {
            obj.0.incoming.set(1);
            obj.0.marked.set(false);
        }
        for obj in &self.nodes {
            obj.trace(|child| child.0.incoming.set(child.0.incoming.get() + 1));
        }
        let mut pending = Vec::new();
        for obj in &self.nodes {
            if Rc::strong_count(&obj.0) > obj.0.incoming.get() {
                obj.0.marked.set(true);
                pending.push(obj.clone());
            }
        }
        while let Some(obj) = pending.pop() {
            obj.trace(|child| {
                if !child.0.marked.replace(true) {
                    pending.push(child.clone());
                }
            });
        }
        let before = self.nodes.len();
        self.nodes.retain(|obj| {
            if obj.0.marked.get() {
                return true;
            }
            *obj.write() = Data::default();
            false
        });
        self.threshold = self.nodes.len() * 2 + 256;
        before - self.nodes.len()
    }
}

impl Drop for Heap {
    fn drop(&mut self) {
        for obj in &self.nodes {
            *obj.write() = Data::default();
        }
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use crate::{Context, Value};

    #[test]
    #[ignore = "long-running embedding check"]
    fn sustained_execution() -> Result<(), String> {
        let mut ctx = Context::new();
        let script = "
            let frame = 0;
            const actors = [{ x: 0 }, { x: 1 }];
            function tick(dt) {
                actors.forEach(actor => actor.x += dt);
                const cycle = { read: () => actors[0].x };
                cycle.self = cycle;
                return ++frame + cycle.read();
            }
        ";
        ctx.reload("game.js", script)?;
        ctx.collect_garbage();
        let live = ctx.heap.nodes.len();
        for frame in 1..=1_000_000 {
            let value = ctx.call("tick", &[Value::Number(0.25)])?;
            assert_eq!(value, Value::Number(f64::from(frame) * 1.25));
            if frame % 10_000 == 0 {
                ctx.collect_garbage();
                assert_eq!(ctx.heap.nodes.len(), live, "frame {frame}");
            }
        }
        for reload in 1..=10_000 {
            ctx.reload("game.js", script)?;
            assert_eq!(
                ctx.call("tick", &[Value::Number(0.25)])?,
                Value::Number(1.25)
            );
            ctx.collect_garbage();
            assert_eq!(ctx.heap.nodes.len(), live, "reload {reload}");
        }
        println!("1,000,000 ticks and 10,000 reloads, {live} live heap objects after collection");
        Ok(())
    }
}
