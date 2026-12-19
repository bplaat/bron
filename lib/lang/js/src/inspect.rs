/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use crate::heap::{Kind, Object};
use crate::parser::FunctionKind;
use crate::{Context, Value};

// Nested objects deeper than this print as [Object] or [Array].
const DEPTH: usize = 2;

fn quote(text: &str, out: &mut String) {
    out.push('\'');
    for c in text.chars() {
        match c {
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('\'');
}

fn key(name: &str, out: &mut String) {
    let identifier = name
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$'))
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$'));
    if identifier || crate::heap::index(name).is_some() {
        out.push_str(name);
    } else {
        quote(name, out);
    }
}

fn list(open: &str, items: &[String], close: &str, out: &mut String) {
    out.push_str(open);
    if !items.is_empty() {
        out.push(' ');
        out.push_str(&items.join(", "));
        out.push(' ');
    }
    out.push_str(close);
}

impl Context {
    /// Format a value for display like a developer console. Getters are not called.
    pub fn inspect(&self, value: &Value) -> String {
        let mut out = String::new();
        self.format(value, 0, &mut Vec::new(), &mut out);
        out
    }

    fn format(&self, value: &Value, depth: usize, seen: &mut Vec<Object>, out: &mut String) {
        let Value::Object(obj) = value else {
            match value {
                Value::String(s) => quote(s, out),
                Value::Number(n) if *n == 0.0 && n.is_sign_negative() => out.push_str("-0"),
                Value::NativeFunction(_) => out.push_str("[Function (native)]"),
                _ => out.push_str(&value.js_string()),
            }
            return;
        };
        if seen.contains(obj) {
            out.push_str("[Circular]");
            return;
        }
        let data = obj.read();
        let named = |prefix: &str, name: &str| {
            if name.is_empty() {
                format!("[{prefix} (anonymous)]")
            } else {
                format!("[{prefix}: {name}]")
            }
        };
        match &data.kind {
            Kind::Function { code, .. } if code.kind == FunctionKind::Constructor => {
                out.push_str(&if code.name.is_empty() {
                    "[class (anonymous)]".into()
                } else {
                    format!("[class {}]", code.name)
                });
                return;
            }
            Kind::Function { code, .. } => return out.push_str(&named("Function", &code.name)),
            Kind::Builtin(name) => {
                return out.push_str(&named("Function", name.rsplit('.').next().unwrap_or(name)));
            }
            Kind::Bound { .. } => return out.push_str("[Function: bound]"),
            Kind::Host(_) => return out.push_str("[Function (host)]"),
            _ => {}
        }
        if let Some(Value::String(stack)) = data.props.get("stack")
            && self
                .prototypes
                .get("Error")
                .is_some_and(|error| self.chain(value).any(|proto| &proto == error))
        {
            out.push_str(stack);
            return;
        }
        let array = matches!(data.kind, Kind::Array(_));
        if depth > DEPTH {
            out.push_str(match &data.kind {
                Kind::Array(_) => "[Array]",
                Kind::Map { set: false, .. } => "[Map]",
                Kind::Map { set: true, .. } => "[Set]",
                _ => "[Object]",
            });
            return;
        }
        seen.push(obj.clone());
        let mut items = Vec::new();
        let mut child = |value: &Value| {
            let mut text = String::new();
            self.format(value, depth + 1, seen, &mut text);
            text
        };
        match &data.kind {
            Kind::Array(slots) => {
                // Runs of holes print as one placeholder. None marks the end.
                let mut holes = 0;
                for slot in slots.iter().map(Some).chain([None]) {
                    if let Some(None) = slot {
                        holes += 1;
                        continue;
                    }
                    if holes > 0 {
                        let plural = if holes == 1 { "" } else { "s" };
                        items.push(format!("<{holes} empty item{plural}>"));
                        holes = 0;
                    }
                    if let Some(Some(value)) = slot {
                        items.push(child(value));
                    }
                }
            }
            Kind::Map { entries, set } => {
                for (k, v) in entries.values() {
                    items.push(if *set {
                        child(k)
                    } else {
                        format!("{} => {}", child(k), child(v))
                    });
                }
            }
            _ => {}
        }
        for name in obj
            .keys()
            .into_iter()
            .filter(|name| !array || crate::heap::index(name).is_none())
        {
            let Some(value) = data.props.get(&name) else {
                continue;
            };
            let mut text = String::new();
            key(&name, &mut text);
            text.push_str(": ");
            match data.accessor(&name) {
                Some((Some(_), Some(_))) => text.push_str("[Getter/Setter]"),
                Some((Some(_), None)) => text.push_str("[Getter]"),
                Some((None, _)) => text.push_str("[Setter]"),
                None => text.push_str(&child(value)),
            }
            items.push(text);
        }
        seen.pop();
        let prefix = match &data.kind {
            Kind::Map { entries, set } => {
                format!("{}({}) ", if *set { "Set" } else { "Map" }, entries.len())
            }
            _ if data.orphan => "[Object: null prototype] ".into(),
            _ => data
                .parent
                .as_ref()
                .and_then(|proto| proto.own("constructor"))
                .and_then(|ctor| ctor.get("name"))
                .map(|name| name.js_string())
                .filter(|name| !name.is_empty() && !matches!(name.as_str(), "Object" | "Array"))
                .map(|name| format!("{name} "))
                .unwrap_or_default(),
        };
        out.push_str(&prefix);
        if array {
            list("[", &items, "]", out);
        } else {
            list("{", &items, "}", out);
        }
    }
}
