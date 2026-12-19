/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::{MAX_STRING, arg, offset, relative};
use crate::interpreter::Run;
use crate::lexer::whitespace;
use crate::{Context, Value};

// Find a character sequence at or after `from`.
fn find(text: &[char], needle: &[char], from: usize) -> Option<usize> {
    let last = text.len().checked_sub(needle.len())?;
    (from..=last).find(|&i| text[i..].starts_with(needle))
}

// Clamp an integer position to 0..=len.
fn position(value: &Value, len: usize) -> usize {
    let n = value.to_number().trunc();
    if n.is_nan() || n < 0.0 {
        0
    } else {
        (n as usize).min(len)
    }
}

// Expand $$, $&, $` and $' in a replacement string.
fn expand(template: &str, text: &[char], at: usize, len: usize) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('$', Some('$')) => out.push('$'),
            ('$', Some('&')) => out.extend(&text[at..at + len]),
            ('$', Some('`')) => out.extend(&text[..at]),
            ('$', Some('\'')) => out.extend(&text[at + len..]),
            _ => {
                out.push(c);
                continue;
            }
        }
        chars.next();
    }
    out
}

impl Context {
    pub(super) fn string_method(&mut self, name: &str, this: &Value, args: &[Value]) -> Run<Value> {
        if name == "raw" {
            // Interleave the raw template strings with the substitutions.
            let raw = self.read(&arg(args, 0), "raw")?;
            let len = self.read(&raw, "length")?.to_number();
            let mut out = String::new();
            for i in 0..if len > 0.0 { len as usize } else { 0 } {
                self.step()?;
                out.push_str(&self.read(&raw, &i.to_string())?.js_string());
                if i + 1 < len as usize
                    && let Some(value) = args.get(i + 1)
                {
                    out.push_str(&self.string_of(value.clone())?);
                }
                if out.len() > MAX_STRING {
                    return Err(self.error("RangeError", "invalid string length"));
                }
            }
            return Ok(out.into());
        }
        if name == "fromCharCode" {
            let units = args.iter().map(|v| v.to_number() as i64 as u16);
            return Ok(char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect::<String>()
                .into());
        }
        if this.nullish() {
            return Err(self.type_error(&format!("{name} called on {this}")));
        }
        let s = this.js_string();
        let text = s.chars().collect::<Vec<_>>();
        let len = text.len();
        let first = arg(args, 0);
        let second = arg(args, 1);
        let needle = || first.js_string().chars().collect::<Vec<_>>();
        Ok(match name {
            "toString" => s.into(),
            "trim" => s.trim_matches(whitespace).into(),
            "trimStart" => s.trim_start_matches(whitespace).into(),
            "trimEnd" => s.trim_end_matches(whitespace).into(),
            "toUpperCase" => s.to_uppercase().into(),
            "toLowerCase" => s.to_lowercase().into(),
            "charAt" | "charCodeAt" | "codePointAt" => {
                let i = first.to_number().trunc();
                let c = if i.is_nan() {
                    text.first()
                } else if i < 0.0 {
                    None
                } else {
                    text.get(i as usize)
                };
                match (name, c) {
                    ("charAt", c) => c.map(char::to_string).unwrap_or_default().into(),
                    (_, Some(c)) => f64::from(u32::from(*c)).into(),
                    ("charCodeAt", None) => f64::NAN.into(),
                    _ => Value::Undefined,
                }
            }
            "at" => relative(&first, len).map_or(Value::Undefined, |i| text[i].to_string().into()),
            "slice" | "substring" => {
                let end = if matches!(second, Value::Undefined) {
                    len
                } else if name == "slice" {
                    offset(&second, len)
                } else {
                    position(&second, len)
                };
                let (start, end) = if name == "slice" {
                    (offset(&first, len), end)
                } else {
                    let start = position(&first, len);
                    (start.min(end), start.max(end))
                };
                text[start.min(end)..end].iter().collect::<String>().into()
            }
            "includes" | "indexOf" => {
                let found = find(&text, &needle(), position(&second, len));
                if name == "includes" {
                    found.is_some().into()
                } else {
                    found.map_or(-1.0, |i| i as f64).into()
                }
            }
            "lastIndexOf" => {
                let needle = needle();
                let from = if second.to_number().is_nan() {
                    len
                } else {
                    position(&second, len)
                };
                (0..=from.min(len.saturating_sub(needle.len())))
                    .rev()
                    .find(|&i| text[i..].starts_with(&needle))
                    .map_or(-1.0, |i| i as f64)
                    .into()
            }
            "startsWith" => text[position(&second, len)..].starts_with(&needle()).into(),
            "endsWith" => {
                let end = if matches!(second, Value::Undefined) {
                    len
                } else {
                    position(&second, len)
                };
                text[..end].ends_with(&needle()).into()
            }
            "padStart" | "padEnd" => {
                let target = first.to_number();
                let fill = if matches!(second, Value::Undefined) {
                    " ".into()
                } else {
                    second.js_string()
                };
                if target.is_nan() || target <= len as f64 || fill.is_empty() {
                    return Ok(s.into());
                }
                if target > MAX_STRING as f64 {
                    return Err(self.error("RangeError", "invalid string length"));
                }
                let pad = fill
                    .chars()
                    .cycle()
                    .take(target as usize - len)
                    .collect::<String>();
                if name == "padStart" {
                    pad + &s
                } else {
                    s + &pad
                }
                .into()
            }
            "repeat" => {
                let count = first.to_number().trunc();
                let count = if count.is_nan() { 0.0 } else { count };
                if count < 0.0 || count.is_infinite() {
                    return Err(self.error("RangeError", "invalid count"));
                }
                if s.len() as f64 * count > MAX_STRING as f64 {
                    return Err(self.error("RangeError", "invalid string length"));
                }
                s.repeat(count as usize).into()
            }
            "replace" | "replaceAll" => {
                let needle = needle();
                let mut out = String::new();
                let mut last = 0;
                let mut from = 0;
                while let Some(at) = (from <= len).then(|| find(&text, &needle, from)).flatten() {
                    self.step()?;
                    out.extend(&text[last..at]);
                    let replacement = if second.callable() {
                        let found = needle.iter().collect::<String>();
                        self.invoke(
                            second.clone(),
                            Value::Undefined,
                            vec![found.into(), at.into(), s.as_str().into()],
                            false,
                        )?
                        .js_string()
                    } else {
                        expand(&second.js_string(), &text, at, needle.len())
                    };
                    out.push_str(&replacement);
                    if out.len() > MAX_STRING {
                        return Err(self.error("RangeError", "invalid string length"));
                    }
                    last = at + needle.len();
                    if name == "replace" {
                        break;
                    }
                    from = if needle.is_empty() { at + 1 } else { last };
                }
                out.extend(&text[last..]);
                out.into()
            }
            "concat" => args.iter().fold(s, |s, v| s + &v.js_string()).into(),
            "localeCompare" => match s.as_str().cmp(first.js_string().as_str()) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            }
            .into(),
            _ => {
                let limit = args
                    .get(1)
                    .filter(|v| !matches!(v, Value::Undefined))
                    .map_or(u32::MAX as usize, |v| v.to_int32() as u32 as usize);
                let sep = first.js_string();
                let values = if limit == 0 {
                    Vec::new()
                } else if matches!(first, Value::Undefined) {
                    vec![s.into()]
                } else if sep.is_empty() {
                    s.chars()
                        .take(limit)
                        .map(|c| c.to_string().into())
                        .collect()
                } else {
                    s.split(&sep).take(limit).map(Value::from).collect()
                };
                self.make_array(values)
            }
        })
    }
}
