/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Preferences in the `localStorage` of the page, each value a string with a type prefix.

use std::io;

use web_sys::Storage;

use crate::Value;

pub(super) struct Store {
    storage: Storage,
    prefix: String,
}

impl Store {
    pub(super) fn new(id: &str) -> io::Result<Self> {
        let storage = web_sys::window()
            .and_then(|window| window.local_storage().ok().flatten())
            .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "no local storage"))?;
        Ok(Self {
            storage,
            prefix: format!("{id}/"),
        })
    }

    fn key(&self, key: &str) -> String {
        format!("{}{key}", self.prefix)
    }

    pub(super) fn get(&self, key: &str) -> io::Result<Option<Value>> {
        match self.storage.get_item(&self.key(key)) {
            Ok(Some(item)) => decode(&item).map(Some),
            _ => Ok(None),
        }
    }

    pub(super) fn set(&self, key: &str, value: Value) -> io::Result<()> {
        self.storage
            .set_item(&self.key(key), &encode(&value))
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::StorageFull,
                    "local storage is full or unavailable",
                )
            })
    }

    pub(super) fn remove(&self, key: &str) -> io::Result<()> {
        let _ = self.storage.remove_item(&self.key(key));
        Ok(())
    }
}

fn encode(value: &Value) -> String {
    match value {
        Value::Bool(value) => format!("b:{value}"),
        Value::Integer(value) => format!("i:{value}"),
        Value::Float(value) => format!("f:{value}"),
        Value::String(value) => format!("s:{value}"),
    }
}

fn decode(item: &str) -> io::Result<Value> {
    let (kind, value) = item
        .split_once(':')
        .ok_or_else(|| invalid_data("unsupported preference value"))?;
    match kind {
        "b" => value.parse().map(Value::Bool).map_err(invalid_data),
        "i" => value.parse().map(Value::Integer).map_err(invalid_data),
        "f" => match value.parse::<f32>() {
            Ok(number) if number.is_finite() => Ok(Value::Float(number)),
            _ => Err(invalid_data("float out of range")),
        },
        "s" => Ok(Value::String(value.to_owned())),
        _ => Err(invalid_data("unsupported preference value")),
    }
}

fn invalid_data(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
