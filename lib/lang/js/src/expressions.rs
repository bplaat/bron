/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cmp::Ordering;

use indexmap::IndexSet;

use crate::heap::{Data, Kind, Object, index};
use crate::interpreter::{Flow, Run};
use crate::parser::{Decl, Expr, Expression as E, FunctionKind, Item, Pattern, Prop};
use crate::value::exponentiate;
use crate::{Context, Value};

pub(crate) const MAX_ARRAY: usize = 1_000_000;

enum Target {
    Name(String),
    Member(Value, String),
}

impl Context {
    pub(crate) fn eval_expr(&mut self, scope: &Object, expr: &Expr) -> Run<Value> {
        match self.expression(scope, expr) {
            Err(Flow::ShortCircuit) => Ok(Value::Undefined),
            result => result,
        }
    }

    fn expression(&mut self, scope: &Object, expr: &Expr) -> Run<Value> {
        self.location = Some(expr.at.clone());
        self.step()?;
        self.nested(|ctx| ctx.evaluate(scope, expr))
    }

    fn evaluate(&mut self, scope: &Object, expr: &Expr) -> Run<Value> {
        match &*expr.kind {
            E::Literal(v) => Ok(v.clone()),
            E::Name(name) => self.lookup(scope, name),
            E::Group(inner) => self.eval_expr(scope, inner),
            E::Array(items) => {
                let values = self.arguments(scope, items)?;
                Ok(self.array_slots(values))
            }
            E::Object(props) => {
                let obj = self.heap.alloc(Data::default());
                for prop in props {
                    match prop {
                        Prop::Value(key, value) => {
                            let name = self.eval_expr(scope, key)?.js_string();
                            let value = self.named(scope, value, &name)?;
                            obj.put(&name, value);
                        }
                        Prop::Spread(value) => {
                            let source = self.eval_expr(scope, value)?;
                            for name in source.keys() {
                                obj.put(&name, self.read(&source, &name)?);
                            }
                        }
                        Prop::Get(key, code) | Prop::Set(key, code) => {
                            let name = self.eval_expr(scope, key)?.js_string();
                            let f = self.closure(code, scope);
                            let (get, set) = if matches!(prop, Prop::Get(..)) {
                                (Some(f), None)
                            } else {
                                (None, Some(f))
                            };
                            self.define_accessor(&obj, &name, get, set);
                        }
                        Prop::Init(target, _) => {
                            self.location = Some(target.at.clone());
                            return Err(
                                self.error("SyntaxError", "invalid shorthand property initializer")
                            );
                        }
                    }
                }
                Ok(obj.into())
            }
            E::Template(strings, values) => {
                let mut s = String::new();
                for (i, part) in strings.iter().enumerate() {
                    s.push_str(part);
                    if let Some(value) = values.get(i) {
                        let value = self.eval_expr(scope, value)?;
                        s.push_str(&self.string_of(value)?);
                    }
                }
                Ok(s.into())
            }
            E::TemplateObject(cooked, raw) => {
                let [strings, raw] = [cooked, raw].map(|list| {
                    let values = list.iter().map(|s| s.as_str().into()).collect();
                    self.make_array(values)
                });
                let (Value::Object(strings), Value::Object(raw)) = (&strings, raw) else {
                    unreachable!()
                };
                raw.write().frozen = true;
                strings.put("raw", raw);
                strings.hide("raw", true);
                strings.write().frozen = true;
                Ok(strings.clone().into())
            }
            E::Class(class) => self.class(scope, class),
            E::Super => Err(self.error("SyntaxError", "'super' keyword unexpected here")),
            E::Destructure(pattern, value) => {
                let value = self.eval_expr(scope, value)?;
                self.bind(scope, pattern, value.clone(), None)?;
                Ok(value)
            }
            E::Function(code) if code.kind == FunctionKind::Ordinary && !code.name.is_empty() => {
                let child = self.scope(scope);
                let f = self.closure(code, &child);
                child.put(&code.name, f.clone());
                Ok(f)
            }
            E::Function(code) => Ok(self.closure(code, scope)),
            E::Member(base, key, _) if matches!(*base.kind, E::Super) => {
                let (holder, this) = self.super_base(scope)?;
                let key = self.eval_expr(scope, key)?.js_string();
                self.read_with(&holder, &key, &this)
            }
            E::Member(..) => {
                let (obj, key) = self.member(scope, expr)?;
                self.read(&obj, &key)
            }
            E::Call(callee, args, _) if matches!(*callee.kind, E::Super) => {
                let args = self.arguments(scope, args)?;
                self.location = Some(expr.at.clone());
                self.super_call(scope, args)?;
                Ok(Value::Undefined)
            }
            E::Call(callee, args, optional) => {
                let target = callee.ungrouped();
                let (f, receiver) = match &*target.kind {
                    E::Member(base, key, _) if matches!(*base.kind, E::Super) => {
                        let (holder, this) = self.super_base(scope)?;
                        let key = self.eval_expr(scope, key)?.js_string();
                        (self.read_with(&holder, &key, &this)?, this)
                    }
                    E::Member(..) => {
                        let (obj, key) = match self.member(scope, target) {
                            Err(Flow::ShortCircuit)
                                if !*optional && matches!(*callee.kind, E::Group(_)) =>
                            {
                                return Err(self.type_error(&format!(
                                    "{} is not a function",
                                    callee.describe()
                                )));
                            }
                            result => result?,
                        };
                        (self.read(&obj, &key)?, obj)
                    }
                    _ => (self.expression(scope, callee)?, Value::Undefined),
                };
                if *optional && f.nullish() {
                    return Err(Flow::ShortCircuit);
                }
                let args = self.arguments(scope, args)?;
                self.location = Some(expr.at.clone());
                if !f.callable() {
                    return Err(
                        self.type_error(&format!("{} is not a function", callee.describe()))
                    );
                }
                self.invoke(f, receiver, args, false)
            }
            E::New(ctor, args) => {
                let f = self.eval_expr(scope, ctor)?;
                let args = self.arguments(scope, args)?;
                self.location = Some(expr.at.clone());
                if !f.constructible() {
                    return Err(
                        self.type_error(&format!("{} is not a constructor", ctor.describe()))
                    );
                }
                self.invoke(f, Value::Undefined, args, true)
            }
            E::Unary(op, inner) if op == "delete" => self.delete(scope, inner),
            E::Unary(op, inner) => {
                if op == "typeof"
                    && let E::Name(name) = &*inner.ungrouped().kind
                    && Self::binding(scope, name).is_none()
                {
                    return Ok("undefined".into());
                }
                let value = self.eval_expr(scope, inner)?;
                Ok(match op.as_str() {
                    "typeof" => value.typeof_string().into(),
                    "!" => (!value.is_truthy()).into(),
                    "~" => (!self.primitive(value)?.to_int32()).into(),
                    "+" => self.primitive(value)?.to_number().into(),
                    "-" => (-self.primitive(value)?.to_number()).into(),
                    _ => Value::Undefined,
                })
            }
            E::Conditional(test, yes, no) => {
                let test = self.eval_expr(scope, test)?;
                self.eval_expr(scope, if test.is_truthy() { yes } else { no })
            }
            E::Binary(op, lhs, rhs) => {
                let a = self.eval_expr(scope, lhs)?;
                if short(op, &a) {
                    return Ok(a);
                }
                let b = self.eval_expr(scope, rhs)?;
                self.binary(op, a, b)
            }
            E::Update(op, lhs, post) => {
                let target = self.target(scope, lhs)?;
                let value = self.load(scope, &target)?;
                let old = self.primitive(value)?.to_number();
                let new = old + if op == "++" { 1.0 } else { -1.0 };
                self.store(scope, target, new.into())?;
                Ok(if *post { old } else { new }.into())
            }
            E::Assign(op, lhs, rhs) => {
                let target = self.target(scope, lhs)?;
                let value = if op == "=" {
                    match &target {
                        Target::Name(name) => self.named(scope, rhs, name)?,
                        Target::Member(..) => self.eval_expr(scope, rhs)?,
                    }
                } else {
                    let op = &op[..op.len() - 1];
                    let old = self.load(scope, &target)?;
                    if short(op, &old) {
                        return Ok(old);
                    }
                    let right = self.eval_expr(scope, rhs)?;
                    self.binary(op, old, right)?
                };
                self.location = Some(expr.at.clone());
                self.store(scope, target, value.clone())?;
                Ok(value)
            }
        }
    }

