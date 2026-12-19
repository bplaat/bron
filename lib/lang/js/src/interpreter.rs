/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::rc::Rc;

use crate::heap::{Data, Kind, Object};
use crate::parser::{
    Class, Decl, Expression as E, Function, FunctionKind, MemberKind, Pattern, Statement as S, Stmt,
};
use crate::{Context, Value};

pub(crate) type Run<T> = Result<T, Flow>;

pub(crate) enum Flow {
    Break(String),
    Continue(String),
    Return(Value),
    Throw(Value, String),
    Limit(String),
    ShortCircuit,
}

impl Flow {
    pub(crate) fn message(self) -> String {
        match self {
            Self::Throw(_, message) | Self::Limit(message) => message,
            Self::Break(_) | Self::Continue(_) => "SyntaxError: invalid loop control".into(),
            Self::Return(_) => "SyntaxError: invalid return".into(),
            Self::ShortCircuit => "TypeError: invalid optional chain".into(),
        }
    }
}

impl Context {
    pub(crate) fn error_object(&mut self, name: &str, message: &str) -> Value {
        let obj = self.heap.alloc(Data {
            parent: self.prototypes.get(name).cloned(),
            ..Data::default()
        });
        obj.put("name", name);
        obj.put("message", message);
        obj.put("stack", self.report(&format!("{name}: {message}")));
        obj.hide_initial_properties();
        obj.into()
    }

    pub(crate) fn error(&mut self, name: &str, message: &str) -> Flow {
        Flow::Throw(
            self.error_object(name, message),
            self.report(&format!("{name}: {message}")),
        )
    }

    pub(crate) fn type_error(&mut self, message: &str) -> Flow {
        self.error("TypeError", message)
    }

    pub(crate) fn scope(&mut self, parent: &Object) -> Object {
        self.heap.alloc(Data {
            kind: Kind::Scope,
            parent: Some(parent.clone()),
            ..Data::default()
        })
    }

    pub(crate) fn binding(scope: &Object, name: &str) -> Option<Object> {
        let mut current = Some(scope.clone());
        while let Some(obj) = current {
            let data = obj.read();
            if data.props.contains_key(name) || data.lexical.contains_key(name) {
                return Some(obj.clone());
            }
            current = data.parent.clone();
        }
        None
    }

    pub(crate) fn lookup(&mut self, scope: &Object, name: &str) -> Run<Value> {
        let Some(owner) = Self::binding(scope, name) else {
            return Err(self.error("ReferenceError", &format!("{name} is not defined")));
        };
        owner
            .own(name)
            .ok_or_else(|| self.error("ReferenceError", &format!("{name} is not initialized")))
    }

    fn reserve(&mut self, scope: &Object, name: &str, immutable: bool) -> Run<()> {
        if scope.read().lexical.contains_key(name)
            || scope.read().props.contains_key(name)
            || (scope == &self.root
                && (Self::fixed_global(name) || self.global.read().lexical.contains_key(name)))
        {
            return Err(self.error("SyntaxError", &format!("duplicate binding {name}")));
        }
        scope.write().lexical.insert(name.into(), immutable);
        Ok(())
    }

    fn prepare(&mut self, scope: &Object, nodes: &[Stmt]) -> Run<()> {
        for node in nodes {
            self.location = Some(node.at.clone());
            match &*node.kind {
                S::Declare(kind, decls) if *kind != Decl::Var => {
                    let mut names = Vec::new();
                    for (pattern, _) in decls {
                        pattern.names(&mut names);
                    }
                    for name in names {
                        self.reserve(scope, &name, *kind == Decl::Const)?;
                    }
                }
                S::Class(class) => self.reserve(scope, &class.name, false)?,
                S::Function(code)
                    if scope.read().lexical.contains_key(&code.name)
                        || (scope == &self.root && Self::fixed_global(&code.name)) =>
                {
                    return Err(self.error("SyntaxError", "conflicting function declaration"));
                }
                S::Function(code)
                    if scope != &self.root && matches!(scope.read().kind, Kind::Scope) =>
                {
                    self.reserve(scope, &code.name, false)?
                }
                _ => {}
            }
        }
        for node in nodes {
            if let S::Function(code) = &*node.kind {
                self.location = Some(node.at.clone());
                let target = if scope == &self.root {
                    self.global.clone()
                } else {
                    scope.clone()
                };
                let f = self.closure(code, scope);
                if scope == &self.root {
                    target.write().lexical.insert(code.name.clone(), false);
                }
                target.put(&code.name, f);
            }
        }
        Ok(())
    }

