/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#[cfg(feature = "mysql-native-password")]
use sha1::Sha1;
use sha2::Sha256;

use super::protocol::*;
use super::utils::*;
use super::{MysqlOptions, Stream};

pub(super) struct Handshake {
    pub(super) capabilities: Capabilities,
    pub(super) scramble: Vec<u8>,
    pub(super) auth_plugin: String,
}

impl Handshake {
    pub(super) fn parse(packet: &[u8]) -> Result<Self, String> {
        let mut reader = Reader::new(packet);
        if reader.u8().map_err(|error| error.to_string())? != 10 {
            return Err("unsupported MySQL handshake protocol".to_string());
        }
        reader.nul_bytes().map_err(|error| error.to_string())?;
        reader.u32().map_err(|error| error.to_string())?;
        let mut scramble = reader.bytes(8).map_err(|error| error.to_string())?.to_vec();
        reader.skip(1).map_err(|error| error.to_string())?;
        let low = reader.u16().map_err(|error| error.to_string())? as u32;
        if reader.remaining() == 0 {
            return Err("incomplete MySQL protocol 10 handshake".to_string());
        }
        reader.skip(1).map_err(|error| error.to_string())?;
        reader.skip(2).map_err(|error| error.to_string())?;
        let high = reader.u16().map_err(|error| error.to_string())? as u32;
        let capabilities = Capabilities::from_bits_retain(low | high << 16);
        let auth_len = reader.u8().map_err(|error| error.to_string())? as usize;
        reader.skip(10).map_err(|error| error.to_string())?;
        let second_len = auth_len.saturating_sub(8).max(13).min(reader.remaining());
        let second = reader
            .bytes(second_len)
            .map_err(|error| error.to_string())?;
        scramble.extend(second.iter().copied().take_while(|byte| *byte != 0));
        scramble.truncate(20);
        let auth_plugin =
            if capabilities.contains(Capabilities::PLUGIN_AUTH) && reader.remaining() > 0 {
                String::from_utf8_lossy(reader.nul_bytes().map_err(|error| error.to_string())?)
                    .into_owned()
            } else {
                "mysql_native_password".to_string()
            };
        let auth_plugin = if auth_plugin.is_empty() {
            "mysql_native_password".to_string()
        } else {
            auth_plugin
        };
        Ok(Self {
            capabilities,
            scramble,
            auth_plugin,
        })
    }
}

pub(super) fn finish_authentication(
    stream: &mut dyn Stream,
    sequence: &mut u8,
    options: &MysqlOptions,
    secure: bool,
    initial_plugin: &str,
) -> Result<(), String> {
    let mut current_plugin = initial_plugin.to_string();
    loop {
        let packet = read_packet(stream, sequence).map_err(|error| error.to_string())?;
        match packet.first().copied() {
            Some(0x00) => return Ok(()),
            Some(0xff) => return Err(server_error_text(&packet)),
            Some(0xfe) => {
                let mut reader = Reader::new(&packet[1..]);
                let plugin =
                    String::from_utf8_lossy(reader.nul_bytes().map_err(|error| error.to_string())?)
                        .into_owned();
                let mut scramble = reader.remaining_bytes().to_vec();
                while scramble.last() == Some(&0) {
                    scramble.pop();
                }
                if !plugin.is_empty() {
                    current_plugin = plugin;
                }
                let auth = auth_response(&current_plugin, &options.password, &scramble)?;
                write_packet(stream, sequence, &auth).map_err(|error| error.to_string())?;
            }
            Some(0x01) if packet.get(1) == Some(&0x03) => {
                let packet = read_packet(stream, sequence).map_err(|error| error.to_string())?;
                if packet.first() == Some(&0x00) {
                    return Ok(());
                }
                return Err(server_error_text(&packet));
            }
            Some(0x01) if packet.get(1) == Some(&0x04) => {
                if current_plugin != "caching_sha2_password" {
                    return Err(format!(
                        "unexpected additional authentication data for '{current_plugin}'"
                    ));
                }
                if !secure && !options.password.is_empty() {
                    return Err(
                        "MySQL requested full password authentication over an insecure TCP connection; enable verified TLS or use a Unix socket"
                            .to_string(),
                    );
                }
                let mut password = options.password.as_bytes().to_vec();
                password.push(0);
                write_packet(stream, sequence, &password).map_err(|error| error.to_string())?;
            }
            _ => return Err("unexpected MySQL authentication packet".to_string()),
        }
    }
}