    fn member(&mut self, scope: &Object, expr: &Expr) -> Run<(Value, String)> {
        let E::Member(base, key, optional) = &*expr.kind else {
            return Err(self.type_error("expected member"));
        };
        let obj = self.expression(scope, base)?;
        if *optional && obj.nullish() {
            return Err(Flow::ShortCircuit);
        }
        let name = self.eval_expr(scope, key)?.js_string();
        self.location = Some(expr.at.clone());
        if obj.nullish() {
            return Err(self.type_error(&format!(
                "{} is {obj}, cannot access '{name}'",
                base.describe()
            )));
        }
        Ok((obj, name))
    }

    fn delete(&mut self, scope: &Object, inner: &Expr) -> Run<Value> {
        let target = inner.ungrouped();
        Ok(match &*target.kind {
            E::Member(..) => match self.member(scope, target)? {
                (Value::Object(obj), key) => {
                    (obj != self.global || !Self::fixed_global(&key)) && obj.remove(&key)
                }
                _ => true,
            },
            // Only implicit globals can be deleted by name.
            E::Name(name) => match Self::binding(scope, name) {
                Some(owner) if owner == self.global => {
                    !owner.read().lexical.contains_key(name)
                        && !Self::fixed_global(name)
                        && owner.remove(name)
                }
                Some(_) => false,
                None => true,
            },
            _ => {
                self.eval_expr(scope, inner)?;
                true
            }
        }
        .into())
    }

