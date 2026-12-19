/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::arg;
use crate::interpreter::Run;
use crate::lexer::whitespace;
use crate::value::exponentiate;
use crate::{Context, Value};

pub(super) fn convert(name: &str, args: &[Value]) -> Value {
    let v = arg(args, 0);
    match name {
        "Number" => {
            if args.is_empty() {
                0.into()
            } else {
                v.to_number().into()
            }
        }
        "Boolean" => v.is_truthy().into(),
        "String" => {
            if args.is_empty() {
                "".into()
            } else {
                v.js_string().into()
            }
        }
        "Number.isNaN" => matches!(v,Value::Number(n) if n.is_nan()).into(),
        "Number.isFinite" => matches!(v,Value::Number(n) if n.is_finite()).into(),
        "Number.isInteger" => {
            matches!(v, Value::Number(n) if n.is_finite() && n.fract() == 0.0).into()
        }
        "Number.isSafeInteger" => matches!(
            v,
            Value::Number(n) if n.fract() == 0.0 && n.abs() <= 9007199254740991.0
        )
        .into(),
        "isNaN" => v.to_number().is_nan().into(),
        "isFinite" => v.to_number().is_finite().into(),
        "parseInt" => parse_int(
            v.js_string().trim_start_matches(whitespace),
            arg(args, 1).to_int32(),
        )
        .into(),
        _ => parse_float(v.js_string().trim_start_matches(whitespace)).into(),
    }
}

fn parse_int(text: &str, mut radix: i32) -> f64 {
    let sign = if text.starts_with('-') { -1.0 } else { 1.0 };
    let mut digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if matches!(radix, 0 | 16) && (digits.starts_with("0x") || digits.starts_with("0X")) {
        digits = &digits[2..];
        radix = 16;
    }
    if radix == 0 {
        radix = 10;
    }
    if !(2..=36).contains(&radix) {
        return f64::NAN;
    }
    let mut value = None;
    for c in digits.chars() {
        let Some(n) = c.to_digit(radix as u32) else {
            break;
        };
        value = Some(value.unwrap_or(0.0) * f64::from(radix) + f64::from(n));
    }
    sign * value.unwrap_or(f64::NAN)
}

