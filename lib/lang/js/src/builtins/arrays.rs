/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::{arg, offset, relative};
use crate::expressions::MAX_ARRAY;
use crate::heap::Kind;
use crate::interpreter::Run;
use crate::{Context, Value};

impl Context {
    pub(super) fn array_from(&mut self, args: Vec<Value>) -> Run<Value> {
        let source = arg(&args, 0);
        let map = arg(&args, 1);
        if !matches!(map, Value::Undefined) && !map.callable() {
            return Err(self.type_error("Array.from mapper must be a function"));
        }
        let mut values = if source.nullish() {
            return Err(self.type_error(&format!("{source} is not iterable")));
        } else if matches!(source, Value::String(_))
            || source.is_array()
            || matches!(&source, Value::Object(obj) if matches!(obj.read().kind, Kind::Map { .. }))
        {
            self.iterable(&source)?.collect()
        } else {
            // Array-like objects provide a length and indexed elements.
            let length = self.read(&source, "length")?.to_number();
            let length = if length > 0.0 { length as usize } else { 0 };
            if length > MAX_ARRAY {
                return Err(self.error("RangeError", "array length limit"));
            }
            let mut values = Vec::with_capacity(length);
            for i in 0..length {
                self.step()?;
                values.push(self.read(&source, &i.to_string())?);
            }
            values
        };
        if map.callable() {
            for (i, value) in values.iter_mut().enumerate() {
                let item = std::mem::take(value);
                *value = self.invoke(map.clone(), arg(&args, 2), vec![item, i.into()], false)?;
            }
        }
        Ok(self.make_array(values))
    }

    fn flatten(&mut self, items: Vec<Option<Value>>, depth: f64, out: &mut Vec<Value>) -> Run<()> {
        for item in items.into_iter().flatten() {
            self.step()?;
            let nested = match &item {
                Value::Object(obj) if depth >= 1.0 => match &obj.read().kind {
                    Kind::Array(slots) => Some(slots.clone()),
                    _ => None,
                },
                _ => None,
            };
            match nested {
                Some(slots) => self.nested(|ctx| ctx.flatten(slots, depth - 1.0, out))?,
                None => out.push(item),
            }
            if out.len() > MAX_ARRAY {
                return Err(self.error("RangeError", "array length limit"));
            }
        }
        Ok(())
    }

