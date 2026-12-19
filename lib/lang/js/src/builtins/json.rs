/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::iter::Peekable;
use std::str::CharIndices;

use super::{MAX_STRING, arg};
use crate::heap::{Data, Object};
use crate::interpreter::Run;
use crate::{Context, Value};

fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    text: &'a str,
    chars: Peekable<CharIndices<'a>>,
}

impl Parser<'_> {
    fn skip_whitespace(&mut self) {
        while self
            .chars
            .next_if(|(_, c)| matches!(c, ' ' | '\t' | '\n' | '\r'))
            .is_some()
        {}
    }

    fn position(&mut self) -> usize {
        self.chars.peek().map_or(self.text.len(), |(i, _)| *i)
    }

    fn eat(&mut self, c: char) -> bool {
        self.chars.next_if(|(_, next)| *next == c).is_some()
    }

    fn string(&mut self) -> Option<String> {
        let mut s = String::new();
        loop {
            match self.chars.next()?.1 {
                '"' => return Some(s),
                '\\' => s.push(match self.chars.next()?.1 {
                    '"' => '"',
                    '\\' => '\\',
                    '/' => '/',
                    'b' => '\x08',
                    'f' => '\x0c',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'u' => {
                        let unit = self.unit()?;
                        // Combine surrogate pairs; a lone surrogate becomes U+FFFD.
                        if (0xd800..0xdc00).contains(&unit)
                            && self.text[self.position()..].starts_with("\\u")
                        {
                            self.chars.next();
                            self.chars.next();
                            let low = self.unit()?;
                            s.extend(
                                char::decode_utf16([unit, low])
                                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)),
                            );
                            continue;
                        }
                        char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER)
                    }
                    _ => return None,
                }),
                c if c < ' ' => return None,
                c => s.push(c),
            }
        }
    }

    fn unit(&mut self) -> Option<u16> {
        let mut unit = 0;
        for _ in 0..4 {
            unit = unit * 16 + self.chars.next()?.1.to_digit(16)? as u16;
        }
        Some(unit)
    }

    fn number(&mut self) -> Option<f64> {
        let start = self.position();
        self.eat('-');
        if !self.eat('0') {
            if !self.chars.peek().is_some_and(|(_, c)| c.is_ascii_digit()) {
                return None;
            }
            while self.chars.next_if(|(_, c)| c.is_ascii_digit()).is_some() {}
        }
        if self.eat('.') {
            self.chars.next_if(|(_, c)| c.is_ascii_digit())?;
            while self.chars.next_if(|(_, c)| c.is_ascii_digit()).is_some() {}
        }
        if self.eat('e') || self.eat('E') {
            let _ = self.eat('+') || self.eat('-');
            self.chars.next_if(|(_, c)| c.is_ascii_digit())?;
            while self.chars.next_if(|(_, c)| c.is_ascii_digit()).is_some() {}
        }
        let end = self.position();
        self.text[start..end].parse().ok()
    }
}

impl Context {
    pub(super) fn json(&mut self, name: &str, args: &[Value]) -> Run<Value> {
        let value = arg(args, 0);
        if name == "parse" {
            let text = value.js_string();
            let mut parser = Parser {
                text: &text,
                chars: text.char_indices().peekable(),
            };
            let result = self.parse_value(&mut parser)?;
            parser.skip_whitespace();
            if parser.chars.peek().is_some() {
                return Err(self.json_error(&mut parser));
            }
            return Ok(result);
        }
        if !arg(args, 1).nullish() {
            return Err(self.type_error("JSON.stringify replacer is not supported"));
        }
        let indent = match arg(args, 2) {
            Value::Number(n) => " ".repeat(n.clamp(0.0, 10.0) as usize),
            Value::String(s) => s.chars().take(10).collect(),
            _ => String::new(),
        };
        let mut out = String::new();
        let written = self.stringify(&value, &indent, "", &mut Vec::new(), &mut out)?;
        Ok(if written {
            out.into()
        } else {
            Value::Undefined
        })
    }