    // The prototype above the current method's home object and `this`.
    fn super_base(&mut self, scope: &Object) -> Run<(Value, Value)> {
        let home = Self::binding(scope, "%home").and_then(|owner| owner.own("%home"));
        let Some(home) = home else {
            return Err(self.error("SyntaxError", "'super' keyword unexpected here"));
        };
        let holder = self.prototype(&home).map_or(Value::Null, Value::from);
        Ok((holder, self.lookup(scope, "this")?))
    }

    fn super_call(&mut self, scope: &Object, args: Vec<Value>) -> Run<()> {
        let ctor = Self::binding(scope, "%ctor").and_then(|owner| owner.own("%ctor"));
        let Some(Value::Object(ctor)) = ctor else {
            return Err(self.error("SyntaxError", "'super' call outside of a constructor"));
        };
        let this = self.lookup(scope, "this")?;
        let parent = ctor.read().parent.clone();
        let Some(parent) = parent else {
            return Err(self.type_error("super constructor is not a constructor"));
        };
        self.construct(parent.into(), &this, args)?;
        self.init_fields(&ctor, &this)
    }

    // Assign a value to a pattern. A declaration binds names in `scope`,
    // otherwise targets are assigned as references.
    pub(crate) fn bind(
        &mut self,
        scope: &Object,
        pattern: &Pattern,
        value: Value,
        decl: Option<Decl>,
    ) -> Run<()> {
        match pattern {
            Pattern::Target(expr) => match (decl, &*expr.kind) {
                (Some(Decl::Var), E::Name(name)) => self.declare_var(scope, name, value),
                (Some(_), E::Name(name)) => {
                    scope.put(name, value);
                    Ok(())
                }
                _ => {
                    let target = self.target(scope, expr)?;
                    self.store(scope, target, value)
                }
            },
            Pattern::Default(pattern, default) => {
                let value = if matches!(value, Value::Undefined) {
                    match pattern.as_ref() {
                        Pattern::Target(target) if let E::Name(name) = &*target.kind => {
                            self.named(scope, default, name)?
                        }
                        _ => self.eval_expr(scope, default)?,
                    }
                } else {
                    value
                };
                self.bind(scope, pattern, value, decl)
            }
            Pattern::Array(items, rest) => {
                let mut values = self.iterable(&value)?.collect::<Vec<_>>().into_iter();
                for item in items {
                    let value = values.next().unwrap_or_default();
                    if let Some(pattern) = item {
                        self.bind(scope, pattern, value, decl)?;
                    }
                }
                if let Some(rest) = rest {
                    let rest_values = self.make_array(values.collect());
                    self.bind(scope, rest, rest_values, decl)?;
                }
                Ok(())
            }
            Pattern::Object(props, rest) => {
                if value.nullish() {
                    return Err(self.type_error(&format!("cannot destructure {value}")));
                }
                let mut used = Vec::new();
                for (key, pattern) in props {
                    let key = self.eval_expr(scope, key)?.js_string();
                    let item = self.read(&value, &key)?;
                    used.push(key);
                    self.bind(scope, pattern, item, decl)?;
                }
                if let Some(rest) = rest {
                    let obj = self.heap.alloc(Data::default());
                    for key in value.keys() {
                        if !used.contains(&key) {
                            obj.put(&key, self.read(&value, &key)?);
                        }
                    }
                    self.bind(scope, rest, obj.into(), decl)?;
                }
                Ok(())
            }
        }
    }