    pub(crate) fn run_body(&mut self, scope: &Object, nodes: &[Stmt], vars: &[String]) -> Run<()> {
        // A rejected script must not leave new bindings in a persistent context.
        for name in vars {
            if scope.read().lexical.contains_key(name) {
                return Err(self.error("SyntaxError", &format!("conflicting declaration {name}")));
            }
        }
        let count = scope.read().lexical.len();
        if let Err(error) = self.prepare(scope, nodes) {
            scope.write().lexical.truncate(count);
            return Err(error);
        }
        let target = if scope == &self.root {
            &self.global
        } else {
            scope
        };
        for name in vars {
            if scope == &self.root {
                target.write().lexical.insert(name.clone(), false);
            }
            target.write().props.entry(name.clone()).or_default();
        }
        for node in nodes {
            self.statement(scope, node)?;
        }
        Ok(())
    }

    fn statement(&mut self, scope: &Object, node: &Stmt) -> Run<()> {
        self.location = Some(node.at.clone());
        self.step()?;
        match self.nested(|ctx| ctx.execute(scope, node)) {
            Err(Flow::Break(target)) if !node.label.is_empty() && target == node.label => Ok(()),
            result => result,
        }
    }

    fn execute(&mut self, scope: &Object, node: &Stmt) -> Run<()> {
        match &*node.kind {
            S::Empty | S::Function(_) => {}
            S::Expr(expr) => self.last = self.eval_expr(scope, expr)?,
            S::Block(nodes) => {
                let child = self.scope(scope);
                self.run_body(&child, nodes, &[])?;
            }
            S::Declare(kind, decls) => {
                for (pattern, expr) in decls {
                    let value = match (expr, pattern) {
                        (Some(expr), Pattern::Target(target))
                            if let E::Name(name) = &*target.kind =>
                        {
                            self.named(scope, expr, name)?
                        }
                        (Some(expr), _) => self.eval_expr(scope, expr)?,
                        (None, _) if *kind == Decl::Var => continue,
                        (None, _) => Value::Undefined,
                    };
                    self.bind(scope, pattern, value, Some(*kind))?;
                }
            }
            S::Class(class) => {
                let value = self.class(scope, class)?;
                scope.put(&class.name, value);
            }
            S::If(test, yes, no) => {
                if self.eval_expr(scope, test)?.is_truthy() {
                    self.statement(scope, yes)?;
                } else if let Some(no) = no {
                    self.statement(scope, no)?;
                }
            }
            S::Switch(expr, cases, nodes) => {
                let value = self.eval_expr(scope, expr)?;
                let child = self.scope(scope);
                self.prepare(&child, nodes)?;
                let mut start = nodes.len();
                for (test, offset) in cases {
                    if let Some(test) = test {
                        if self.eval_expr(&child, test)? == value {
                            start = *offset;
                            break;
                        }
                    } else {
                        start = *offset;
                    }
                }
                for stmt in &nodes[start..] {
                    match self.statement(&child, stmt) {
                        Err(Flow::Break(label)) if label.is_empty() => break,
                        result => result?,
                    }
                }
            }
            S::Loop(init, test, update, body, post) => {
                let mut child = self.scope(scope);
                if let Some(init) = init {
                    self.run_body(&child, std::slice::from_ref(init), &[])?;
                }
                // Closures from the initializer retain the original let bindings.
                let per_iteration = init
                    .as_ref()
                    .is_some_and(|stmt| matches!(*stmt.kind, S::Declare(Decl::Let, _)));
                let mut first = true;
                loop {
                    self.step()?;
                    if per_iteration {
                        let next = child.read().clone();
                        child = self.heap.alloc(next);
                    }
                    if !first && let Some(update) = update {
                        self.eval_expr(&child, update)?;
                    }
                    if !(*post && first)
                        && let Some(test) = test
                        && !self.eval_expr(&child, test)?.is_truthy()
                    {
                        break;
                    }
                    first = false;
                    if !self.iteration(&child, body, &node.label)? {
                        break;
                    }
                }
            }
            S::Each(kind, pattern, of, expr, body) => {
                let lexical = matches!(kind, Some(Decl::Let | Decl::Const));
                let mut names = Vec::new();
                pattern.names(&mut names);
                let value = if lexical {
                    let head = self.scope(scope);
                    for name in &names {
                        self.reserve(&head, name, *kind == Some(Decl::Const))?;
                    }
                    self.eval_expr(&head, expr)?
                } else {
                    self.eval_expr(scope, expr)?
                };
                let values = if *of {
                    self.iterable(&value)?
                } else {
                    Box::new(self.enumerable_keys(&value).into_iter().map(Value::from))
                };
                for value in values {
                    let child = self.scope(scope);
                    if lexical {
                        for name in &names {
                            self.reserve(&child, name, *kind == Some(Decl::Const))?;
                        }
                        self.bind(&child, pattern, value, Some(Decl::Let))?;
                    } else {
                        self.bind(scope, pattern, value, *kind)?;
                    }
                    if !self.iteration(&child, body, &node.label)? {
                        break;
                    }
                }
            }
            S::Break(label) => return Err(Flow::Break(label.clone())),
            S::Continue(label) => return Err(Flow::Continue(label.clone())),
            S::Return(expr) => {
                return Err(Flow::Return(match expr {
                    Some(expr) => self.eval_expr(scope, expr)?,
                    None => Value::Undefined,
                }));
            }
            S::Throw(expr) => {
                let value = self.eval_expr(scope, expr)?;
                // Uncaught objects without a stack report through their toString.
                let message = match value.get("stack") {
                    Some(stack) => stack.js_string(),
                    None => {
                        let text = match self.string_of(value.clone()) {
                            Ok(text) => text,
                            Err(_) => value.js_string(),
                        };
                        self.report(&text)
                    }
                };
                return Err(Flow::Throw(value, message));
            }
            S::Try(body, catch, finally) => {
                let child = self.scope(scope);
                let mut result = self.run_body(&child, body, &[]);
                if let (Err(Flow::Throw(value, _)), Some((binding, body))) = (&result, catch) {
                    let child = self.scope(scope);
                    result = match binding {
                        Some(pattern) => self.bind(&child, pattern, value.clone(), Some(Decl::Let)),
                        None => Ok(()),
                    }
                    .and_then(|()| self.run_body(&child, body, &[]));
                }
                if matches!(result, Err(Flow::Limit(_))) {
                    return result;
                }
                if let Some(body) = finally {
                    let child = self.scope(scope);
                    let previous = self.last.clone();
                    self.run_body(&child, body, &[])?;
                    self.last = previous;
                }
                return result;
            }
        }
        Ok(())
    }