    pub(super) fn array_method(&mut self, name: &str, this: Value, args: Vec<Value>) -> Run<Value> {
        let Value::Object(obj) = &this else {
            return Err(self.type_error("expected array"));
        };
        let len = match &obj.read().kind {
            Kind::Array(items) => items.len(),
            _ => return Err(self.type_error("expected array")),
        };
        let first = arg(&args, 0);
        let second = arg(&args, 1);
        if matches!(
            name,
            "push" | "pop" | "shift" | "unshift" | "reverse" | "splice" | "sort" | "fill"
        ) && obj.read().frozen
        {
            return Err(self.type_error("cannot modify a frozen array"));
        }
        match name {
            "at" => Ok(relative(&first, len)
                .and_then(|i| obj.own(&i.to_string()))
                .unwrap_or_default()),
            "fill" => {
                let start = offset(&second, len);
                let end = match args.get(2) {
                    None | Some(Value::Undefined) => len,
                    Some(end) => offset(end, len),
                };
                if let Kind::Array(items) = &mut obj.write().kind {
                    for slot in items.iter_mut().take(end).skip(start) {
                        *slot = Some(first.clone());
                    }
                }
                Ok(this)
            }
            "flat" => {
                let depth = if matches!(first, Value::Undefined) {
                    1.0
                } else {
                    first.to_number()
                };
                let items = match &obj.read().kind {
                    Kind::Array(items) => items.clone(),
                    _ => Vec::new(),
                };
                let mut out = Vec::new();
                self.flatten(items, depth, &mut out)?;
                Ok(self.make_array(out))
            }
            "lastIndexOf" => {
                let from = if args.len() < 2 {
                    len as f64 - 1.0
                } else {
                    let n = second.to_number().trunc();
                    if n < 0.0 { len as f64 + n } else { n }
                };
                if from < 0.0 {
                    return Ok((-1).into());
                }
                let from = (from as usize).min(len.saturating_sub(1));
                for i in (0..len.min(from + 1)).rev() {
                    if obj.own(&i.to_string()).is_some_and(|item| item == first) {
                        return Ok(i.into());
                    }
                }
                Ok((-1).into())
            }
            "push" | "pop" | "shift" | "unshift" | "reverse" | "splice" => {
                let (start, remove, insert) = match name {
                    "reverse" => {
                        if let Kind::Array(items) = &mut obj.write().kind {
                            items.reverse();
                        }
                        return Ok(this);
                    }
                    "push" => (len, 0, args),
                    "unshift" => (0, 0, args),
                    "pop" => (len.saturating_sub(1), len.min(1), vec![]),
                    "shift" => (0, len.min(1), vec![]),
                    _ => {
                        let start = offset(&first, len);
                        let remove = match args.len() {
                            0 => 0,
                            1 => len - start,
                            _ => (second.to_number() as usize).min(len - start),
                        };
                        (start, remove, args.into_iter().skip(2).collect())
                    }
                };
                let new_len = len - remove + insert.len();
                if new_len > MAX_ARRAY {
                    return Err(self.error("RangeError", "array length limit"));
                }
                let removed = match &mut obj.write().kind {
                    Kind::Array(items) => items
                        .splice(start..start + remove, insert.into_iter().map(Some))
                        .collect::<Vec<_>>(),
                    _ => Vec::new(),
                };
                Ok(match name {
                    "splice" => self.array_slots(removed),
                    "pop" | "shift" => removed.into_iter().next().flatten().unwrap_or_default(),
                    _ => new_len.into(),
                })
            }
            "slice" => {
                let start = offset(&first, len);
                let end = if matches!(second, Value::Undefined) {
                    len
                } else {
                    offset(&second, len)
                };
                let slots = match &obj.read().kind {
                    Kind::Array(items) => items[start..end.max(start)].to_vec(),
                    _ => Vec::new(),
                };
                Ok(self.array_slots(slots))
            }
            "concat" => {
                let mut out = Vec::new();
                for v in std::iter::once(this).chain(args) {
                    if let Value::Object(o) = &v
                        && let Kind::Array(slots) = &o.read().kind
                    {
                        out.extend_from_slice(slots);
                    } else {
                        out.push(Some(v));
                    }
                    if out.len() > MAX_ARRAY {
                        return Err(self.error("RangeError", "array length limit"));
                    }
                }
                Ok(self.array_slots(out))
            }
            "join" | "toString" => {
                let sep = if name == "toString" || matches!(first, Value::Undefined) {
                    ",".into()
                } else {
                    first.js_string()
                };
                let mut text = String::new();
                for (i, item) in this.elements().unwrap_or_default().into_iter().enumerate() {
                    if i != 0 {
                        text.push_str(&sep);
                    }
                    if !item.nullish() {
                        text.push_str(&item.js_string());
                    }
                }
                Ok(text.into())
            }
            "includes" | "indexOf" => {
                for i in offset(&second, len)..len {
                    let item = obj.own(&i.to_string());
                    if item.is_none() && name == "indexOf" {
                        continue;
                    }
                    let value = item.unwrap_or_default();
                    if value == first
                        || (name == "includes"
                            && matches!((&value,&first),(Value::Number(a),Value::Number(b)) if a.is_nan() && b.is_nan()))
                    {
                        return Ok(if name == "includes" {
                            true.into()
                        } else {
                            i.into()
                        });
                    }
                }
                Ok(if name == "includes" {
                    false.into()
                } else {
                    (-1).into()
                })
            }
            "sort" => {
                if !matches!(first, Value::Undefined) && !first.callable() {
                    return Err(self.type_error("expected comparator"));
                }
                // Compare a snapshot so callbacks can read and mutate the source.
                let mut values = match &obj.read().kind {
                    Kind::Array(slots) => slots.iter().flatten().cloned().collect::<Vec<_>>(),
                    _ => Vec::new(),
                };
                for i in 1..values.len() {
                    let mut j = i;
                    while j > 0 {
                        self.step()?;
                        let (a, b) = (&values[j - 1], &values[j]);
                        let swap = if matches!(b, Value::Undefined) {
                            false
                        } else if matches!(a, Value::Undefined) {
                            true
                        } else if first.callable() {
                            self.invoke(
                                first.clone(),
                                Value::Undefined,
                                vec![a.clone(), b.clone()],
                                false,
                            )?
                            .to_number()
                                > 0.0
                        } else {
                            a.js_string() > b.js_string()
                        };
                        if !swap {
                            break;
                        }
                        values.swap(j - 1, j);
                        j -= 1;
                    }
                }
                if let Kind::Array(slots) = &mut obj.write().kind {
                    // Only write back sorted items and clear holes in the original range.
                    // A comparator may have changed the length in either direction.
                    let count = values.len();
                    if slots.len() < count {
                        slots.resize(count, None);
                    }
                    for (slot, value) in slots.iter_mut().zip(values) {
                        *slot = Some(value);
                    }
                    let end = slots.len().min(len);
                    slots[count..end].fill(None);
                }
                Ok(this)
            }
            _ => {
                if !first.callable() {
                    return Err(self.type_error(&format!("{name} expects a function")));
                }
                let reverse = matches!(name, "findLast" | "findLastIndex" | "reduceRight");
                let reduce = matches!(name, "reduce" | "reduceRight");
                // Searches visit holes as undefined, other callbacks skip them.
                let search = matches!(name, "find" | "findIndex" | "findLast" | "findLastIndex");
                let mut out = Vec::new();
                let mut acc = args.get(1).cloned();
                for step in 0..len {
                    self.step()?;
                    let i = if reverse { len - 1 - step } else { step };
                    let item = obj.own(&i.to_string());
                    if item.is_none() && !search {
                        if name == "map" {
                            out.push(None);
                        }
                        continue;
                    }
                    let value = item.unwrap_or_default();
                    if reduce {
                        acc = Some(if let Some(prev) = acc {
                            self.invoke(
                                first.clone(),
                                Value::Undefined,
                                vec![prev, value, i.into(), this.clone()],
                                false,
                            )?
                        } else {
                            value
                        });
                        continue;
                    }
                    let result = self.invoke(
                        first.clone(),
                        second.clone(),
                        vec![value.clone(), i.into(), this.clone()],
                        false,
                    )?;
                    match name {
                        "map" => out.push(Some(result)),
                        "flatMap" => match &result {
                            Value::Object(o) if result.is_array() => {
                                if let Kind::Array(slots) = &o.read().kind {
                                    out.extend(slots.iter().filter(|slot| slot.is_some()).cloned());
                                }
                            }
                            _ => out.push(Some(result)),
                        },
                        "filter" if result.is_truthy() => out.push(Some(value)),
                        "find" | "findLast" if result.is_truthy() => return Ok(value),
                        "findIndex" | "findLastIndex" if result.is_truthy() => return Ok(i.into()),
                        "some" if result.is_truthy() => return Ok(true.into()),
                        "every" if !result.is_truthy() => return Ok(false.into()),
                        _ => {}
                    }
                    if out.len() > MAX_ARRAY {
                        return Err(self.error("RangeError", "array length limit"));
                    }
                }
                Ok(match name {
                    "map" | "filter" | "flatMap" => self.array_slots(out),
                    "reduce" | "reduceRight" => {
                        acc.ok_or_else(|| self.type_error("reduce of empty array"))?
                    }
                    "findIndex" | "findLastIndex" => (-1).into(),
                    "some" => false.into(),
                    "every" => true.into(),
                    _ => Value::Undefined,
                })
            }
        }
    }
}
