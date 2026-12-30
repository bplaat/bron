/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fmt::{self, Display, Formatter};

use crate::heap::{Kind, Object};
use crate::lexer::whitespace;

/// A primitive or a context-owned object handle.
#[derive(Clone, Debug, Default)]
pub enum Value {
    /// Missing value.
    #[default]
    Undefined,
    /// Explicit null.
    Null,
    /// Boolean.
    Boolean(bool),
    /// Double precision number.
    Number(f64),
    /// UTF-8 string.
    String(String),
    /// Object, array or function.
    Object(Object),
    /// Stateless Rust callback.
    NativeFunction(fn(&[Value]) -> Value),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Undefined, Self::Undefined) | (Self::Null, Self::Null) => true,
            (Self::Boolean(a), Self::Boolean(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a == b,
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Object(a), Self::Object(b)) => a == b,
            (Self::NativeFunction(a), Self::NativeFunction(b)) => std::ptr::fn_addr_eq(*a, *b),
            _ => false,
        }
    }
}

impl From<Object> for Value {
    fn from(v: Object) -> Self {
        Self::Object(v)
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Self::String(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Self::String(v.into())
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Self::Boolean(v)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Self::Number(v)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Self::Number(v.into())
    }
}
impl From<usize> for Value {
    fn from(v: usize) -> Self {
        Self::Number(v as f64)
    }
}

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Undefined => write!(f, "undefined"),
            Self::Null => write!(f, "null"),
            Self::Boolean(b) => write!(f, "{b}"),
            Self::Number(n) if n.is_infinite() => f.write_str(if n.is_sign_negative() {
                "-Infinity"
            } else {
                "Infinity"
            }),
            Self::Number(0.0) => f.write_str("0"),
            Self::Number(n) if n.abs() >= 1e21 => {
                let text = format!("{n:e}");
                f.write_str(&text.replace('e', "e+"))
            }
            Self::Number(n) if n.abs() < 1e-6 => write!(f, "{n:e}"),
            Self::Number(n) => write!(f, "{n}"),
            Self::String(s) => f.write_str(s),
            Self::Object(obj) if self.is_array() => {
                let items = self.elements().unwrap_or_default();
                write!(f, "[")?;
                for (i, item) in items.iter().enumerate() {
                    if i != 0 {
                        write!(f, ", ")?;
                    }
                    if !matches!(item,Self::Object(child) if child == obj) {
                        f.write_str(&item.js_string())?;
                    }
                }
                write!(f, "]")
            }
            _ if self.callable() => f.write_str("function() { [native code] }"),
            _ => f.write_str("[object Object]"),
        }
    }
}

impl Value {
    /// Read an own data property, including an array index or length.
    pub fn get(&self, key: &str) -> Option<Self> {
        self.own(key).filter(|value| !value.is_accessor())
    }

    pub(crate) fn is_accessor(&self) -> bool {
        matches!(self, Self::Object(obj) if matches!(obj.read().kind, Kind::Accessor(..)))
    }

    // Read an own property without resolving accessors.
    pub(crate) fn own(&self, key: &str) -> Option<Self> {
        match self {
            Self::Object(obj) => obj.own(key),
            Self::String(s) if key == "length" => Some(s.chars().count().into()),
            Self::String(s) => s
                .chars()
                .nth(crate::heap::index(key)?)
                .map(|c| c.to_string().into()),
            _ => None,
        }
    }

    /// Return a snapshot of an array. Holes read as undefined.
    pub fn elements(&self) -> Option<Vec<Self>> {
        let Self::Object(obj) = self else { return None };
        let data = obj.read();
        let Kind::Array(items) = &data.kind else {
            return None;
        };
        Some(
            items
                .iter()
                .map(|item| item.clone().unwrap_or_default())
                .collect(),
        )
    }