    fn iteration(&mut self, scope: &Object, body: &Stmt, label: &str) -> Run<bool> {
        match self.statement(scope, body) {
            Err(Flow::Continue(target)) if target.is_empty() || target == label => Ok(true),
            Err(Flow::Break(target)) if target.is_empty() || target == label => Ok(false),
            result => result.map(|()| true),
        }
    }

    pub(crate) fn declare_var(&mut self, scope: &Object, name: &str, value: Value) -> Run<()> {
        let owner = Self::binding(scope, name).unwrap_or_else(|| self.global.clone());
        if owner != self.global && owner.read().lexical.contains_key(name) {
            return Err(self.error("SyntaxError", "conflicting var"));
        }
        if owner != self.global || !Self::fixed_global(name) {
            owner.put(name, value);
        }
        Ok(())
    }

    pub(crate) fn closure(&mut self, code: &Rc<Function>, scope: &Object) -> Value {
        let obj = self.heap.alloc(Data {
            kind: Kind::Function {
                code: code.clone(),
                scope: scope.clone(),
                home: None,
            },
            ..Data::default()
        });
        let length = code
            .params
            .iter()
            .take_while(|param| !matches!(param, Pattern::Default(..)))
            .count();
        obj.put("length", length);
        if code.kind.constructible() {
            let proto = self.heap.alloc(Data::default());
            proto.put("constructor", obj.clone());
            proto.hide_initial_properties();
            obj.put("prototype", proto);
        }
        obj.hide_initial_properties();
        obj.into()
    }

    // A method closure whose `super` lookups start above `home`.
    fn method(&mut self, code: &Rc<Function>, scope: &Object, home: &Object) -> Value {
        let f = self.closure(code, scope);
        if let Value::Object(obj) = &f
            && let Kind::Function { home: slot, .. } = &mut obj.write().kind
        {
            *slot = Some(home.clone());
        }
        f
    }

