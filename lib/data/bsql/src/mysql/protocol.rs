/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fmt::Write as _;
use std::io::{self, Read, Write};

use super::Column;
use super::utils::*;
use crate::{StatementError, Value};

bitflags::bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct Capabilities: u32 {
        const LONG_PASSWORD = 0x0000_0001;
        const LONG_FLAG = 0x0000_0004;
        const CONNECT_WITH_DB = 0x0000_0008;
        const PROTOCOL_41 = 0x0000_0200;
        const SSL = 0x0000_0800;
        const TRANSACTIONS = 0x0000_2000;
        const SECURE_CONNECTION = 0x0000_8000;
        const MULTI_STATEMENTS = 0x0001_0000;
        const MULTI_RESULTS = 0x0002_0000;
        const PS_MULTI_RESULTS = 0x0004_0000;
        const PLUGIN_AUTH = 0x0008_0000;
        const PLUGIN_AUTH_LENENC_CLIENT_DATA = 0x0020_0000;
        const DEPRECATE_EOF = 0x0100_0000;
        // Servers may send flags that this client does not interpret.
        const _ = !0;
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct ServerStatus: u16 {
        const MORE_RESULTS_EXISTS = 0x0008;
        const IN_TRANS = 0x0001;
        // Servers may send flags that this client does not interpret.
        const _ = !0;
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct ColumnFlags: u16 {
        const UNSIGNED = 0x0020;
        // Servers may send flags that this client does not interpret.
        const _ = !0;
    }
}

pub(super) const BINARY_CHARSET: u16 = 63;
pub(super) const MAX_PACKET_PAYLOAD: usize = 0x00ff_ffff;

pub(super) const COM_QUERY: u8 = 0x03;
pub(super) const COM_PING: u8 = 0x0e;
pub(super) const COM_STMT_PREPARE: u8 = 0x16;
pub(super) const COM_STMT_EXECUTE: u8 = 0x17;
pub(super) const COM_STMT_CLOSE: u8 = 0x19;
pub(super) const COM_STMT_RESET: u8 = 0x1a;

pub(super) const fn parameter_type(value: &Value) -> u8 {
    match value {
        Value::Null => 6,
        Value::Integer(_) => 8,
        Value::Float(_) => 5,
        Value::Text(_) => 253,
        Value::Blob(_) => 252,
    }
}

pub(super) fn encode_parameter(output: &mut Vec<u8>, value: &Value) -> Result<(), StatementError> {
    match value {
        Value::Null => {}
        Value::Integer(value) => output.extend_from_slice(&value.to_le_bytes()),
        Value::Float(value) => output.extend_from_slice(&value.to_le_bytes()),
        Value::Text(value) => put_lenenc_bytes(output, value.as_bytes()),
        Value::Blob(value) => put_lenenc_bytes(output, value),
    }
    Ok(())
}

pub(super) fn parse_column(packet: &[u8]) -> Result<Column, StatementError> {
    if packet.first() == Some(&0xff) {
        return Err(server_error(packet));
    }
    let mut reader = Reader::new(packet);
    reader.lenenc_bytes()?;
    reader.lenenc_bytes()?;
    let table = nonempty_lossy(reader.lenenc_bytes()?);
    reader.lenenc_bytes()?;
    let name = String::from_utf8_lossy(reader.lenenc_bytes()?).into_owned();
    let origin_name = nonempty_lossy(reader.lenenc_bytes()?);
    let fixed_len = usize::try_from(reader.lenenc_int()?)
        .map_err(|_| protocol_error("MySQL column definition is too large"))?;
    if fixed_len < 12 {
        return Err(protocol_error("invalid MySQL column definition"));
    }
    let charset = reader.u16()?;
    reader.u32()?;
    let type_code = reader.u8()?;
    let flags = ColumnFlags::from_bits_retain(reader.u16()?);
    let decimals = reader.u8()?;
    reader.skip(fixed_len - 10)?;
    Ok(Column {
        name,
        table,
        origin_name,
        type_code,
        flags,
        decimals,
        charset,
    })
}

pub(super) fn decode_binary_row(
    packet: &[u8],
    columns: &[Column],
) -> Result<Vec<Value>, StatementError> {
    let mut reader = Reader::new(packet);
    if reader.u8()? != 0 {
        return Err(protocol_error("invalid binary result row header"));
    }
    let null_bitmap = reader.bytes((columns.len() + 2).div_ceil(8))?;
    let mut values = Vec::with_capacity(columns.len());
    for (index, column) in columns.iter().enumerate() {
        if null_bitmap[(index + 2) / 8] & (1 << ((index + 2) % 8)) != 0 {
            values.push(Value::Null);
            continue;
        }
        values.push(decode_binary_value(&mut reader, column)?);
    }
    if reader.remaining() != 0 {
        return Err(protocol_error("binary result row has trailing bytes"));
    }
    Ok(values)
}

pub(super) fn decode_binary_value(
    reader: &mut Reader<'_>,
    column: &Column,
) -> Result<Value, StatementError> {
    let unsigned = column.flags.contains(ColumnFlags::UNSIGNED);
    match column.type_code {
        1 => integer_value(reader.u8()? as u64, unsigned, 8),
        2 | 13 => integer_value(reader.u16()? as u64, unsigned, 16),
        3 | 9 => integer_value(reader.u32()? as u64, unsigned, 32),
        8 => integer_value(reader.u64()?, unsigned, 64),
        // Widen through the shortest decimal form, so FLOAT 1.1 reads as 1.1, not 1.100000023841858
        4 => Ok(Value::Float(
            reader.f32()?.to_string().parse().expect("valid float"),
        )),
        5 => Ok(Value::Float(reader.f64()?)),
        0 | 246 => Ok(Value::Text(
            String::from_utf8(reader.lenenc_bytes()?.to_vec())
                .map_err(|_| protocol_error("MySQL returned a non-UTF-8 decimal value"))?,
        )),
        245 => Ok(Value::Text(
            String::from_utf8(reader.lenenc_bytes()?.to_vec())
                .map_err(|_| protocol_error("MySQL returned non-UTF-8 JSON"))?,
        )),
        15 | 247..=254 => {
            let bytes = reader.lenenc_bytes()?;
            if column.charset == BINARY_CHARSET {
                Ok(Value::Blob(bytes.to_vec()))
            } else {
                Ok(Value::Text(String::from_utf8(bytes.to_vec()).map_err(
                    |_| protocol_error("MySQL returned non-UTF-8 text for a text column"),
                )?))
            }
        }
        16 | 255 => Ok(Value::Blob(reader.lenenc_bytes()?.to_vec())),
        10 => Ok(Value::Text(decode_date(reader)?)),
        7 | 12 | 17 | 18 => Ok(Value::Text(decode_date_time(reader, column.decimals)?)),
        11 | 19 => Ok(Value::Text(decode_time(reader, column.decimals)?)),
        6 => Ok(Value::Null),
        code => Err(protocol_error(format!(
            "unsupported MySQL binary column type {code}"
        ))),
    }
}

pub(super) fn integer_value(raw: u64, unsigned: bool, bits: u32) -> Result<Value, StatementError> {
    if unsigned {
        return i64::try_from(raw).map(Value::Integer).map_err(|_| {
            protocol_error("unsigned MySQL integer exceeds the supported signed 64-bit range")
        });
    }
    let signed = match bits {
        8 => (raw as u8 as i8) as i64,
        16 => (raw as u16 as i16) as i64,
        32 => (raw as u32 as i32) as i64,
        64 => raw as i64,
        _ => return Err(protocol_error("invalid MySQL integer width")),
    };
    Ok(Value::Integer(signed))
}

pub(super) fn decode_date_time(
    reader: &mut Reader<'_>,
    decimals: u8,
) -> Result<String, StatementError> {
    let length = reader.u8()? as usize;
    if length == 0 {
        let mut value = "0000-00-00 00:00:00".to_string();
        write_fraction(&mut value, None, decimals);
        return Ok(value);
    }
    if !matches!(length, 4 | 7 | 11) {
        return Err(protocol_error("invalid MySQL date/time length"));
    }
    let year = reader.u16()?;
    let month = reader.u8()?;
    let day = reader.u8()?;
    // The server leaves out zero parts, like the time of midnight
    let (hour, minute, second) = if length >= 7 {
        (reader.u8()?, reader.u8()?, reader.u8()?)
    } else {
        (0, 0, 0)
    };
    let microseconds = if length == 11 {
        Some(reader.u32()?)
    } else {
        None
    };
    let mut value = format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}");
    write_fraction(&mut value, microseconds, decimals);
    Ok(value)
}