    /// List enumerable own keys in JavaScript order.
    pub fn keys(&self) -> Vec<String> {
        match self {
            Self::Object(obj) => obj.keys(),
            Self::String(s) => (0..s.chars().count()).map(|i| i.to_string()).collect(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn is_array(&self) -> bool {
        matches!(self, Self::Object(obj) if matches!(obj.read().kind,Kind::Array(_)))
    }

    pub(crate) fn constructible(&self) -> bool {
        let Self::Object(obj) = self else {
            return false;
        };
        match &obj.read().kind {
            Kind::Function { code, .. } => code.kind.constructible(),
            Kind::Bound { target, .. } => target.constructible(),
            Kind::Builtin(name) => matches!(
                *name,
                "Object"
                    | "Array"
                    | "Map"
                    | "Set"
                    | "String"
                    | "Boolean"
                    | "Number"
                    | "Error"
                    | "EvalError"
                    | "URIError"
                    | "RangeError"
                    | "ReferenceError"
                    | "SyntaxError"
                    | "TypeError"
            ),
            _ => false,
        }
    }

    pub(crate) fn callable(&self) -> bool {
        matches!(self, Self::NativeFunction(_))
            || matches!(self, Self::Object(obj) if matches!(
                obj.read().kind,
                Kind::Function { .. } | Kind::Bound { .. } | Kind::Host(_) | Kind::Builtin(_)
            ))
    }

    pub(crate) const fn nullish(&self) -> bool {
        matches!(self, Self::Null | Self::Undefined)
    }

    pub(crate) fn typeof_string(&self) -> &'static str {
        match self {
            Self::Undefined => "undefined",
            Self::Boolean(_) => "boolean",
            Self::Number(_) => "number",
            Self::String(_) => "string",
            _ if self.callable() => "function",
            _ => "object",
        }
    }

    /// JavaScript truthiness.
    pub const fn is_truthy(&self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Boolean(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
            _ => true,
        }
    }

    pub(crate) fn loose_equals(&self, other: &Self) -> bool {
        match (self, other) {
            (a, b) if a.nullish() || b.nullish() => a.nullish() && b.nullish(),
            (Self::Boolean(_) | Self::Number(_), _) | (_, Self::Boolean(_) | Self::Number(_)) => {
                self.to_number() == other.to_number()
            }
            (Self::String(a), b) | (b, Self::String(a)) => *a == b.js_string(),
            _ => self == other,
        }
    }

    /// Convert to a JavaScript number.
    pub fn to_number(&self) -> f64 {
        match self {
            Self::Null => 0.0,
            Self::Boolean(b) => f64::from(*b),
            Self::Number(n) => *n,
            Self::String(s) => number(s),
            _ if self.is_array() => number(&self.js_string()),
            _ => f64::NAN,
        }
    }

    pub(crate) fn to_int32(&self) -> i32 {
        (self.to_number().trunc() % 4294967296.0) as i64 as i32
    }

    /// Convert to a JavaScript string.
    pub fn js_string(&self) -> String {
        self.stringify(&mut Vec::new())
    }

    fn stringify(&self, seen: &mut Vec<Object>) -> String {
        if let Self::Object(obj) = self
            && self.is_array()
        {
            if seen.contains(obj) || seen.len() >= 32 {
                return String::new();
            }
            seen.push(obj.clone());
            let mut s = String::new();
            if let Kind::Array(items) = &obj.read().kind {
                for (i, item) in items.iter().enumerate() {
                    if i != 0 {
                        s.push(',');
                    }
                    if let Some(item) = item
                        && !item.nullish()
                    {
                        s.push_str(&item.stringify(seen));
                    }
                }
            }
            seen.pop();
            s
        } else {
            self.to_string()
        }
    }
}

pub(crate) fn exponentiate(base: f64, exponent: f64) -> f64 {
    // JS differs from IEEE pow for unit bases and non-finite exponents.
    if exponent.is_nan() || (base.abs() == 1.0 && exponent.is_infinite()) {
        f64::NAN
    } else {
        base.powf(exponent)
    }
}

fn number(s: &str) -> f64 {
    let s = s.trim_matches(whitespace);
    if s.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if let Some(digits) = s.strip_prefix(prefix) {
            if digits.is_empty() {
                return f64::NAN;
            }
            return digits
                .chars()
                .try_fold(0.0, |n, c| {
                    c.to_digit(radix)
                        .map(|d| n * f64::from(radix) + f64::from(d))
                })
                .unwrap_or(f64::NAN);
        }
    }
    match s {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ if s.contains(['i', 'I']) => f64::NAN,
        _ => s.parse().unwrap_or(f64::NAN),
    }
}
// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Context;

