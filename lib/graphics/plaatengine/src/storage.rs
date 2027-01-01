/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Small settings and scores that survive a restart, in the native preferences store of every
//! platform. Reads of a missing or unreadable value give `None`, writes that fail are ignored so
//! a game never stops over its settings.

pub use preferences::Value;

/// The saved settings of a game.
pub struct Storage(Option<preferences::Preferences>);

impl Storage {
    pub(crate) fn new(app_id: &str) -> Self {
        Self(preferences::Preferences::new(app_id).ok())
    }

    /// A storage that saves nothing, for tests.
    #[cfg(not(any(target_vendor = "winxp", console)))]
    pub(crate) const fn memory() -> Self {
        Self(None)
    }

    /// A saved value.
    pub fn get(&self, key: &str) -> Option<Value> {
        self.0.as_ref()?.get(key).ok().flatten()
    }

    /// A saved whole number.
    pub fn get_i64(&self, key: &str) -> Option<i64> {
        match self.get(key)? {
            Value::Integer(value) => Some(value),
            _ => None,
        }
    }

    /// A saved number.
    pub fn get_f32(&self, key: &str) -> Option<f32> {
        match self.get(key)? {
            Value::Float(value) => Some(value),
            _ => None,
        }
    }

    /// A saved boolean.
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            Value::Bool(value) => Some(value),
            _ => None,
        }
    }

    /// A saved string.
    pub fn get_string(&self, key: &str) -> Option<String> {
        match self.get(key)? {
            Value::String(value) => Some(value),
            _ => None,
        }
    }

    /// Saves a value.
    pub fn set(&self, key: &str, value: impl Into<Value>) {
        if let Some(preferences) = &self.0 {
            // A value that can't be saved is only lost at the next start
            let _ = preferences.set(key, value);
        }
    }

    /// Removes a value.
    pub fn remove(&self, key: &str) {
        if let Some(preferences) = &self.0 {
            let _ = preferences.remove(key);
        }
    }
}