fn parse_float(text: &str) -> f64 {
    let mut chars = text.chars().peekable();
    chars.next_if(|c| matches!(c, '+' | '-'));
    if text
        .strip_prefix(['+', '-'])
        .unwrap_or(text)
        .starts_with("Infinity")
    {
        return if text.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    while chars.next_if(char::is_ascii_digit).is_some() {}
    if chars.next_if_eq(&'.').is_some() {
        while chars.next_if(char::is_ascii_digit).is_some() {}
    }
    let mut len = text.len() - chars.clone().map(char::len_utf8).sum::<usize>();
    if chars.next_if(|c| matches!(c, 'e' | 'E')).is_some() {
        chars.next_if(|c| matches!(c, '+' | '-'));
        if chars.next_if(char::is_ascii_digit).is_some() {
            while chars.next_if(char::is_ascii_digit).is_some() {}
            len = text.len() - chars.map(char::len_utf8).sum::<usize>();
        }
    }
    text[..len].parse().unwrap_or(f64::NAN)
}

// Format a number in a radix from 2 to 36.
fn radix_string(n: f64, radix: u32) -> String {
    if radix == 10 || !n.is_finite() {
        return Value::from(n).js_string();
    }
    let mut digits = Vec::new();
    let mut int = n.abs().trunc();
    loop {
        digits.push(char::from_digit((int % f64::from(radix)) as u32, radix).unwrap_or('0'));
        int = (int / f64::from(radix)).trunc();
        if int == 0.0 {
            break;
        }
    }
    if n < 0.0 {
        digits.push('-');
    }
    digits.reverse();
    let mut fraction = n.abs().fract();
    if fraction > 0.0 {
        digits.push('.');
        // Power of two radices expand exactly, others are cut off.
        let limit = if radix.is_power_of_two() { 1100 } else { 52 };
        for _ in 0..limit {
            fraction *= f64::from(radix);
            let digit = fraction.trunc();
            digits.push(char::from_digit(digit as u32, radix).unwrap_or('0'));
            fraction -= digit;
            if fraction == 0.0 {
                break;
            }
        }
    }
    digits.into_iter().collect()
}

// Round half away from zero on the exact decimal expansion, like toFixed.
fn fixed(n: f64, places: usize) -> String {
    let exact = format!("{:.1100}", n.abs());
    let (int, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits: Vec<u8> = int.bytes().chain(fraction.bytes().take(places)).collect();
    if fraction.as_bytes().get(places).is_some_and(|d| *d >= b'5') {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, b'1');
                break;
            }
            i -= 1;
            if digits[i] == b'9' {
                digits[i] = b'0';
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let split = digits.len() - places;
    let mut text = String::from(if n < 0.0 { "-" } else { "" });
    text.push_str(std::str::from_utf8(&digits[..split]).unwrap_or("0"));
    if places > 0 {
        text.push('.');
        text.push_str(std::str::from_utf8(&digits[split..]).unwrap_or(""));
    }
    text
}

impl Context {
    pub(super) fn number_method(&mut self, name: &str, this: &Value, args: &[Value]) -> Run<Value> {
        let digits = arg(args, 0);
        match (name, this) {
            ("toString", Value::Boolean(b)) => Ok(b.to_string().into()),
            ("toString", Value::Number(n)) => {
                let radix = if matches!(digits, Value::Undefined) {
                    10.0
                } else {
                    digits.to_number().trunc()
                };
                if !(2.0..=36.0).contains(&radix) {
                    return Err(self.error("RangeError", "radix must be between 2 and 36"));
                }
                Ok(radix_string(*n, radix as u32).into())
            }
            ("toFixed", Value::Number(n)) => {
                let places = digits.to_number().trunc();
                let places = if places.is_nan() { 0.0 } else { places };
                if !(0.0..=100.0).contains(&places) {
                    return Err(self.error("RangeError", "digits must be between 0 and 100"));
                }
                Ok(if n.is_finite() && n.abs() < 1e21 {
                    fixed(*n, places as usize)
                } else {
                    Value::Number(*n).js_string()
                }
                .into())
            }
            _ => Err(self.type_error(&format!("{name} requires a number or boolean"))),
        }
    }

    pub(super) fn math(&mut self, name: &str, args: &[Value]) -> f64 {
        let x = args.first().map_or(f64::NAN, Value::to_number);
        let y = || args.get(1).map_or(f64::NAN, Value::to_number);
        match name {
            "abs" => x.abs(),
            "sign" if x == 0.0 => x,
            "sign" => x.signum(),
            "sqrt" => x.sqrt(),
            "cbrt" => x.cbrt(),
            "pow" => exponentiate(x, y()),
            "exp" => x.exp(),
            "log" => x.ln(),
            "log2" => x.log2(),
            "log10" => x.log10(),
            "sin" => x.sin(),
            "cos" => x.cos(),
            "tan" => x.tan(),
            "asin" => x.asin(),
            "acos" => x.acos(),
            "atan" => x.atan(),
            "atan2" => x.atan2(y()),
            "expm1" => x.exp_m1(),
            "log1p" => x.ln_1p(),
            "asinh" => x.asinh(),
            "acosh" => x.acosh(),
            "atanh" => x.atanh(),
            "fround" => f64::from(x as f32),
            "clz32" => f64::from((arg(args, 0).to_int32() as u32).leading_zeros()),
            "imul" => f64::from(
                arg(args, 0)
                    .to_int32()
                    .wrapping_mul(arg(args, 1).to_int32()),
            ),
            "sinh" => x.sinh(),
            "cosh" => x.cosh(),
            "tanh" => x.tanh(),
            "floor" => x.floor(),
            "ceil" => x.ceil(),
            "trunc" => x.trunc(),
            "round" if x.fract() == -0.5 => x.ceil(),
            "round" => x.round(),
            "hypot" => args.iter().map(Value::to_number).fold(0.0, f64::hypot),
            "min" | "max" => {
                let min = name == "min";
                let mut n = if min {
                    f64::INFINITY
                } else {
                    f64::NEG_INFINITY
                };
                for v in args {
                    let x = v.to_number();
                    if x.is_nan() {
                        return x;
                    }
                    if (min && x < n)
                        || (!min && x > n)
                        || (x == 0.0 && n == 0.0 && x.is_sign_negative() == min)
                    {
                        n = x;
                    }
                }
                n
            }
            "random" => {
                self.random ^= self.random << 13;
                self.random ^= self.random >> 7;
                self.random ^= self.random << 17;
                (self.random >> 11) as f64 / (1u64 << 53) as f64
            }
            _ => f64::NAN,
        }
    }
}