pub(super) fn decode_date(reader: &mut Reader<'_>) -> Result<String, StatementError> {
    let length = reader.u8()?;
    if length == 0 {
        return Ok("0000-00-00".to_string());
    }
    if length != 4 {
        return Err(protocol_error("invalid MySQL date length"));
    }
    let year = reader.u16()?;
    let month = reader.u8()?;
    let day = reader.u8()?;
    Ok(format!("{year:04}-{month:02}-{day:02}"))
}

pub(super) fn decode_time(reader: &mut Reader<'_>, decimals: u8) -> Result<String, StatementError> {
    let length = reader.u8()? as usize;
    if length == 0 {
        let mut value = "00:00:00".to_string();
        write_fraction(&mut value, None, decimals);
        return Ok(value);
    }
    if !matches!(length, 8 | 12) {
        return Err(protocol_error("invalid MySQL time length"));
    }
    let negative = reader.u8()? != 0;
    let days = reader.u32()?;
    let hours = days as u64 * 24 + reader.u8()? as u64;
    let minute = reader.u8()?;
    let second = reader.u8()?;
    let mut value = format!(
        "{}{hours:02}:{minute:02}:{second:02}",
        if negative { "-" } else { "" }
    );
    let microseconds = if length == 12 {
        Some(reader.u32()?)
    } else {
        None
    };
    write_fraction(&mut value, microseconds, decimals);
    Ok(value)
}