    #[test]
    fn test_is_truthy() {
        let mut context = Context::new();
        assert!(!Value::Undefined.is_truthy());
        assert!(!Value::Null.is_truthy());
        assert!(!Value::Boolean(false).is_truthy());
        assert!(Value::Boolean(true).is_truthy());
        assert!(!Value::Number(0.0).is_truthy());
        assert!(!Value::Number(f64::NAN).is_truthy());
        assert!(Value::Number(1.0).is_truthy());
        assert!(Value::Number(-1.0).is_truthy());
        assert!(!Value::String(String::new()).is_truthy());
        assert!(Value::String("x".to_string()).is_truthy());
        assert!(context.make_array(vec![]).is_truthy()); // empty array is truthy in JS
        assert!(context.object().is_truthy());
    }

    #[test]
    fn test_to_number() {
        let mut context = Context::new();
        assert!(Value::Undefined.to_number().is_nan());
        assert_eq!(Value::Null.to_number(), 0.0);
        assert_eq!(Value::Boolean(false).to_number(), 0.0);
        assert_eq!(Value::Boolean(true).to_number(), 1.0);
        assert_eq!(Value::Number(3.11).to_number(), 3.11);
        assert_eq!(Value::String("42".to_string()).to_number(), 42.0);
        assert!(Value::String("abc".to_string()).to_number().is_nan());
        assert_eq!(context.make_array(vec![]).to_number(), 0.0);
        assert_eq!(
            context.make_array(vec![Value::Number(7.0)]).to_number(),
            7.0
        );
        assert!(
            context
                .make_array(vec![Value::Number(1.0), Value::Number(2.0)])
                .to_number()
                .is_nan()
        );
        assert!(context.object().to_number().is_nan());
    }

    #[test]
    fn test_loose_equals() {
        assert!(Value::Undefined.loose_equals(&Value::Undefined));
        assert!(Value::Null.loose_equals(&Value::Null));
        assert!(Value::Undefined.loose_equals(&Value::Null));
        assert!(Value::Null.loose_equals(&Value::Undefined));
        assert!(!Value::Null.loose_equals(&Value::Number(0.0)));
        assert!(!Value::Undefined.loose_equals(&Value::Number(0.0)));
        assert!(Value::Boolean(true).loose_equals(&Value::Number(1.0)));
        assert!(Value::Number(1.0).loose_equals(&Value::Boolean(true)));
        assert!(Value::Boolean(false).loose_equals(&Value::Number(0.0)));
        assert!(Value::String("1".to_string()).loose_equals(&Value::Number(1.0)));
        assert!(Value::Number(1.0).loose_equals(&Value::String("1".to_string())));
        assert!(!Value::Number(1.0).loose_equals(&Value::Number(2.0)));
    }

    #[test]
    fn test_typeof_string() {
        let mut context = Context::new();
        assert_eq!(Value::Undefined.typeof_string(), "undefined");
        assert_eq!(Value::Null.typeof_string(), "object"); // JS quirk: null is "object"
        assert_eq!(Value::Boolean(true).typeof_string(), "boolean");
        assert_eq!(Value::Number(0.0).typeof_string(), "number");
        assert_eq!(Value::String(String::new()).typeof_string(), "string");
        assert_eq!(context.make_array(vec![]).typeof_string(), "object");
        assert_eq!(context.object().typeof_string(), "object");
    }

    #[test]
    fn test_display() {
        let mut context = Context::new();
        assert_eq!(Value::Undefined.to_string(), "undefined");
        assert_eq!(Value::Null.to_string(), "null");
        assert_eq!(Value::Boolean(true).to_string(), "true");
        assert_eq!(Value::Boolean(false).to_string(), "false");
        assert_eq!(Value::Number(42.0).to_string(), "42");
        assert_eq!(Value::String("hello".to_string()).to_string(), "hello");
        assert_eq!(context.make_array(vec![]).to_string(), "[]");
        assert_eq!(
            context
                .make_array(vec![
                    Value::Number(1.0),
                    Value::Number(2.0),
                    Value::Number(3.0),
                ])
                .to_string(),
            "[1, 2, 3]"
        );
        assert_eq!(context.object().to_string(), "[object Object]");
    }
}