    // Evaluate an initializer, naming an anonymous function or class after
    // the binding or property it initializes.
    pub(crate) fn named(&mut self, scope: &Object, expr: &Expr, name: &str) -> Run<Value> {
        let value = self.eval_expr(scope, expr)?;
        let anonymous = match &*expr.ungrouped().kind {
            E::Function(code) => code.name.is_empty(),
            E::Class(class) => class.name.is_empty(),
            _ => false,
        };
        if anonymous
            && let Value::Object(f) = &value
            && !f.read().props.contains_key("name")
        {
            f.put("name", name);
            f.hide("name", true);
        }
        Ok(value)
    }

    pub(crate) fn define_accessor(
        &mut self,
        target: &Object,
        key: &str,
        get: Option<Value>,
        set: Option<Value>,
    ) {
        let (old_get, old_set) = target.read().accessor(key).unwrap_or_default();
        let accessor = self.heap.alloc(Data {
            kind: Kind::Accessor(get.or(old_get), set.or(old_set)),
            ..Data::default()
        });
        target.put(key, accessor);
    }

    fn target(&mut self, scope: &Object, expr: &Expr) -> Run<Target> {
        match &*expr.kind {
            E::Name(name) => Ok(Target::Name(name.clone())),
            E::Group(inner) => self.target(scope, inner),
            E::Member(base, key, false) if matches!(*base.kind, E::Super) => {
                let key = self.eval_expr(scope, key)?.js_string();
                Ok(Target::Member(self.lookup(scope, "this")?, key))
            }
            E::Member(_, _, false) => {
                let (obj, key) = self.member(scope, expr)?;
                Ok(Target::Member(obj, key))
            }
            _ => Err(self.error("SyntaxError", "invalid assignment target")),
        }
    }

    fn load(&mut self, scope: &Object, target: &Target) -> Run<Value> {
        match target {
            Target::Name(name) => self.lookup(scope, name),
            Target::Member(obj, key) => self.read(obj, key),
        }
    }

    fn store(&mut self, scope: &Object, target: Target, value: Value) -> Run<()> {
        match target {
            Target::Name(name) => self.assign_name(scope, &name, value),
            Target::Member(obj, key) => self.write(&obj, &key, value),
        }
    }

    pub(crate) fn assign_name(&mut self, scope: &Object, name: &str, value: Value) -> Run<()> {
        let owner = Self::binding(scope, name).unwrap_or_else(|| self.global.clone());
        if owner == self.global && Self::fixed_global(name) {
            return Ok(());
        }
        if let Some(immutable) = owner.read().lexical.get(name) {
            if owner.own(name).is_none() {
                return Err(self.error("ReferenceError", &format!("{name} is not initialized")));
            }
            if *immutable {
                return Err(self.type_error(&format!("assignment to const {name}")));
            }
        }
        owner.put(name, value);
        Ok(())
    }

    pub(crate) fn read(&mut self, base: &Value, key: &str) -> Run<Value> {
        self.read_with(base, key, base)
    }

    // Read a property found from `holder`, calling a getter on `receiver`.
    fn read_with(&mut self, holder: &Value, key: &str, receiver: &Value) -> Run<Value> {
        if holder.nullish() {
            return Err(self.type_error(&format!("cannot read '{key}' of {holder}")));
        }
        let value = self.property(holder, key).unwrap_or_default();
        let getter = match &value {
            Value::Object(obj) => match &obj.read().kind {
                Kind::Accessor(get, _) => Some(get.clone()),
                _ => None,
            },
            _ => None,
        };
        match getter {
            Some(Some(get)) => self.invoke(get, receiver.clone(), Vec::new(), false),
            Some(None) => Ok(Value::Undefined),
            None => Ok(value),
        }
    }

    pub(crate) fn prototype(&self, value: &Value) -> Option<Object> {
        if let Value::Object(obj) = value {
            let data = obj.read();
            if let Some(parent) = &data.parent {
                return Some(parent.clone());
            }
            if data.orphan || self.prototypes.get("Object") == Some(obj) {
                return None;
            }
        }
        let name = match value {
            Value::Number(_) => "Number",
            Value::Boolean(_) => "Boolean",
            Value::String(_) => "String",
            _ if value.is_array() => "Array",
            _ if value.callable() => "Function",
            _ => "Object",
        };
        self.prototypes.get(name).cloned()
    }