/// Appends fractional seconds like the server's text format: exactly `decimals` digits for
/// columns like DATETIME(3), or all six when the precision is unknown and there are any
fn write_fraction(value: &mut String, microseconds: Option<u32>, decimals: u8) {
    let digits = match decimals {
        1..=6 => decimals as usize,
        0 => return,
        _ if microseconds.is_some() => 6,
        _ => return,
    };
    let fraction = format!("{:06}", microseconds.unwrap_or(0));
    write!(value, ".{}", &fraction[..digits]).expect("writing to a string cannot fail");
}

pub(super) const fn mysql_type_name(code: u8, charset: u16) -> &'static str {
    match code {
        0 | 246 => "DECIMAL",
        1 => "TINYINT",
        2 => "SMALLINT",
        3 => "INT",
        4 => "FLOAT",
        5 => "DOUBLE",
        6 => "NULL",
        7 | 17 => "TIMESTAMP",
        8 => "BIGINT",
        9 => "MEDIUMINT",
        10 => "DATE",
        11 | 19 => "TIME",
        12 | 18 => "DATETIME",
        13 => "YEAR",
        15 | 253 => binary_or_text_type(charset, "VARBINARY", "VARCHAR"),
        16 => "BIT",
        245 => "JSON",
        247 => "ENUM",
        248 => "SET",
        249 => binary_or_text_type(charset, "TINYBLOB", "TINYTEXT"),
        250 => binary_or_text_type(charset, "MEDIUMBLOB", "MEDIUMTEXT"),
        251 => binary_or_text_type(charset, "LONGBLOB", "LONGTEXT"),
        252 => binary_or_text_type(charset, "BLOB", "TEXT"),
        254 => binary_or_text_type(charset, "BINARY", "CHAR"),
        255 => "GEOMETRY",
        _ => "UNKNOWN",
    }
}

pub(super) const fn binary_or_text_type(
    charset: u16,
    binary_type: &'static str,
    text_type: &'static str,
) -> &'static str {
    if charset == BINARY_CHARSET {
        binary_type
    } else {
        text_type
    }
}

pub(super) struct OkPacket {
    pub(super) affected_rows: u64,
    pub(super) last_insert_id: u64,
    pub(super) status: ServerStatus,
}

pub(super) fn parse_ok(packet: &[u8]) -> Result<OkPacket, StatementError> {
    if packet.first() == Some(&0xff) {
        return Err(server_error(packet));
    }
    let mut reader = Reader::new(packet);
    let header = reader.u8()?;
    if !matches!(header, 0x00 | 0xfe) {
        return Err(protocol_error("expected MySQL OK packet"));
    }
    let affected_rows = reader.lenenc_int()?;
    let last_insert_id = reader.lenenc_int()?;
    let status = ServerStatus::from_bits_retain(reader.u16()?);
    let _warnings = reader.u16()?;
    Ok(OkPacket {
        affected_rows,
        last_insert_id,
        status,
    })
}

pub(super) fn is_result_terminator(packet: &[u8]) -> bool {
    packet.first() == Some(&0xfe) && packet.len() < MAX_PACKET_PAYLOAD
}

pub(super) fn parse_result_terminator(
    packet: &[u8],
    deprecates_eof: bool,
) -> Result<OkPacket, StatementError> {
    if deprecates_eof {
        return parse_ok(packet);
    }

    let mut reader = Reader::new(packet);
    if reader.u8()? != 0xfe {
        return Err(protocol_error("expected MySQL EOF packet"));
    }
    let _warnings = reader.u16()?;
    let status = ServerStatus::from_bits_retain(reader.u16()?);
    if reader.remaining() != 0 {
        return Err(protocol_error("invalid MySQL EOF packet"));
    }
    Ok(OkPacket {
        affected_rows: 0,
        last_insert_id: 0,
        status,
    })
}

pub(super) fn server_error(packet: &[u8]) -> StatementError {
    StatementError::new(server_error_text(packet))
}

