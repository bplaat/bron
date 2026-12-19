/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fmt;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub(crate) struct Location {
    pub file: Rc<str>,
    pub line: usize,
    column: usize,
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.file, self.line, self.column)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Kind {
    Word,
    Symbol,
    Number(f64),
    String,
    // A template without substitutions.
    TemplateString,
    // Text before the first substitution, between two, and after the last.
    TemplateHead,
    Template,
    TemplateEnd,
    End,
}

#[derive(Debug)]
pub(crate) struct Token {
    pub kind: Kind,
    pub text: String,
    // Source text of a template part, without its delimiters.
    pub raw: Option<String>,
    pub at: Location,
}

struct Lexer<'a> {
    rest: &'a str,
    at: Location,
}

pub(crate) const fn whitespace(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

fn identifier_start(c: char) -> bool {
    c.is_alphabetic()
        || matches!(
            c,
            '_' | '$' | '\u{2118}' | '\u{212e}' | '\u{309b}' | '\u{309c}'
        )
}

fn identifier_part(c: char) -> bool {
    identifier_start(c) || c.is_alphanumeric() || matches!(c, '\u{200c}' | '\u{200d}' | '\u{b7}')
}

const fn line_terminator(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{2028}' | '\u{2029}')
}

const OPERATORS: &[&str] = &[
    ">>>=", "===", "!==", "...", ">>>", "<<=", ">>=", "**=", "&&=", "||=", "??=", "?.", "??", "=>",
    "++", "--", "**", "&&", "||", "==", "!=", "<=", ">=", "<<", ">>", "+=", "-=", "*=", "/=", "%=",
    "&=", "|=", "^=",
];

pub(crate) fn lex(file: &str, text: &str) -> Result<Vec<Token>, String> {
    let mut lexer = Lexer {
        rest: text,
        at: Location {
            file: file.into(),
            line: 1,
            column: 1,
        },
    };
    let mut tokens = Vec::new();
    let mut templates = Vec::new();
    let mut braces = 0usize;
    while let Some(c) = lexer.peek() {
        let at = lexer.at.clone();
        let start = lexer.rest;
        let mut kind = Kind::Symbol;
        let mut decoded = None;
        let mut raw = None;
        if whitespace(c) {
            lexer.bump();
            continue;
        } else if start.starts_with("//") {
            lexer.skip(|c| !line_terminator(c));
            continue;
        } else if start.starts_with("/*") {
            lexer.take(2);
            while !lexer.rest.starts_with("*/") {
                if lexer.bump().is_none() {
                    return Err(format!("SyntaxError: unfinished comment at {at}"));
                }
            }
            lexer.take(2);
            continue;
        } else if identifier_start(c)
            || start.starts_with("\\u")
            || (c == '#'
                && (start[1..].chars().next().is_some_and(identifier_start)
                    || start[1..].starts_with("\\u")))
        {
            // Private names lex as words that keep their '#'.
            decoded = Some(
                lexer
                    .identifier()
                    .ok_or_else(|| format!("SyntaxError: invalid identifier at {at}"))?,
            );
            kind = Kind::Word;
        } else if c.is_ascii_digit()
            || (c == '.' && start.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
        {
            kind = Kind::Number(
                lexer
                    .number()
                    .ok_or_else(|| format!("SyntaxError: invalid number at {at}"))?,
            );
        } else if matches!(c, '\'' | '"' | '`') || (c == '}' && templates.last() == Some(&braces)) {
            let quote = if c == '}' {
                templates.pop();
                '`'
            } else {
                c
            };
            lexer.bump();
            let (s, more) = lexer
                .string(quote)
                .ok_or_else(|| format!("SyntaxError: invalid string at {at}"))?;
            decoded = Some(s);
            kind = match (c, more) {
                ('}', true) => Kind::Template,
                ('}', false) => Kind::TemplateEnd,
                (_, true) => Kind::TemplateHead,
                ('`', false) => Kind::TemplateString,
                _ => Kind::String,
            };
            if more {
                templates.push(braces);
            }
            if quote == '`' {
                let source = &start[1..start.len() - lexer.rest.len() - if more { 2 } else { 1 }];
                raw = Some(source.replace("\r\n", "\n").replace('\r', "\n"));
            }
        } else if start.starts_with("?.") && start.as_bytes().get(2).is_some_and(u8::is_ascii_digit)
        {
            // A decimal fraction can follow the conditional operator.
            lexer.bump();
        } else if let Some(op) = OPERATORS.iter().find(|op| start.starts_with(**op)) {
            lexer.take(op.len());
        } else if "()[]{}:;,.?=+-*/%&|^~!<>".contains(c) {
            lexer.bump();
            match c {
                '{' => braces += 1,
                '}' => braces = braces.saturating_sub(1),
                _ => {}
            }
        } else {
            return Err(format!("SyntaxError: unexpected '{c}' at {at}"));
        }
        let text = decoded.unwrap_or_else(|| start[..start.len() - lexer.rest.len()].to_owned());
        tokens.push(Token {
            kind,
            text,
            raw,
            at,
        });
    }
    if !templates.is_empty() {
        return Err(format!("SyntaxError: unfinished template at {}", lexer.at));
    }
    tokens.push(Token {
        kind: Kind::End,
        text: String::new(),
        raw: None,
        at: lexer.at,
    });
    Ok(tokens)
}

impl Lexer<'_> {
    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.rest = &self.rest[c.len_utf8()..];
        if line_terminator(c) {
            if c == '\r' && self.rest.starts_with('\n') {
                self.rest = &self.rest[1..];
            }
            self.at.line += 1;
            self.at.column = 1;
        } else {
            self.at.column += 1;
        }
        Some(c)
    }

    fn take(&mut self, n: usize) {
        for _ in 0..n {
            self.bump();
        }
    }

    fn skip(&mut self, test: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&test) {
            self.bump();
        }
    }

    // Digits may be separated by single underscores.
    fn digits(&mut self, radix: u32) {
        loop {
            let before = self.rest.len();
            self.skip(|c| c.is_digit(radix));
            let mut next = self.rest.chars();
            if self.rest.len() == before
                || next.next() != Some('_')
                || !next.next().is_some_and(|c| c.is_digit(radix))
            {
                break;
            }
            self.bump();
        }
    }

    fn number(&mut self) -> Option<f64> {
        let start = self.rest;
        let radix = match start.as_bytes().get(..2) {
            Some(b"0x" | b"0X") => 16,
            Some(b"0o" | b"0O") => 8,
            Some(b"0b" | b"0B") => 2,
            _ => 10,
        };
        if radix != 10 {
            self.take(2);
            self.digits(radix);
            let digits = start[2..start.len() - self.rest.len()].replace('_', "");
            return u64::from_str_radix(&digits, radix).ok().map(|n| n as f64);
        }
        self.digits(10);
        if self.peek() == Some('.') {
            self.bump();
            self.digits(10);
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            self.bump();
            if matches!(self.peek(), Some('+' | '-')) {
                self.bump();
            }
            self.digits(10);
        }
        start[..start.len() - self.rest.len()]
            .replace('_', "")
            .parse()
            .ok()
    }

    fn identifier(&mut self) -> Option<String> {
        let mut name = String::new();
        if self.peek() == Some('#') {
            self.bump();
            name.push('#');
        }
        loop {
            let c = match self.peek() {
                Some('\\') => {
                    self.bump();
                    if self.bump()? != 'u' {
                        return None;
                    }
                    let c = char::from_u32(self.escape()?)?;
                    let valid = if name.is_empty() || name == "#" {
                        identifier_start(c)
                    } else {
                        identifier_part(c)
                    };
                    valid.then_some(c)?
                }
                Some(c) if identifier_part(c) => {
                    self.bump();
                    c
                }
                _ => return Some(name),
            };
            name.push(c);
        }
    }

    // The code of a \uXXXX or \u{X...} escape after its 'u'.
    fn escape(&mut self) -> Option<u32> {
        let braced = self.peek() == Some('{');
        if braced {
            self.bump();
        }
        let mut code = 0u32;
        let mut digits = 0;
        while digits < if braced { 8 } else { 4 } {
            if braced && self.peek() == Some('}') {
                break;
            }
            code = code * 16 + self.bump()?.to_digit(16)?;
            digits += 1;
        }
        if braced && (self.bump()? != '}' || digits == 0 || code > 0x10ffff) {
            return None;
        }
        (digits > 0).then_some(code)
    }

    fn string(&mut self, quote: char) -> Option<(String, bool)> {
        let mut s = String::new();
        loop {
            let c = self.bump()?;
            if c == quote {
                return Some((s, false));
            }
            if quote == '`' && c == '$' && self.peek() == Some('{') {
                self.bump();
                return Some((s, true));
            }
            if quote != '`' && matches!(c, '\n' | '\r') {
                return None;
            }
            if c != '\\' {
                // Template line breaks are normalized to a line feed.
                s.push(if quote == '`' && c == '\r' { '\n' } else { c });
                continue;
            }
            s.push(match self.bump()? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'v' => '\x0b',
                'f' => '\x0c',
                'b' => '\x08',
                '0' => '\0',
                '\n' | '\r' => continue,
                'x' => {
                    let high = self.bump()?.to_digit(16)?;
                    char::from_u32(high * 16 + self.bump()?.to_digit(16)?)?
                }
                'u' => {
                    let code = self.escape()?;
                    // Join a surrogate pair; a lone surrogate becomes U+FFFD.
                    if (0xd800..0xdc00).contains(&code) && self.rest.starts_with("\\u") {
                        let mut ahead = Lexer {
                            rest: &self.rest[2..],
                            at: self.at.clone(),
                        };
                        if let Some(low @ 0xdc00..0xe000) = ahead.escape() {
                            self.take(self.rest.len() - ahead.rest.len());
                            s.push(char::from_u32(
                                0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00),
                            )?);
                            continue;
                        }
                    }
                    char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
                }
                c => c,
            });
        }
    }
}