    pub(crate) fn chain(&self, value: &Value) -> impl Iterator<Item = Object> {
        std::iter::successors(self.prototype(value), |obj| {
            self.prototype(&Value::Object(obj.clone()))
        })
    }

    pub(crate) fn enumerable_keys(&self, base: &Value) -> Vec<String> {
        let mut keys = base.keys();
        if base.nullish() {
            return keys;
        }
        let mut seen: IndexSet<String> = keys.iter().cloned().collect();
        let mut current = base.clone();
        for proto in self.chain(base) {
            // Non-enumerable own properties also shadow inherited names.
            if let Value::Object(obj) = current {
                let data = obj.read();
                seen.extend(data.props.keys().filter(|key| data.hidden(key)).cloned());
                if matches!(data.kind, Kind::Array(_)) {
                    seen.insert("length".into());
                }
            }
            keys.extend(
                proto
                    .keys()
                    .into_iter()
                    .filter(|key| seen.insert(key.clone())),
            );
            current = proto.into();
        }
        keys
    }

    // Find a property along the prototype chain without calling a getter.
    pub(crate) fn property(&self, base: &Value, key: &str) -> Option<Value> {
        base.own(key)
            .or_else(|| self.chain(base).find_map(|obj| obj.own(key)))
    }

    pub(crate) fn write(&mut self, base: &Value, key: &str, value: Value) -> Run<()> {
        let Value::Object(obj) = base else {
            return Err(self.type_error("expected object"));
        };
        if (obj == &self.global && Self::fixed_global(key)) || obj.read().frozen {
            return Ok(());
        }
        if base.is_array() {
            if key == "length" {
                let n = value.to_number();
                if !(0.0..=MAX_ARRAY as f64).contains(&n) || n.fract() != 0.0 {
                    return Err(self.error("RangeError", "invalid array length"));
                }
                if let Kind::Array(items) = &mut obj.write().kind {
                    items.resize(n as usize, None);
                }
                return Ok(());
            }
            if let Some(i) = index(key) {
                if i >= MAX_ARRAY {
                    return Err(self.error("RangeError", "array index limit"));
                }
                if let Kind::Array(items) = &mut obj.write().kind {
                    if items.len() <= i {
                        items.resize(i + 1, None);
                    }
                    items[i] = Some(value);
                }
                return Ok(());
            }
        }
        // A data property is written in place, an inherited setter is called.
        let own = obj.read().props.get(key).map(Value::is_accessor);
        let accessor = match own {
            Some(false) => None,
            Some(true) => obj.read().accessor(key),
            None => self.chain(base).find_map(|proto| {
                let data = proto.read();
                data.props
                    .contains_key(key)
                    .then(|| data.accessor(key).unwrap_or_default())
            }),
        };
        match accessor {
            Some((_, Some(set))) => {
                self.invoke(set, base.clone(), vec![value], false)?;
            }
            Some((Some(_), None)) => {}
            _ => obj.put(key, value),
        }
        Ok(())
    }

