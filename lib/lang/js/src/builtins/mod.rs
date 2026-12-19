/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::f64::consts;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::expressions::MAX_ARRAY;
use crate::heap::{Data, Kind, Object};
use crate::interpreter::Run;
use crate::{Context, Value};

mod arrays;
mod collections;
mod globals;
mod json;
mod objects;
mod strings;

// Longest string a builtin may build.
const MAX_STRING: usize = 1 << 28;

fn arg(args: &[Value], i: usize) -> Value {
    args.get(i).cloned().unwrap_or_default()
}

// Clamp a relative index, counting negative values from the end.
fn offset(value: &Value, len: usize) -> usize {
    let n = value.to_number().trunc();
    if n < 0.0 {
        len.saturating_sub((-n) as usize)
    } else {
        (n as usize).min(len)
    }
}

// Resolve an `at` index, counting negative values from the end.
fn relative(value: &Value, len: usize) -> Option<usize> {
    let n = value.to_number().trunc();
    let n = if n.is_nan() { 0.0 } else { n };
    let i = if n < 0.0 { len as f64 + n } else { n };
    (0.0..len as f64).contains(&i).then_some(i as usize)
}

fn length(name: &str) -> usize {
    match name.rsplit('.').next().unwrap_or(name) {
        "random" | "pop" | "shift" | "reverse" | "trim" | "trimStart" | "trimEnd"
        | "toLowerCase" | "toUpperCase" | "toString" | "clear" | "keys" | "values" | "entries"
        | "now" | "size" | "flat" => 0,
        "parseInt" | "splice" | "split" | "apply" | "pow" | "atan2" | "min" | "max" | "hypot"
        | "imul" | "assign" | "create" | "setPrototypeOf" | "hasOwn" | "substring" | "padStart"
        | "padEnd" | "replace" | "replaceAll" | "set" | "slice" | "parse" => 2,
        "defineProperty" | "stringify" => 3,
        _ => 1,
    }
}

impl Context {
    fn builtin_function(&mut self, name: &'static str) -> Object {
        let f = self.heap.alloc(Data {
            kind: Kind::Builtin(name),
            ..Data::default()
        });
        f.put("length", length(name));
        f.hide_initial_properties();
        f
    }

    // Install builtins under their names without a group prefix.
    fn builtins(&mut self, obj: &Object, names: &'static str) {
        for name in names.split_ascii_whitespace() {
            let f = self.builtin_function(name);
            obj.put(name.rsplit_once('.').map_or(name, |(_, key)| key), f);
        }
    }

