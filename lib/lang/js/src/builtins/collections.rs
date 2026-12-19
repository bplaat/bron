/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use indexmap::IndexMap;

use super::arg;
use crate::heap::{Data, Key, Kind};
use crate::interpreter::Run;
use crate::{Context, Value};

// Map and Set keys store -0 as +0.
fn normalize(value: Value) -> Value {
    match value {
        Value::Number(n) => Value::Number(n + 0.0),
        value => value,
    }
}

impl Context {
    pub(super) fn collection(&mut self, set: bool, init: &Value) -> Run<Value> {
        let obj = self.heap.alloc(Data {
            kind: Kind::Map {
                entries: IndexMap::new(),
                set,
            },
            parent: self
                .prototypes
                .get(if set { "Set" } else { "Map" })
                .cloned(),
            ..Data::default()
        });
        let value = Value::from(obj);
        if !init.nullish() {
            let items = self.iterable(init)?.collect::<Vec<_>>();
            for item in items {
                self.step()?;
                if set {
                    self.map_method("add", value.clone(), vec![item])?;
                } else {
                    if !matches!(item, Value::Object(_)) {
                        return Err(self.type_error("Map entries must be [key, value] arrays"));
                    }
                    let key = self.read(&item, "0")?;
                    let entry = self.read(&item, "1")?;
                    self.map_method("set", value.clone(), vec![key, entry])?;
                }
            }
        }
        Ok(value)
    }

    pub(super) fn map_method(&mut self, name: &str, this: Value, args: Vec<Value>) -> Run<Value> {
        let entries = match &this {
            Value::Object(obj) => match &obj.read().kind {
                Kind::Map { entries, .. } => Some(entries.len()),
                _ => None,
            },
            _ => None,
        };
        let (Some(size), Value::Object(obj)) = (entries, &this) else {
            return Err(self.type_error(&format!("{name} requires a Map or Set")));
        };
        let key = normalize(arg(&args, 0));
        let mut data = obj.write();
        let Kind::Map { entries, .. } = &mut data.kind else {
            unreachable!()
        };
        Ok(match name {
            "size" => size.into(),
            "get" => entries
                .get(&Key::from(&key))
                .map(|(_, v)| v.clone())
                .unwrap_or_default(),
            "has" => entries.contains_key(&Key::from(&key)).into(),
            "set" | "add" => {
                let value = if name == "add" {
                    key.clone()
                } else {
                    arg(&args, 1)
                };
                entries.insert(Key::from(&key), (key, value));
                drop(data);
                this
            }
            "delete" => entries.shift_remove(&Key::from(&key)).is_some().into(),
            "clear" => {
                entries.clear();
                Value::Undefined
            }
            _ => {
                // Iterate a snapshot, so callbacks may change the collection.
                let snapshot = entries.values().cloned().collect::<Vec<_>>();
                drop(data);
                if name == "forEach" {
                    if !key.callable() {
                        return Err(self.type_error("forEach expects a function"));
                    }
                    for (k, v) in snapshot {
                        self.invoke(key.clone(), arg(&args, 1), vec![v, k, this.clone()], false)?;
                    }
                    return Ok(Value::Undefined);
                }
                let mut values = Vec::with_capacity(snapshot.len());
                for (k, v) in snapshot {
                    values.push(match name {
                        "keys" => k,
                        "values" => v,
                        _ => self.make_array(vec![k, v]),
                    });
                }
                self.make_array(values)
            }
        })
    }
}
