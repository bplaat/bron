/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(unsafe_code)]

use std::io;

use jni::objects::{Global, JObject, JString};
use jni::{JValue, jni_sig, jni_str};

use crate::Value;

pub(super) struct Store {
    preferences: Global<JObject<'static>>,
}

impl Store {
    pub(super) fn new(id: &str) -> io::Result<Self> {
        let preferences = ndk_context::with_context(|env, context| {
            let name = env.new_string(id)?;
            let preferences = env
                .call_method(
                    context,
                    jni_str!("getSharedPreferences"),
                    jni_sig!("(Ljava/lang/String;I)Landroid/content/SharedPreferences;"),
                    &[JValue::Object(&name), JValue::Int(0)],
                )?
                .l()?;
            env.new_global_ref(preferences)
        })
        .map_err(io::Error::other)?;
        Ok(Self { preferences })
    }

    pub(super) fn get(&self, key: &str) -> io::Result<Option<Value>> {
        ndk_context::with_env(|env| {
            let key = env.new_string(key)?;
            let values = env
                .call_method(
                    &self.preferences,
                    jni_str!("getAll"),
                    jni_sig!("()Ljava/util/Map;"),
                    &[],
                )?
                .l()?;
            let object = env
                .call_method(
                    &values,
                    jni_str!("get"),
                    jni_sig!("(Ljava/lang/Object;)Ljava/lang/Object;"),
                    &[JValue::Object(&key)],
                )?
                .l()?;
            if object.is_null() {
                return Ok(Ok(None));
            }
            let class = env.get_object_class(&object)?;
            let name = env
                .call_method(
                    &class,
                    jni_str!("getName"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            // SAFETY: Class.getName returns a java.lang.String in this JNI frame.
            let name = unsafe { JString::from_raw(env, name.into_raw()) }.try_to_string(env)?;
            let value = match name.as_str() {
                "java.lang.Boolean" => Value::Bool(
                    env.call_method(&object, jni_str!("booleanValue"), jni_sig!("()Z"), &[])?
                        .z()?,
                ),
                "java.lang.Integer" | "java.lang.Long" => Value::Integer(
                    env.call_method(&object, jni_str!("longValue"), jni_sig!("()J"), &[])?
                        .j()?,
                ),
                "java.lang.Float" => {
                    let value = env
                        .call_method(&object, jni_str!("floatValue"), jni_sig!("()F"), &[])?
                        .f()?;
                    if !value.is_finite() {
                        return Ok(Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "float out of range",
                        )));
                    }
                    Value::Float(value)
                }
                "java.lang.String" => {
                    // SAFETY: the runtime class was checked above; object is a live String.
                    let string = unsafe { JString::from_raw(env, object.into_raw()) };
                    Value::String(string.try_to_string(env)?)
                }
                _ => {
                    return Ok(Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "unsupported preference value",
                    )));
                }
            };
            Ok(Ok(Some(value)))
        })
        .map_err(io::Error::other)?
    }

    pub(super) fn set(&self, key: &str, value: Value) -> io::Result<()> {
        self.edit(key, Some(value))
    }

    pub(super) fn remove(&self, key: &str) -> io::Result<()> {
        self.edit(key, None)
    }

    fn edit(&self, key: &str, value: Option<Value>) -> io::Result<()> {
        let success = ndk_context::with_env(|env| {
            let key = env.new_string(key)?;
            let editor = env
                .call_method(
                    &self.preferences,
                    jni_str!("edit"),
                    jni_sig!("()Landroid/content/SharedPreferences$Editor;"),
                    &[],
                )?
                .l()?;
            let string;
            let (method, sig, value) = match value {
                Some(Value::Bool(value)) => (
                    jni_str!("putBoolean"),
                    jni_sig!("(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;"),
                    Some(JValue::Bool(value)),
                ),
                Some(Value::Integer(value)) => (
                    jni_str!("putLong"),
                    jni_sig!("(Ljava/lang/String;J)Landroid/content/SharedPreferences$Editor;"),
                    Some(JValue::Long(value)),
                ),
                Some(Value::Float(value)) => (
                    jni_str!("putFloat"),
                    jni_sig!("(Ljava/lang/String;F)Landroid/content/SharedPreferences$Editor;"),
                    Some(JValue::Float(value)),
                ),
                Some(Value::String(value)) => {
                    string = env.new_string(value)?;
                    (
                        jni_str!("putString"),
                        jni_sig!(
                            "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;"
                        ),
                        Some(JValue::Object(&string)),
                    )
                }
                None => (
                    jni_str!("remove"),
                    jni_sig!("(Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;"),
                    None,
                ),
            };
            let args = std::iter::once(JValue::Object(&key))
                .chain(value)
                .collect::<Vec<_>>();
            env.call_method(&editor, method, sig, &args)?;
            env.call_method(&editor, jni_str!("commit"), jni_sig!("()Z"), &[])?
                .z()
        })
        .map_err(io::Error::other)?;
        if success {
            Ok(())
        } else {
            Err(io::Error::other("SharedPreferences commit failed"))
        }
    }
}
