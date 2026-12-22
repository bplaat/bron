/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The native code of the Plaat2FA Android app, the JNI methods of `nl.plaatsoft.plaat2fa.Native`

#![allow(unsafe_code)]

use anyhow::{Context as _, Result, bail};
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jint, jlong, jstring};
use jni::{Env, EnvUnowned};
use serde::{Deserialize, Serialize};

// MARK: Utils
// Run a native method body, errors and panics throw a RuntimeException in Java
fn with_env<'local, T: Default>(
    mut env: EnvUnowned<'local>,
    f: impl FnOnce(&mut Env<'local>) -> Result<T>,
) -> T {
    env.with_env(f).resolve::<ThrowRuntimeExAndDefault>()
}

fn new_string(env: &mut Env<'_>, text: impl AsRef<str>) -> Result<jstring> {
    Ok(JString::from_str(env, text)?.into_raw())
}

fn parse_otp_type(value: &str) -> Result<otp::OtpType> {
    Ok(match value {
        "totp" => otp::OtpType::Totp,
        "hotp" => otp::OtpType::Hotp,
        "steam" => otp::OtpType::Steam,
        _ => bail!("Unknown OTP type: {value}"),
    })
}

// MARK: Codes
/// Implements `static native String code(String otpType, String secret, String algorithm, int digits, int period, long counter, long unixSeconds)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_nl_plaatsoft_plaat2fa_Native_code<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    otp_type: JString<'local>,
    secret: JString<'local>,
    algorithm: JString<'local>,
    digits: jint,
    period: jint,
    counter: jlong,
    unix_seconds: jlong,
) -> jstring {
    with_env(env, |env| {
        let account = otp::Account {
            otp_type: parse_otp_type(&otp_type.try_to_string(env)?)?,
            secret: secret.try_to_string(env)?,
            algorithm: otp::OtpAlgorithm::parse(&algorithm.try_to_string(env)?)?,
            digits: digits as i64,
            period: period as i64,
            counter,
            ..Default::default()
        };
        let (code, _) = account.code(unix_seconds.max(0) as u64)?;
        new_string(env, code)
    })
}

/// Implements `static native @Nullable String normalizeSecret(String secret)`, null when the
/// secret is no valid Base32
#[unsafe(no_mangle)]
pub extern "system" fn Java_nl_plaatsoft_plaat2fa_Native_normalizeSecret<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    secret: JString<'local>,
) -> jstring {
    with_env(env, |env| {
        let secret = otp::normalize_secret(&secret.try_to_string(env)?);
        if otp::base32_decode(&secret).is_none_or(|bytes| bytes.is_empty()) {
            return Ok(std::ptr::null_mut());
        }
        new_string(env, secret)
    })
}

// MARK: Imports and exports
#[derive(Serialize)]
struct Import {
    format: plaat2fa_shared::ImportFormat,
    accounts: Vec<otp::Account>,
}

/// Implements `static native String parseImport(String content)`, returns the JSON of the
/// format and the accounts
#[unsafe(no_mangle)]
pub extern "system" fn Java_nl_plaatsoft_plaat2fa_Native_parseImport<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    content: JString<'local>,
) -> jstring {
    with_env(env, |env| {
        let (format, accounts) = plaat2fa_shared::parse_import(&content.try_to_string(env)?)?;
        new_string(env, serde_json::to_string(&Import { format, accounts })?)
    })
}

#[derive(Deserialize)]
struct ExportAccount {
    id: String,
    #[serde(flatten)]
    account: otp::Account,
}

/// Implements `static native String exportTwofauth(String accounts, String datetime)`, the
/// accounts are a JSON array of accounts with their id
#[unsafe(no_mangle)]
pub extern "system" fn Java_nl_plaatsoft_plaat2fa_Native_exportTwofauth<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    accounts: JString<'local>,
    datetime: JString<'local>,
) -> jstring {
    with_env(env, |env| {
        let accounts = serde_json::from_str::<Vec<ExportAccount>>(&accounts.try_to_string(env)?)?;
        let export = plaat2fa_shared::export_twofauth(
            accounts
                .iter()
                .map(|account| (account.id.as_str(), &account.account)),
            datetime.try_to_string(env)?,
        );
        new_string(env, serde_json::to_string_pretty(&export)?)
    })
}

/// Implements `static native String exportOtpauth(String accounts)`, the accounts are a JSON
/// array of accounts
#[unsafe(no_mangle)]
pub extern "system" fn Java_nl_plaatsoft_plaat2fa_Native_exportOtpauth<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    accounts: JString<'local>,
) -> jstring {
    with_env(env, |env| {
        let accounts = serde_json::from_str::<Vec<otp::Account>>(&accounts.try_to_string(env)?)?;
        new_string(env, plaat2fa_shared::export_otpauth(&accounts))
    })
}