    pub(crate) fn class(&mut self, scope: &Object, class: &Class) -> Run<Value> {
        let parent = match &class.parent {
            Some(expr) => {
                let parent = self.eval_expr(scope, expr)?;
                if !matches!(parent, Value::Null) && !parent.constructible() {
                    return Err(self.type_error(&format!(
                        "class {} extends a value that is not a constructor",
                        class.name
                    )));
                }
                Some(parent)
            }
            None => None,
        };
        let inner = self.scope(scope);
        let ctor = self.closure(&class.constructor, &inner);
        let Value::Object(ctor_obj) = &ctor else {
            unreachable!()
        };
        let Some(Value::Object(proto)) = ctor_obj.own("prototype") else {
            unreachable!()
        };
        if let Kind::Function { home, .. } = &mut ctor_obj.write().kind {
            *home = Some(proto.clone());
        }
        match parent {
            Some(Value::Object(parent)) => {
                match self.property(&parent.clone().into(), "prototype") {
                    Some(Value::Object(parent_proto)) => proto.write().parent = Some(parent_proto),
                    Some(Value::Null) => proto.write().orphan = true,
                    _ => return Err(self.type_error("invalid parent prototype")),
                }
                ctor_obj.write().parent = Some(parent);
            }
            Some(_) => proto.write().orphan = true,
            None => {}
        }
        if !class.name.is_empty() {
            inner.write().lexical.insert(class.name.clone(), true);
            inner.put(&class.name, ctor.clone());
        }
        let mut statics = Vec::new();
        for member in &class.members {
            let key = self.eval_expr(&inner, &member.key)?.js_string();
            let target = if member.is_static { ctor_obj } else { &proto };
            match &member.kind {
                MemberKind::Method(code) => {
                    let f = self.method(code, &inner, target);
                    target.put(&key, f);
                }
                MemberKind::Get(code) => {
                    let f = self.method(code, &inner, target);
                    self.define_accessor(target, &key, Some(f), None);
                }
                MemberKind::Set(code) => {
                    let f = self.method(code, &inner, target);
                    self.define_accessor(target, &key, None, Some(f));
                }
                MemberKind::Field(init) => {
                    statics.push((key, init));
                    continue;
                }
            }
            target.hide(&key, true);
        }
        for (key, init) in statics {
            let frame = self.method_frame(&inner, &ctor, ctor_obj);
            let value = match init {
                Some(expr) => self.named(&frame, expr, &key)?,
                None => Value::Undefined,
            };
            ctor_obj.put(&key, value);
        }
        Ok(ctor)
    }

    fn method_frame(&mut self, scope: &Object, this: &Value, home: &Object) -> Object {
        let frame = self.heap.alloc(Data {
            kind: Kind::Frame,
            parent: Some(scope.clone()),
            ..Data::default()
        });
        frame.put("this", this.clone());
        frame.put("%home", home.clone());
        frame
    }

    // Define the instance fields of a class constructor on `this`.
    pub(crate) fn init_fields(&mut self, ctor: &Object, this: &Value) -> Run<()> {
        let Kind::Function { code, scope, home } = ctor.read().kind.clone() else {
            return Ok(());
        };
        let (Some(home), Value::Object(obj)) = (home, this) else {
            return Ok(());
        };
        if code.fields.is_empty() {
            return Ok(());
        }
        let frame = self.method_frame(&scope, this, &home);
        for (key, init) in &code.fields {
            let key = self.eval_expr(&frame, key)?.js_string();
            let value = match init {
                Some(expr) => self.named(&frame, expr, &key)?,
                None => Value::Undefined,
            };
            obj.put(&key, value);
        }
        Ok(())
    }

    // Run a parent constructor on an existing `this` for `super(...)`.
    pub(crate) fn construct(&mut self, f: Value, this: &Value, args: Vec<Value>) -> Run<()> {
        let Value::Object(obj) = &f else {
            return Err(self.type_error("super constructor is not a constructor"));
        };
        let kind = obj.read().kind.clone();
        match kind {
            Kind::Function { code, scope, home } if code.kind.constructible() => {
                if code.kind == FunctionKind::Constructor && !code.derived {
                    self.init_fields(obj, this)?;
                }
                self.call_code(obj, &code, scope, home, this, args)?;
            }
            Kind::Bound {
                target,
                args: bound,
                ..
            } => return self.construct(target, this, bound.into_iter().chain(args).collect()),
            Kind::Builtin(_) if f.constructible() => {
                // Adopt the state of a builtin instance such as an Error or a Map.
                let made = self.invoke(f, Value::Undefined, args, true)?;
                if let (Value::Object(made), Value::Object(this)) = (&made, this)
                    && made != this
                {
                    let data = made.read();
                    let mut target = this.write();
                    target.kind = data.kind.clone();
                    for (key, value) in &data.props {
                        if key != "name" {
                            target.props.insert(key.clone(), value.clone());
                            if data.hidden(key) {
                                target.hidden_keys.insert(key.clone());
                            }
                        }
                    }
                }
            }
            _ => return Err(self.type_error("super constructor is not a constructor")),
        }
        Ok(())
    }