    pub(crate) fn install(&mut self) {
        let global = self.global.clone();
        self.root.put("this", global.clone());
        global.put("globalThis", global.clone());
        global.put("Infinity", f64::INFINITY);
        global.put("NaN", f64::NAN);
        global.put("undefined", Value::Undefined);
        self.builtins(&global, "parseInt parseFloat isNaN isFinite Boolean Number String Array Object Function Map Set Error TypeError RangeError SyntaxError ReferenceError EvalError URIError");
        for (name, methods, statics) in [
            (
                "Object",
                "Object.hasOwnProperty Object.toString",
                "Object.keys Object.values Object.entries Object.assign Object.create Object.freeze Object.isFrozen Object.getPrototypeOf Object.setPrototypeOf Object.defineProperty Object.getOwnPropertyNames Object.fromEntries Object.hasOwn",
            ),
            (
                "Array",
                "push pop shift unshift slice splice concat includes indexOf lastIndexOf join sort reverse fill at flat flatMap forEach map filter find findIndex findLast findLastIndex some every reduce reduceRight Array.toString",
                "isArray Array.from Array.of",
            ),
            (
                "String",
                "String.charAt String.charCodeAt String.codePointAt String.at String.slice String.substring String.includes String.indexOf String.lastIndexOf String.startsWith String.endsWith String.split String.trim String.trimStart String.trimEnd String.toLowerCase String.toUpperCase String.padStart String.padEnd String.repeat String.replace String.replaceAll String.concat String.localeCompare String.toString",
                "String.fromCharCode String.raw",
            ),
            ("Function", "call apply bind Function.toString", ""),
            (
                "Number",
                "Number.toString Number.toFixed",
                "Number.isNaN Number.isFinite Number.isInteger Number.isSafeInteger",
            ),
            ("Boolean", "Boolean.toString", ""),
            (
                "Map",
                "Map.get Map.set Map.has Map.delete Map.clear Map.forEach Map.keys Map.values Map.entries",
                "",
            ),
            (
                "Set",
                "Set.add Map.has Map.delete Map.clear Map.forEach Map.keys Map.values Map.entries",
                "",
            ),
        ] {
            let proto = self.heap.alloc(Data::default());
            self.builtins(&proto, methods);
            if matches!(name, "Map" | "Set") {
                let size = self.builtin_function("Map.size");
                self.define_accessor(&proto, "size", Some(size.into()), None);
            }
            if let Some(Value::Object(ctor)) = global.own(name) {
                proto.put("constructor", ctor.clone());
                ctor.put("prototype", proto.clone());
                self.builtins(&ctor, statics);
                if name == "Number" {
                    for key in ["parseFloat", "parseInt"] {
                        ctor.put(key, global.own(key).unwrap_or_default());
                    }
                    for (key, value) in [
                        ("EPSILON", f64::EPSILON),
                        ("MAX_VALUE", f64::MAX),
                        ("MIN_VALUE", f64::from_bits(1)),
                        ("MAX_SAFE_INTEGER", 9007199254740991.0),
                        ("MIN_SAFE_INTEGER", -9007199254740991.0),
                        ("POSITIVE_INFINITY", f64::INFINITY),
                        ("NEGATIVE_INFINITY", f64::NEG_INFINITY),
                        ("NaN", f64::NAN),
                    ] {
                        ctor.put(key, value);
                    }
                }
                ctor.hide_initial_properties();
            }
            proto.hide_initial_properties();
            self.prototypes.insert(name, proto);
        }
        for name in [
            "Error",
            "EvalError",
            "URIError",
            "TypeError",
            "RangeError",
            "ReferenceError",
            "SyntaxError",
        ] {
            let proto = self.heap.alloc(Data {
                parent: self.prototypes.get("Error").cloned(),
                ..Data::default()
            });
            if name == "Error" {
                self.builtins(&proto, "Error.toString");
            }
            proto.put("name", name);
            proto.put("message", "");
            if let Some(Value::Object(ctor)) = global.own(name) {
                proto.put("constructor", ctor.clone());
                ctor.put("prototype", proto.clone());
                ctor.hide_initial_properties();
            }
            proto.hide_initial_properties();
            self.prototypes.insert(name, proto);
        }
        for (name, methods) in [
            ("console", "log warn error debug"),
            ("JSON", "JSON.stringify JSON.parse"),
            ("Date", "Date.now"),
        ] {
            let obj = self.heap.alloc(Data::default());
            self.builtins(&obj, methods);
            obj.hide_initial_properties();
            global.put(name, obj);
        }
        let math = self.heap.alloc(Data::default());
        for (key, n) in [
            ("PI", consts::PI),
            ("E", consts::E),
            ("LN2", consts::LN_2),
            ("LN10", consts::LN_10),
            ("LOG2E", consts::LOG2_E),
            ("LOG10E", consts::LOG10_E),
            ("SQRT2", consts::SQRT_2),
            ("SQRT1_2", consts::FRAC_1_SQRT_2),
        ] {
            math.put(key, n);
        }
        self.builtins(
            &math,
            "Math.abs Math.sign Math.sqrt Math.cbrt Math.pow Math.exp Math.expm1 Math.log Math.log1p Math.log2 Math.log10 Math.sin Math.cos Math.tan Math.asin Math.acos Math.atan Math.atan2 Math.sinh Math.cosh Math.tanh Math.asinh Math.acosh Math.atanh Math.min Math.max Math.floor Math.ceil Math.round Math.trunc Math.fround Math.hypot Math.clz32 Math.imul Math.random",
        );
        math.hide_initial_properties();
        global.put("Math", math);
        global.hide_initial_properties();
    }