pub(super) fn ssl_request(capabilities: Capabilities) -> Vec<u8> {
    let mut packet = Vec::with_capacity(32);
    packet.extend_from_slice(&capabilities.bits().to_le_bytes());
    packet.extend_from_slice(&(MAX_PACKET_PAYLOAD as u32).to_le_bytes());
    packet.push(45);
    packet.extend_from_slice(&[0; 23]);
    packet
}

pub(super) fn handshake_response(
    capabilities: Capabilities,
    options: &MysqlOptions,
    plugin: &str,
    auth: &[u8],
) -> Vec<u8> {
    let mut packet = ssl_request(capabilities);
    packet.extend_from_slice(options.user.as_bytes());
    packet.push(0);
    if capabilities.contains(Capabilities::PLUGIN_AUTH_LENENC_CLIENT_DATA) {
        put_lenenc_int(&mut packet, auth.len() as u64);
        packet.extend_from_slice(auth);
    } else if capabilities.contains(Capabilities::SECURE_CONNECTION) {
        packet.push(auth.len() as u8);
        packet.extend_from_slice(auth);
    } else {
        packet.extend_from_slice(auth);
        packet.push(0);
    }
    if capabilities.contains(Capabilities::CONNECT_WITH_DB) {
        packet.extend_from_slice(options.database.as_deref().unwrap_or_default().as_bytes());
        packet.push(0);
    }
    if capabilities.contains(Capabilities::PLUGIN_AUTH) {
        packet.extend_from_slice(plugin.as_bytes());
        packet.push(0);
    }
    packet
}

pub(super) fn auth_response(plugin: &str, password: &str, nonce: &[u8]) -> Result<Vec<u8>, String> {
    match plugin {
        "caching_sha2_password" => Ok(caching_sha2_scramble(password, nonce)),
        "mysql_native_password" => mysql_native_auth_response(password, nonce),
        "auth_socket" | "unix_socket" => Ok(Vec::new()),
        _ => Err(format!(
            "unsupported MySQL authentication plugin '{plugin}'"
        )),
    }
}

#[cfg(feature = "mysql-native-password")]
pub(super) fn mysql_native_auth_response(password: &str, nonce: &[u8]) -> Result<Vec<u8>, String> {
    Ok(mysql_native_scramble(password, nonce))
}

#[cfg(not(feature = "mysql-native-password"))]
pub(super) fn mysql_native_auth_response(
    _password: &str,
    _nonce: &[u8],
) -> Result<Vec<u8>, String> {
    Err(
        "MySQL authentication plugin 'mysql_native_password' requires the \
         'mysql-native-password' feature"
            .to_string(),
    )
}

#[cfg(feature = "mysql-native-password")]
pub(super) fn mysql_native_scramble(password: &str, nonce: &[u8]) -> Vec<u8> {
    if password.is_empty() {
        return Vec::new();
    }
    let stage_one = Sha1::digest(password.as_bytes());
    let stage_two = Sha1::digest(stage_one);
    let mut input = Vec::with_capacity(nonce.len() + stage_two.len());
    input.extend_from_slice(nonce);
    input.extend_from_slice(&stage_two);
    let stage_three = Sha1::digest(input);
    stage_one
        .iter()
        .zip(stage_three)
        .map(|(left, right)| left ^ right)
        .collect()
}

pub(super) fn caching_sha2_scramble(password: &str, nonce: &[u8]) -> Vec<u8> {
    if password.is_empty() {
        return Vec::new();
    }
    let stage_one = Sha256::digest(password.as_bytes());
    let stage_two = Sha256::digest(stage_one);
    let mut input = Vec::with_capacity(stage_two.len() + nonce.len());
    input.extend_from_slice(&stage_two);
    input.extend_from_slice(nonce);
    let stage_three = Sha256::digest(input);
    stage_one
        .iter()
        .zip(stage_three)
        .map(|(left, right)| left ^ right)
        .collect()
}