    pub(crate) fn invoke(
        &mut self,
        f: Value,
        receiver: Value,
        args: Vec<Value>,
        new: bool,
    ) -> Run<Value> {
        self.step()?;
        if self.stack.len() >= self.depth_limit {
            return Err(Flow::Limit(self.report("recursion limit exceeded")));
        }
        if new && !f.constructible() {
            return Err(self.type_error("function is not a constructor"));
        }
        if let Value::NativeFunction(callback) = f {
            let result = callback(&args);
            return self.host_result(result);
        }
        let Value::Object(obj) = &f else {
            return Err(self.type_error("not a function"));
        };
        let kind = obj.read().kind.clone();
        match kind {
            Kind::Host(callback) => {
                let value = callback(&args).map_err(|s| self.error("Error", &s))?;
                self.host_result(value)
            }
            Kind::Builtin(name) => self.nested(|ctx| ctx.builtin(name, receiver, args)),
            Kind::Bound {
                target,
                this,
                args: bound,
            } => {
                let this = if new { Value::Undefined } else { this };
                self.invoke(target, this, bound.into_iter().chain(args).collect(), new)
            }
            Kind::Function { code, scope, home } => {
                if code.kind == FunctionKind::Constructor && !new {
                    return Err(self.type_error(&format!(
                        "class constructor {} cannot be invoked without 'new'",
                        code.name
                    )));
                }
                let this = if new {
                    let parent = match obj.own("prototype") {
                        Some(Value::Object(proto)) => Some(proto),
                        _ => None,
                    };
                    self.heap
                        .alloc(Data {
                            parent,
                            ..Data::default()
                        })
                        .into()
                } else if receiver.nullish() && code.kind != FunctionKind::ClassMethod {
                    self.global.clone().into()
                } else {
                    receiver
                };
                if new && code.kind == FunctionKind::Constructor && !code.derived {
                    self.init_fields(obj, &this)?;
                }
                Ok(
                    match self.call_code(obj, &code, scope, home, &this, args)? {
                        Some(value) if !new || matches!(value, Value::Object(_)) => value,
                        _ if new => this,
                        _ => Value::Undefined,
                    },
                )
            }
            _ => Err(self.type_error("not a function")),
        }
    }

    // Run a function body and return the value of an explicit return.
    fn call_code(
        &mut self,
        f: &Object,
        code: &Rc<Function>,
        scope: Object,
        home: Option<Object>,
        this: &Value,
        args: Vec<Value>,
    ) -> Run<Option<Value>> {
        let frame = self.heap.alloc(Data {
            kind: Kind::Frame,
            parent: Some(scope),
            ..Data::default()
        });
        if code.kind != FunctionKind::Arrow {
            frame.put("this", this.clone());
            frame.put("arguments", self.make_array(args.clone()));
        }
        if let Some(home) = home {
            frame.put("%home", home);
        }
        if code.kind == FunctionKind::Constructor {
            frame.put("%ctor", f.clone());
        }
        let at = self.location.clone();
        let label = if code.name.is_empty() {
            "<anonymous>"
        } else {
            &code.name
        };
        self.stack.push(
            at.as_ref()
                .map_or_else(|| label.to_owned(), |at| format!("{label} ({at})")),
        );
        let previous = std::mem::take(&mut self.last);
        let result = self.run_function(code, &frame, args);
        self.last = previous;
        self.stack.pop();
        self.location = at;
        match result {
            Ok(()) => Ok(None),
            Err(Flow::Return(value)) => Ok(Some(value)),
            Err(Flow::Break(_) | Flow::Continue(_)) => {
                Err(self.error("SyntaxError", "invalid loop control"))
            }
            Err(err) => Err(err),
        }
    }

    fn host_result(&mut self, value: Value) -> Run<Value> {
        if self.heap.owns(&value) {
            Ok(value)
        } else {
            Err(self.type_error("foreign host value"))
        }
    }

    fn run_function(&mut self, code: &Function, scope: &Object, args: Vec<Value>) -> Run<()> {
        // Later parameters shadow outer names during default evaluation.
        if code
            .params
            .iter()
            .chain(code.rest.iter())
            .any(|param| !matches!(param, Pattern::Target(_)))
        {
            let mut names = Vec::new();
            for param in code.params.iter().chain(code.rest.iter()) {
                param.names(&mut names);
            }
            for name in names {
                scope.write().lexical.insert(name, false);
            }
        }
        let mut args = args.into_iter();
        for param in &code.params {
            let value = args.next().unwrap_or_default();
            self.bind(scope, param, value, Some(Decl::Let))?;
        }
        if let Some(rest) = &code.rest {
            let values = self.make_array(args.collect());
            self.bind(scope, rest, values, Some(Decl::Let))?;
        }
        scope.write().lexical.clear();
        self.run_body(scope, &code.body, &code.vars)
    }
}