// MARK: QR codes
/// Decode the first QR code in a greyscale image with rows of `row_stride` bytes
fn decode_qr(
    luma: &[u8],
    width: usize,
    height: usize,
    row_stride: usize,
) -> Result<Option<String>> {
    if width == 0
        || height == 0
        || row_stride < width
        || luma.len() < (height - 1) * row_stride + width
    {
        bail!("Invalid image size");
    }
    let mut image =
        rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| luma[y * row_stride + x]);
    Ok(image
        .detect_grids()
        .into_iter()
        .find_map(|grid| grid.decode().ok().map(|(_, content)| content)))
}

/// Implements `static native @Nullable String decodeQr(byte[] luma, int width, int height, int rowStride)`,
/// null when the image has no QR code
#[unsafe(no_mangle)]
pub extern "system" fn Java_nl_plaatsoft_plaat2fa_Native_decodeQr<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    luma: JByteArray<'local>,
    width: jint,
    height: jint,
    row_stride: jint,
) -> jstring {
    with_env(env, |env| {
        let mut bytes = vec![0i8; luma.len(env)?];
        luma.get_region(env, 0, &mut bytes)?;
        let bytes = bytes.into_iter().map(|byte| byte as u8).collect::<Vec<_>>();
        match decode_qr(
            &bytes,
            usize::try_from(width).context("Invalid width")?,
            usize::try_from(height).context("Invalid height")?,
            usize::try_from(row_stride).context("Invalid row stride")?,
        )? {
            Some(content) => new_string(env, content),
            None => Ok(std::ptr::null_mut()),
        }
    })
}

// MARK: Tests
#[cfg(test)]
mod test {
    use super::*;

    // The QR code of otpauth://totp/A?secret=JBSWY3DPEHPK3PXP
    const QR_MODULES: [&str; 29] = [
        "#######..#..#..##..#..#######",
        "#.....#.#..###.#.##.#.#.....#",
        "#.###.#.#####.#####.#.#.###.#",
        "#.###.#..###.##....#..#.###.#",
        "#.###.#.#....#..##....#.###.#",
        "#.....#.##.#.###..###.#.....#",
        "#######.#.#.#.#.#.#.#.#######",
        "........##..#..#####.........",
        "##.#..##..#...#..#..#.###.##.",
        ".##..#....##..###...#.#..#.##",
        "..#########..##..###.#.#..##.",
        "#.#.##..#....###....##.##.##.",
        ".#.####.#...#..##...###..#..#",
        ".#........###.##.#.##....#...",
        "..#####...#.#.....#.#.####.##",
        ".###...##...##.###.###.....#.",
        "#.###.#..###.##....##..#...#.",
        ".#.###..#.....###.#..###..#.#",
        "#.#####......#..###..#.#..###",
        "..#..#..##.#.#.#####....##...",
        "#.#.###.#####.#..#..#####.##.",
        "........#.####.####.#...#####",
        "#######.#######..#..#.#.####.",
        "#.....#....###.##.#.#...####.",
        "#.###.#..#.#..#.#...######...",
        "#.###.#.##.#.###..###.###.##.",
        "#.###.#..#.#.##..####.###.#.#",
        "#.....#.#.##.....##.##..##.#.",
        "#######.##..##..######.#.#.#.",
    ];

    // Render the QR code with a quiet zone in a greyscale image with padding at the end of rows
    fn render_qr(scale: usize) -> (Vec<u8>, usize, usize) {
        let size = (QR_MODULES.len() + 8) * scale;
        let row_stride = size + 16;
        let mut luma = vec![255; row_stride * size];
        for (y, row) in QR_MODULES.iter().enumerate() {
            for (x, module) in row.bytes().enumerate() {
                if module == b'#' {
                    for dy in 0..scale {
                        let start = ((y + 4) * scale + dy) * row_stride + (x + 4) * scale;
                        luma[start..start + scale].fill(0);
                    }
                }
            }
        }
        (luma, size, row_stride)
    }

    #[test]
    fn test_decode_qr() {
        let (luma, size, row_stride) = render_qr(4);
        assert_eq!(
            decode_qr(&luma, size, size, row_stride).unwrap().as_deref(),
            Some("otpauth://totp/A?secret=JBSWY3DPEHPK3PXP")
        );
        assert_eq!(decode_qr(&vec![255; 64 * 64], 64, 64, 64).unwrap(), None);
        assert!(decode_qr(&luma, size, size + 1, row_stride).is_err());
        assert!(decode_qr(&luma, size, size, size - 1).is_err());
    }
}