    pub(crate) fn builtin(
        &mut self,
        name: &'static str,
        this: Value,
        args: Vec<Value>,
    ) -> Run<Value> {
        match name.split_once('.') {
            Some(("String", method)) => return self.string_method(method, &this, &args),
            Some(("Number", "isNaN" | "isFinite" | "isInteger" | "isSafeInteger")) => {
                return Ok(globals::convert(name, &args));
            }
            Some(("Number" | "Boolean", method)) => {
                return self.number_method(method, &this, &args);
            }
            Some(("Object", method)) => return self.object_method(method, this, args),
            Some(("Map" | "Set", method)) => return self.map_method(method, this, args),
            Some(("JSON", method)) => return self.json(method, &args),
            Some(("Array", "from")) => return self.array_from(args),
            Some(("Array", "of")) => return Ok(self.make_array(args)),
            Some(("Array", method)) => return self.array_method(method, this, args),
            Some(("Math", method)) => return Ok(self.math(method, &args).into()),
            Some(("Function", _)) => {
                if !this.callable() {
                    return Err(self.type_error("toString requires a function"));
                }
                let name = self.read(&this, "name")?;
                return Ok(format!("function {}() {{ [native code] }}", name.js_string()).into());
            }
            Some(("Date", _)) => {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default();
                return Ok((now.as_millis() as f64).into());
            }
            _ => {}
        }
        match name {
            "call" | "apply" => {
                let receiver = arg(&args, 0);
                let params = if name == "call" {
                    args.into_iter().skip(1).collect()
                } else if args.get(1).is_none_or(Value::nullish) {
                    Vec::new()
                } else {
                    let list = &args[1];
                    if !matches!(list, Value::Object(_)) {
                        return Err(self.type_error("apply expects an array-like object"));
                    }
                    let length = self.read(list, "length")?.to_number() as usize;
                    if length > MAX_ARRAY {
                        return Err(self.error("RangeError", "too many arguments"));
                    }
                    let mut values = Vec::with_capacity(length);
                    for i in 0..length {
                        self.step()?;
                        values.push(self.read(list, &i.to_string())?);
                    }
                    values
                };
                self.invoke(this, receiver, params, false)
            }
            "bind" => {
                if !this.callable() {
                    return Err(self.type_error("bind requires a function"));
                }
                let length = self.read(&this, "length")?.to_number();
                let mut args = args.into_iter();
                let receiver = args.next().unwrap_or_default();
                let bound = args.collect::<Vec<_>>();
                let length = (length - bound.len() as f64).max(0.0);
                let f = self.heap.alloc(Data {
                    kind: Kind::Bound {
                        target: this,
                        this: receiver,
                        args: bound,
                    },
                    ..Data::default()
                });
                f.put("length", length);
                f.hide_initial_properties();
                Ok(f.into())
            }
            "log" | "warn" | "error" | "debug" => {
                let line = args
                    .iter()
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        _ => self.inspect(v),
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                (self.logger)(&line);
                Ok(Value::Undefined)
            }
            "Error.toString" => {
                if !matches!(this, Value::Object(_)) {
                    return Err(self.type_error("expected object"));
                }
                let mut field = |key, default: &str| -> Run<String> {
                    Ok(match self.read(&this, key)? {
                        Value::Undefined => default.to_owned(),
                        v => v.js_string(),
                    })
                };
                let name = field("name", "Error")?;
                let message = field("message", "")?;
                Ok(if name.is_empty() {
                    message
                } else if message.is_empty() {
                    name
                } else {
                    format!("{name}: {message}")
                }
                .into())
            }
            "Error" | "EvalError" | "URIError" | "TypeError" | "ReferenceError" | "RangeError"
            | "SyntaxError" => {
                let message = args
                    .first()
                    .filter(|v| !matches!(v, Value::Undefined))
                    .map(Value::js_string)
                    .unwrap_or_default();
                Ok(self.error_object(name, &message))
            }
            "Object" => Ok(args
                .first()
                .filter(|v| matches!(v, Value::Object(_)))
                .cloned()
                .unwrap_or_else(|| self.object())),
            "Map" | "Set" => self.collection(name == "Set", &arg(&args, 0)),
            "Function" => Err(self.error("EvalError", "dynamic code evaluation is not supported")),
            "isArray" => Ok(args.first().is_some_and(Value::is_array).into()),
            "Array" => {
                if let [Value::Number(n)] = &args[..] {
                    let array = self.make_array(Vec::new());
                    self.write(&array, "length", (*n).into())?;
                    Ok(array)
                } else {
                    Ok(self.make_array(args))
                }
            }
            "String" if !args.is_empty() => Ok(self.string_of(arg(&args, 0))?.into()),
            "Number" | "Boolean" | "String" | "parseFloat" | "parseInt" | "isNaN" | "isFinite" => {
                Ok(globals::convert(name, &args))
            }
            _ => self.array_method(name, this, args),
        }
    }
}
