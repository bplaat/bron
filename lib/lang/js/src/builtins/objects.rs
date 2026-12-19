/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::arg;
use crate::heap::{Data, Kind, Object};
use crate::interpreter::Run;
use crate::{Context, Value};

impl Context {
    pub(super) fn object_method(
        &mut self,
        name: &str,
        this: Value,
        args: Vec<Value>,
    ) -> Run<Value> {
        let target = arg(&args, 0);
        let key = || arg(&args, 1).js_string();
        match name {
            "hasOwnProperty" => {
                if this.nullish() {
                    return Err(self.type_error(&format!("hasOwnProperty called on {this}")));
                }
                Ok(this.own(&target.js_string()).is_some().into())
            }
            "hasOwn" => {
                if target.nullish() {
                    return Err(self.type_error(&format!("cannot convert {target} to object")));
                }
                Ok(target.own(&key()).is_some().into())
            }
            "toString" => Ok(format!("[object {}]", self.tag(&this)).into()),
            "keys" | "values" | "entries" => {
                if target.nullish() {
                    return Err(self.type_error(&format!("cannot convert {target} to object")));
                }
                let mut values = Vec::new();
                for key in target.keys() {
                    let value = if name == "keys" {
                        Value::Undefined
                    } else {
                        self.read(&target, &key)?
                    };
                    values.push(match name {
                        "keys" => key.into(),
                        "values" => value,
                        _ => self.make_array(vec![key.into(), value]),
                    });
                }
                Ok(self.make_array(values))
            }
            "assign" => {
                if !matches!(target, Value::Object(_)) {
                    return Err(self.type_error("Object.assign target must be an object"));
                }
                for source in &args[1..] {
                    for key in source.keys() {
                        let value = self.read(source, &key)?;
                        self.write(&target, &key, value)?;
                    }
                }
                Ok(target)
            }
            "create" => {
                let obj = self.heap.alloc(Data::default());
                self.set_prototype(&obj, &target)?;
                if let props @ Value::Object(_) = arg(&args, 1) {
                    for key in props.keys() {
                        let descriptor = self.read(&props, &key)?;
                        self.define_property(&obj, &key, &descriptor)?;
                    }
                }
                Ok(obj.into())
            }
            "freeze" => {
                if let Value::Object(obj) = &target {
                    obj.write().frozen = true;
                }
                Ok(target)
            }
            "isFrozen" => Ok(match &target {
                Value::Object(obj) => obj.read().frozen,
                _ => true,
            }
            .into()),
            "getPrototypeOf" => {
                if target.nullish() {
                    return Err(self.type_error(&format!("cannot convert {target} to object")));
                }
                Ok(self.prototype(&target).map_or(Value::Null, Value::from))
            }
            "setPrototypeOf" => {
                if let Value::Object(obj) = &target {
                    self.set_prototype(obj, &arg(&args, 1))?;
                }
                Ok(target)
            }
            "defineProperty" => {
                let Value::Object(obj) = &target else {
                    return Err(self.type_error("Object.defineProperty requires an object"));
                };
                self.define_property(obj, &key(), &arg(&args, 2))?;
                Ok(target)
            }
            "getOwnPropertyNames" => {
                let mut names = target.keys();
                if let Value::Object(obj) = &target {
                    let data = obj.read();
                    if matches!(data.kind, Kind::Array(_)) {
                        names.push("length".into());
                    }
                    names.extend(
                        data.props
                            .keys()
                            .filter(|key| data.hidden(key) && !key.starts_with(['#', '%']))
                            .cloned(),
                    );
                } else if matches!(target, Value::String(_)) {
                    names.push("length".into());
                }
                let names = names.into_iter().map(Value::from).collect();
                Ok(self.make_array(names))
            }
            "fromEntries" => {
                let obj = self.heap.alloc(Data::default());
                let entries = self.iterable(&target)?.collect::<Vec<_>>();
                for entry in entries {
                    let key = self.read(&entry, "0")?.js_string();
                    let value = self.read(&entry, "1")?;
                    obj.put(&key, value);
                }
                Ok(obj.into())
            }
            _ => Err(self.type_error(&format!("unknown builtin {name}"))),
        }
    }

    fn set_prototype(&mut self, obj: &Object, proto: &Value) -> Run<()> {
        let parent = match proto {
            Value::Object(proto) => Some(proto.clone()),
            Value::Null => None,
            _ => return Err(self.type_error("prototype must be an object or null")),
        };
        if self.prototype(&obj.clone().into()) == parent {
            return Ok(());
        }
        // Object.prototype keeps a null prototype and chains stay acyclic.
        let value = Value::from(obj.clone());
        if self.prototypes.get("Object") == Some(obj)
            || parent.as_ref().is_some_and(|parent| {
                parent == obj || self.chain(&parent.clone().into()).any(|o| &o == obj)
            })
        {
            return Err(self.type_error(&format!(
                "cannot set the prototype of {}",
                self.inspect(&value)
            )));
        }
        let mut data = obj.write();
        data.orphan = parent.is_none();
        data.parent = parent;
        Ok(())
    }

    // Define a data or accessor property. A new property is not enumerable
    // unless the descriptor says so.
    fn define_property(&mut self, obj: &Object, key: &str, descriptor: &Value) -> Run<()> {
        if !matches!(descriptor, Value::Object(_)) {
            return Err(self.type_error("property descriptor must be an object"));
        }
        if obj.read().frozen {
            return Err(self.type_error(&format!("cannot define {key} on a frozen object")));
        }
        let existed = obj.own(key).is_some();
        let get = self.read(descriptor, "get")?;
        let set = self.read(descriptor, "set")?;
        if !matches!(get, Value::Undefined) || !matches!(set, Value::Undefined) {
            if [&get, &set]
                .iter()
                .any(|f| !matches!(f, Value::Undefined) && !f.callable())
            {
                return Err(self.type_error("getter and setter must be functions"));
            }
            let get = Some(get).filter(Value::callable);
            let set = Some(set).filter(Value::callable);
            self.define_accessor(obj, key, get, set);
        } else if self.property(descriptor, "value").is_some() {
            let value = self.read(descriptor, "value")?;
            if matches!(obj.read().kind, Kind::Array(_)) {
                self.write(&obj.clone().into(), key, value)?;
            } else {
                obj.put(key, value);
            }
        } else if !existed {
            obj.put(key, Value::Undefined);
        }
        if self.property(descriptor, "enumerable").is_some() {
            let enumerable = self.read(descriptor, "enumerable")?.is_truthy();
            obj.hide(key, !enumerable);
        } else if !existed {
            obj.hide(key, true);
        }
        Ok(())
    }

    fn tag(&self, value: &Value) -> &'static str {
        match value {
            Value::Undefined => "Undefined",
            Value::Null => "Null",
            Value::Boolean(_) => "Boolean",
            Value::Number(_) => "Number",
            Value::String(_) => "String",
            _ if value.is_array() => "Array",
            _ if value.callable() => "Function",
            Value::Object(obj) => match &obj.read().kind {
                Kind::Map { set: true, .. } => "Set",
                Kind::Map { set: false, .. } => "Map",
                _ if self
                    .prototypes
                    .get("Error")
                    .is_some_and(|error| self.chain(value).any(|proto| &proto == error)) =>
                {
                    "Error"
                }
                _ => "Object",
            },
            Value::NativeFunction(_) => "Function",
        }
    }
}