pub(super) fn server_error_text(packet: &[u8]) -> String {
    let mut reader = Reader::new(packet);
    if reader.u8().ok() != Some(0xff) {
        return "unexpected MySQL server packet".to_string();
    }
    let code = reader.u16().unwrap_or_default();
    let state = if reader.remaining_bytes().first() == Some(&b'#') {
        _ = reader.u8();
        String::from_utf8_lossy(reader.bytes(5).unwrap_or_default()).into_owned()
    } else {
        "HY000".to_string()
    };
    let message = String::from_utf8_lossy(reader.remaining_bytes());
    format!("MySQL error {code} ({state}): {message}")
}

pub(super) fn write_packet(
    stream: &mut dyn Write,
    sequence: &mut u8,
    payload: &[u8],
) -> io::Result<()> {
    let mut rest = payload;
    loop {
        let length = rest.len().min(MAX_PACKET_PAYLOAD);
        let header = [
            length as u8,
            (length >> 8) as u8,
            (length >> 16) as u8,
            *sequence,
        ];
        stream.write_all(&header)?;
        stream.write_all(&rest[..length])?;
        *sequence = sequence.wrapping_add(1);
        rest = &rest[length..];
        if length < MAX_PACKET_PAYLOAD {
            stream.flush()?;
            return Ok(());
        }
    }
}

pub(super) fn read_packet(stream: &mut dyn Read, sequence: &mut u8) -> io::Result<Vec<u8>> {
    let mut payload = Vec::new();
    loop {
        let mut header = [0_u8; 4];
        stream.read_exact(&mut header)?;
        let length = header[0] as usize | (header[1] as usize) << 8 | (header[2] as usize) << 16;
        if header[3] != *sequence {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "unexpected MySQL packet sequence {}, expected {}",
                    header[3], *sequence
                ),
            ));
        }
        *sequence = sequence.wrapping_add(1);
        let start = payload.len();
        payload.resize(start + length, 0);
        stream.read_exact(&mut payload[start..])?;
        if length < MAX_PACKET_PAYLOAD {
            return Ok(payload);
        }
    }
}

pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    pub(super) const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    pub(super) const fn remaining(&self) -> usize {
        self.bytes.len() - self.position
    }

    pub(super) fn remaining_bytes(&self) -> &'a [u8] {
        &self.bytes[self.position..]
    }

    pub(super) fn skip(&mut self, length: usize) -> Result<(), StatementError> {
        self.bytes(length).map(|_| ())
    }

    pub(super) fn bytes(&mut self, length: usize) -> Result<&'a [u8], StatementError> {
        let end = self
            .position
            .checked_add(length)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| protocol_error("truncated MySQL packet"))?;
        let bytes = &self.bytes[self.position..end];
        self.position = end;
        Ok(bytes)
    }

    pub(super) fn u8(&mut self) -> Result<u8, StatementError> {
        Ok(self.bytes(1)?[0])
    }

    pub(super) fn u16(&mut self) -> Result<u16, StatementError> {
        Ok(u16::from_le_bytes(
            self.bytes(2)?.try_into().expect("length checked"),
        ))
    }

    pub(super) fn u32(&mut self) -> Result<u32, StatementError> {
        Ok(u32::from_le_bytes(
            self.bytes(4)?.try_into().expect("length checked"),
        ))
    }

    pub(super) fn u64(&mut self) -> Result<u64, StatementError> {
        Ok(u64::from_le_bytes(
            self.bytes(8)?.try_into().expect("length checked"),
        ))
    }

    pub(super) fn f32(&mut self) -> Result<f32, StatementError> {
        Ok(f32::from_le_bytes(
            self.bytes(4)?.try_into().expect("length checked"),
        ))
    }

    pub(super) fn f64(&mut self) -> Result<f64, StatementError> {
        Ok(f64::from_le_bytes(
            self.bytes(8)?.try_into().expect("length checked"),
        ))
    }

    pub(super) fn nul_bytes(&mut self) -> Result<&'a [u8], StatementError> {
        let length = self
            .remaining_bytes()
            .iter()
            .position(|byte| *byte == 0)
            .ok_or_else(|| protocol_error("missing NUL terminator in MySQL packet"))?;
        let value = self.bytes(length)?;
        self.skip(1)?;
        Ok(value)
    }

    pub(super) fn lenenc_int(&mut self) -> Result<u64, StatementError> {
        match self.u8()? {
            value @ 0..=0xfa => Ok(value as u64),
            0xfc => Ok(self.u16()? as u64),
            0xfd => {
                let bytes = self.bytes(3)?;
                Ok(bytes[0] as u64 | (bytes[1] as u64) << 8 | (bytes[2] as u64) << 16)
            }
            0xfe => self.u64(),
            _ => Err(protocol_error("invalid length-encoded MySQL integer")),
        }
    }

    pub(super) fn lenenc_bytes(&mut self) -> Result<&'a [u8], StatementError> {
        let length = usize::try_from(self.lenenc_int()?)
            .map_err(|_| protocol_error("length-encoded MySQL value is too large"))?;
        self.bytes(length)
    }
}
