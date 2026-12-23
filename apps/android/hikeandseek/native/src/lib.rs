/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The native code of the Hike and Seek Android app, the JNI methods of `nl.bplaat.hikeandseek.Native`

#![allow(unsafe_code)]

use std::sync::atomic::{AtomicI32, Ordering};

use anyhow::Result;
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jint, jstring};
use jni::{Env, EnvUnowned};

mod area;
mod coords;
mod gpx;
mod layout;
mod ocr;
mod parser;
mod rd;
mod towns;
mod utm;
mod words;

// Run a native method body, errors throw a RuntimeException in Java. Panics do as well in debug builds, but
// abort the app in release builds.
fn with_env<'local, T: Default>(
    mut env: EnvUnowned<'local>,
    f: impl FnOnce(&mut Env<'local>) -> Result<T>,
) -> T {
    env.with_env(f).resolve::<ThrowRuntimeExAndDefault>()
}

fn new_string(env: &mut Env<'_>, text: impl AsRef<str>) -> Result<jstring> {
    Ok(JString::from_str(env, text)?.into_raw())
}

fn read_bytes(env: &Env<'_>, array: &JByteArray<'_>) -> Result<Vec<u8>> {
    let mut bytes = vec![0i8; array.len(env)?];
    array.get_region(env, 0, &mut bytes)?;
    Ok(bytes.into_iter().map(|byte| byte as u8).collect())
}

// The scans up to this id are cancelled
static CANCELLED_ID: AtomicI32 = AtomicI32::new(0);

/// Implements `static native String scan(int id, byte[] detectionModel, byte[] recognitionModel, byte[] luma, int width, int height)`
#[unsafe(no_mangle)]
pub extern "system" fn Java_nl_bplaat_hikeandseek_Native_scan<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    id: jint,
    detection_model: JByteArray<'local>,
    recognition_model: JByteArray<'local>,
    luma: JByteArray<'local>,
    width: jint,
    height: jint,
) -> jstring {
    with_env(env, |env| {
        let scanner = ocr::Scanner::new(
            read_bytes(env, &detection_model)?,
            read_bytes(env, &recognition_model)?,
        )?;
        let image = ocr::Image {
            luma: read_bytes(env, &luma)?,
            width: width.max(0) as usize,
            height: height.max(0) as usize,
        };
        let sheet = scanner.scan(image, || id <= CANCELLED_ID.load(Ordering::Relaxed))?;
        new_string(env, serde_json::to_string(&sheet)?)
    })
}

/// Implements `static native void cancelScan(int id)`
#[unsafe(no_mangle)]
pub extern "system" fn Java_nl_bplaat_hikeandseek_Native_cancelScan<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    id: jint,
) {
    CANCELLED_ID.fetch_max(id, Ordering::Relaxed);
}

/// Implements `static native String combine(String points, String added)`
#[unsafe(no_mangle)]
pub extern "system" fn Java_nl_bplaat_hikeandseek_Native_combine<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    points: JString<'local>,
    added: JString<'local>,
) -> jstring {
    with_env(env, |env| {
        let points = parser::combine(
            serde_json::from_str(&points.try_to_string(env)?)?,
            serde_json::from_str(&added.try_to_string(env)?)?,
        );
        new_string(env, serde_json::to_string(&points)?)
    })
}

/// Implements `static native String resolve(String request)`
#[unsafe(no_mangle)]
pub extern "system" fn Java_nl_bplaat_hikeandseek_Native_resolve<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    request: JString<'local>,
) -> jstring {
    with_env(env, |env| {
        let request = serde_json::from_str(&request.try_to_string(env)?)?;
        new_string(env, serde_json::to_string(&area::resolve(&request))?)
    })
}

/// Implements `static native boolean isCoordinate(String x, String y)`
#[unsafe(no_mangle)]
pub extern "system" fn Java_nl_bplaat_hikeandseek_Native_isCoordinate<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    x: JString<'local>,
    y: JString<'local>,
) -> jboolean {
    with_env(env, |env| {
        let (x, y) = (x.try_to_string(env)?, y.try_to_string(env)?);
        Ok(coords::read_position(&x, &y).is_some())
    })
}

/// Implements `static native String writeGpx(String request)`
#[unsafe(no_mangle)]
pub extern "system" fn Java_nl_bplaat_hikeandseek_Native_writeGpx<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    request: JString<'local>,
) -> jstring {
    with_env(env, |env| {
        let request = serde_json::from_str(&request.try_to_string(env)?)?;
        new_string(env, gpx::write(&request))
    })
}