    pub(crate) fn iterable<'a>(
        &mut self,
        value: &'a Value,
    ) -> Run<Box<dyn Iterator<Item = Value> + 'a>> {
        match value {
            Value::String(s) => Ok(Box::new(s.chars().map(|c| c.to_string().into()))),
            Value::Object(array) if value.is_array() => {
                // A loop body may change the next element or the length.
                Ok(Box::new((0usize..).map_while(|i| {
                    let data = array.read();
                    let Kind::Array(items) = &data.kind else {
                        return None;
                    };
                    items.get(i).map(|item| item.clone().unwrap_or_default())
                })))
            }
            Value::Object(obj) if matches!(obj.read().kind, Kind::Map { .. }) => {
                let (entries, set) = match &obj.read().kind {
                    Kind::Map { entries, set } => {
                        (entries.values().cloned().collect::<Vec<_>>(), *set)
                    }
                    _ => unreachable!(),
                };
                let mut items = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    items.push(if set {
                        key
                    } else {
                        self.make_array(vec![key, value])
                    });
                }
                Ok(Box::new(items.into_iter()))
            }
            _ => Err(self.type_error(&format!(
                "{} is not iterable",
                if value.nullish() {
                    value.js_string()
                } else {
                    value.typeof_string().into()
                }
            ))),
        }
    }

    // Calls collect values. Array literals collect optional slots so holes
    // stay distinct from elements whose value is undefined.
    fn arguments<T: From<Value> + Default>(
        &mut self,
        scope: &Object,
        items: &[Item],
    ) -> Run<Vec<T>> {
        let mut args = Vec::with_capacity(items.len());
        for item in items {
            match item {
                Item::Hole => args.push(T::default()),
                Item::Value(expr) => args.push(self.eval_expr(scope, expr)?.into()),
                Item::Spread(expr) => {
                    let value = self.eval_expr(scope, expr)?;
                    args.extend(
                        self.iterable(&value)?
                            .take(MAX_ARRAY + 1 - args.len())
                            .map(T::from),
                    );
                }
            }
            if args.len() > MAX_ARRAY {
                return Err(self.error("RangeError", "too many elements"));
            }
        }
        Ok(args)
    }

    fn primitive(&mut self, value: Value) -> Run<Value> {
        self.primitive_of(value, ["valueOf", "toString"])
    }

    // Convert like String(value), preferring a toString method.
    pub(crate) fn string_of(&mut self, value: Value) -> Run<String> {
        Ok(self
            .primitive_of(value, ["toString", "valueOf"])?
            .js_string())
    }

    fn primitive_of(&mut self, value: Value, order: [&str; 2]) -> Run<Value> {
        if !matches!(value, Value::Object(_)) {
            return Ok(value);
        }
        let mut found = false;
        for key in order {
            if let Some(method) = self.property(&value, key) {
                found = true;
                if method.callable() {
                    let result = self.invoke(method, value.clone(), Vec::new(), false)?;
                    if !matches!(result, Value::Object(_)) {
                        return Ok(result);
                    }
                }
            }
        }
        if !found {
            return Ok(value.js_string().into());
        }
        Err(self.type_error("cannot convert object to primitive"))
    }

    fn binary(&mut self, op: &str, a: Value, b: Value) -> Run<Value> {
        match op {
            "," | "&&" | "||" | "??" => return Ok(b),
            "===" => return Ok((a == b).into()),
            "!==" => return Ok((a != b).into()),
            "==" | "!="
                if a.nullish()
                    || b.nullish()
                    || matches!((&a, &b), (Value::Object(_), Value::Object(_))) =>
            {
                return Ok((a.loose_equals(&b) == (op == "==")).into());
            }
            "in" => {
                if !matches!(b, Value::Object(_)) {
                    return Err(self.type_error("expected object"));
                }
                return Ok(self.property(&b, &a.js_string()).is_some().into());
            }
            "instanceof" => {
                let Some(Value::Object(proto)) = b.get("prototype") else {
                    return Err(self.type_error("invalid constructor"));
                };
                return Ok((matches!(a, Value::Object(_))
                    && self.chain(&a).any(|obj| obj == proto))
                .into());
            }
            _ => {}
        }
        let a = self.primitive(a)?;
        let b = self.primitive(b)?;
        Ok(match op {
            "==" => a.loose_equals(&b).into(),
            "!=" => (!a.loose_equals(&b)).into(),
            "+" if matches!(a, Value::String(_)) || matches!(b, Value::String(_)) => {
                (a.js_string() + &b.js_string()).into()
            }
            "+" => (a.to_number() + b.to_number()).into(),
            "-" => (a.to_number() - b.to_number()).into(),
            "*" => (a.to_number() * b.to_number()).into(),
            "/" => (a.to_number() / b.to_number()).into(),
            "%" => (a.to_number() % b.to_number()).into(),
            "**" => exponentiate(a.to_number(), b.to_number()).into(),
            "&" => (a.to_int32() & b.to_int32()).into(),
            "|" => (a.to_int32() | b.to_int32()).into(),
            "^" => (a.to_int32() ^ b.to_int32()).into(),
            "<<" => a.to_int32().wrapping_shl(b.to_int32() as u32).into(),
            ">>" => a.to_int32().wrapping_shr(b.to_int32() as u32).into(),
            ">>>" => f64::from((a.to_int32() as u32).wrapping_shr(b.to_int32() as u32)).into(),
            _ => {
                let order = match (&a, &b) {
                    (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
                    _ => a.to_number().partial_cmp(&b.to_number()),
                };
                matches!(
                    (op, order),
                    ("<" | "<=", Some(Ordering::Less))
                        | (">" | ">=", Some(Ordering::Greater))
                        | ("<=" | ">=", Some(Ordering::Equal))
                )
                .into()
            }
        })
    }
}

fn short(op: &str, value: &Value) -> bool {
    match op {
        "&&" => !value.is_truthy(),
        "||" => value.is_truthy(),
        "??" => !value.nullish(),
        _ => false,
    }
}