    // Append the JSON text of a value. Return false for values that are
    // skipped in objects, such as undefined and functions.
    fn stringify(
        &mut self,
        value: &Value,
        indent: &str,
        current: &str,
        stack: &mut Vec<Object>,
        out: &mut String,
    ) -> Run<bool> {
        self.step()?;
        if out.len() > MAX_STRING {
            return Err(self.error("RangeError", "invalid string length"));
        }
        let mut value = value.clone();
        if matches!(value, Value::Object(_)) {
            let to_json = self.read(&value, "toJSON")?;
            if to_json.callable() {
                value = self.invoke(to_json, value, Vec::new(), false)?;
            }
        }
        match &value {
            Value::Null => out.push_str("null"),
            Value::Boolean(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) if n.is_finite() => out.push_str(&value.js_string()),
            Value::Number(_) => out.push_str("null"),
            Value::String(s) => quote(s, out),
            Value::Undefined | Value::NativeFunction(_) => return Ok(false),
            Value::Object(_) if value.callable() => return Ok(false),
            Value::Object(obj) => {
                if stack.contains(obj) {
                    return Err(self.type_error("cannot convert a cyclic structure to JSON"));
                }
                stack.push(obj.clone());
                let inner = format!("{current}{indent}");
                let array = value.is_array();
                let mut items = Vec::new();
                if array {
                    for item in value.elements().unwrap_or_default() {
                        let mut text = String::new();
                        if !self
                            .nested(|ctx| ctx.stringify(&item, indent, &inner, stack, &mut text))?
                        {
                            text = "null".into();
                        }
                        items.push(text);
                    }
                } else {
                    for key in value.keys() {
                        let item = self.read(&value, &key)?;
                        let mut text = String::new();
                        quote(&key, &mut text);
                        text.push(':');
                        if !indent.is_empty() {
                            text.push(' ');
                        }
                        if self
                            .nested(|ctx| ctx.stringify(&item, indent, &inner, stack, &mut text))?
                        {
                            items.push(text);
                        }
                    }
                }
                stack.pop();
                let (open, close) = if array { ('[', ']') } else { ('{', '}') };
                out.push(open);
                if !items.is_empty() {
                    if indent.is_empty() {
                        out.push_str(&items.join(","));
                    } else {
                        let separator = format!(",\n{inner}");
                        out.push('\n');
                        out.push_str(&inner);
                        out.push_str(&items.join(&separator));
                        out.push('\n');
                        out.push_str(current);
                    }
                }
                out.push(close);
            }
        }
        Ok(true)
    }

    fn json_error(&mut self, parser: &mut Parser<'_>) -> crate::interpreter::Flow {
        let at = parser.position();
        let message = match parser.chars.peek() {
            Some((_, c)) => format!("unexpected '{c}' in JSON at position {at}"),
            None => "unexpected end of JSON input".into(),
        };
        self.error("SyntaxError", &message)
    }

    fn parse_value(&mut self, parser: &mut Parser<'_>) -> Run<Value> {
        self.step()?;
        parser.skip_whitespace();
        let Some(&(_, c)) = parser.chars.peek() else {
            return Err(self.json_error(parser));
        };
        let value = match c {
            '{' | '[' => {
                parser.chars.next();
                let array = c == '[';
                let close = if array { ']' } else { '}' };
                let obj = (!array).then(|| self.heap.alloc(Data::default()));
                let mut items = Vec::new();
                parser.skip_whitespace();
                if !parser.eat(close) {
                    loop {
                        parser.skip_whitespace();
                        let key = if array {
                            String::new()
                        } else {
                            if !parser.eat('"') {
                                return Err(self.json_error(parser));
                            }
                            let key = parser.string().ok_or_else(|| self.json_error(parser))?;
                            parser.skip_whitespace();
                            if !parser.eat(':') {
                                return Err(self.json_error(parser));
                            }
                            key
                        };
                        let item = self.nested(|ctx| ctx.parse_value(parser))?;
                        match &obj {
                            Some(obj) => obj.put(&key, item),
                            None => items.push(item),
                        }
                        parser.skip_whitespace();
                        if parser.eat(close) {
                            break;
                        }
                        if !parser.eat(',') {
                            return Err(self.json_error(parser));
                        }
                    }
                }
                match obj {
                    Some(obj) => obj.into(),
                    None => self.make_array(items),
                }
            }
            '"' => {
                parser.chars.next();
                parser
                    .string()
                    .ok_or_else(|| self.json_error(parser))?
                    .into()
            }
            '-' | '0'..='9' => parser
                .number()
                .ok_or_else(|| self.json_error(parser))?
                .into(),
            _ => {
                let rest = &parser.text[parser.position()..];
                let (word, value) = [
                    ("true", Value::Boolean(true)),
                    ("false", Value::Boolean(false)),
                    ("null", Value::Null),
                ]
                .into_iter()
                .find(|(word, _)| rest.starts_with(word))
                .ok_or_else(|| self.json_error(parser))?;
                for _ in 0..word.len() {
                    parser.chars.next();
                }
                value
            }
        };
        Ok(value)
    }
}
