/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::io::{self, Read, Write};

use super::*;

struct TestStream {
    input: io::Cursor<Vec<u8>>,
    output: Vec<u8>,
}

impl Read for TestStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.input.read(buffer)
    }
}

impl Write for TestStream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.output.extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn ok_packet(status: ServerStatus) -> Vec<u8> {
    let payload = [
        0x00,
        0x00,
        0x00,
        status.bits() as u8,
        (status.bits() >> 8) as u8,
        0x00,
        0x00,
    ];
    let mut packet = vec![payload.len() as u8, 0, 0, 1];
    packet.extend_from_slice(&payload);
    packet
}

#[test]
fn client_tracks_transaction_status() {
    let mut input = ok_packet(ServerStatus::IN_TRANS);
    input.extend(ok_packet(ServerStatus::empty()));
    let mut client = Client {
        stream: Box::new(TestStream {
            input: io::Cursor::new(input),
            output: Vec::new(),
        }),
        affected_rows: 0,
        last_insert_id: 0,
        capabilities: Capabilities::PROTOCOL_41,
        in_transaction: false,
    };
    client.execute_script("START TRANSACTION").unwrap();
    assert!(client.in_transaction);
    client.execute_script("COMMIT").unwrap();
    assert!(!client.in_transaction);
}

#[test]
fn buffered_rows_keep_values_until_reset() {
    use crate::ColumnType;
    use crate::connection::InnerConnection;
    use crate::statement::PreparedStatement;

    let mut connection = InnerConnection::Mysql(Client {
        stream: Box::new(TestStream {
            input: io::Cursor::new(ok_packet(ServerStatus::empty())),
            output: Vec::new(),
        }),
        affected_rows: 0,
        last_insert_id: 0,
        capabilities: Capabilities::PROTOCOL_41,
        in_transaction: false,
    });
    let mut statement = Prepared {
        id: 1,
        query: String::new(),
        parameter_names: Vec::new(),
        params: Vec::new(),
        columns: Vec::new(),
        rows: vec![
            vec![Value::Text("first".to_string())],
            vec![Value::Blob(vec![1, 2, 3])],
        ],
        row_index: 0,
        current_row: None,
        executed: true,
    };
    assert_eq!(statement.step(&mut connection).unwrap(), Some(()));
    assert_eq!(statement.column_type(0), ColumnType::Text);
    assert_eq!(statement.column_value(0), Value::Text("first".to_string()));
    assert_eq!(statement.column_value(0), Value::Text("first".to_string()));
    assert_eq!(statement.step(&mut connection).unwrap(), Some(()));
    assert_eq!(statement.column_type(0), ColumnType::Blob);
    assert_eq!(statement.column_value(0), Value::Blob(vec![1, 2, 3]));
    assert_eq!(statement.step(&mut connection).unwrap(), None);
    assert_eq!(statement.step(&mut connection).unwrap(), None);
    statement.reset(&mut connection).unwrap();
    assert!(statement.current_row.is_none());
    assert!(statement.rows.is_empty());
    assert_eq!(statement.row_index, 0);
}

#[test]
fn transport_errors_mark_connections_as_broken() {
    assert!(statement_io(io::Error::from(io::ErrorKind::BrokenPipe)).connection_broken);
    assert!(protocol_error("invalid packet").connection_broken);
    assert!(!server_error(&[0xff, 1, 0]).connection_broken);
}

#[test]
fn named_parameters_ignore_literals_and_comments() {
    let (query, names) = rewrite_named_parameters(
        "SELECT :one, ':two', 'it\\'s :still_text', `:three`, ? -- :four\n/* :five */ WHERE x = :six",
    )
    .unwrap();
    assert_eq!(
        query,
        "SELECT ?, ':two', 'it\\'s :still_text', `:three`, ? -- :four\n/* :five */ WHERE x = ?"
    );
    assert_eq!(
        names,
        vec![Some(":one".to_string()), None, Some(":six".to_string())]
    );

    let (query, names) = rewrite_named_parameters("SELECT 'cafe', 'café', :naam").unwrap();
    assert_eq!(query, "SELECT 'cafe', 'café', ?");
    assert_eq!(names, vec![Some(":naam".to_string())]);
}

#[test]
fn length_encoded_integers_roundtrip() {
    for value in [0, 250, 251, 65_535, 65_536, 0xff_ffff, u32::MAX as u64] {
        let mut bytes = Vec::new();
        put_lenenc_int(&mut bytes, value);
        assert_eq!(Reader::new(&bytes).lenenc_int().unwrap(), value);
    }
}

#[test]
fn caching_sha2_scramble_matches_known_vector() {
    assert_eq!(
        caching_sha2_scramble("secret", b"12345678901234567890"),
        [
            0x51, 0xec, 0xd6, 0xde, 0xdb, 0xd3, 0x4d, 0x54, 0x45, 0xc0, 0xa1, 0x90, 0xd4, 0xf5,
            0x1a, 0xcf, 0x0d, 0x23, 0xb9, 0x4d, 0xb6, 0x6c, 0x91, 0xf3, 0xf7, 0x89, 0xfa, 0xa9,
            0x19, 0x37, 0x51, 0xcd,
        ]
    );
    assert!(caching_sha2_scramble("", b"nonce").is_empty());
}

#[cfg(feature = "mysql-native-password")]
#[test]
fn mysql_native_scramble_matches_known_vector() {
    assert_eq!(
        mysql_native_scramble("secret", b"12345678901234567890"),
        [
            0x0f, 0x8b, 0x90, 0x33, 0xe0, 0x89, 0x7c, 0x0a, 0x83, 0x38, 0xeb, 0xe3, 0xde, 0xa9,
            0x01, 0x0d, 0xda, 0x47, 0xab, 0x56,
        ]
    );
    assert!(mysql_native_scramble("", b"nonce").is_empty());
}

#[cfg(not(feature = "mysql-native-password"))]
#[test]
fn mysql_native_password_reports_disabled_feature() {
    assert_eq!(
        auth_response("mysql_native_password", "secret", b"nonce").unwrap_err(),
        "MySQL authentication plugin 'mysql_native_password' requires the \
         'mysql-native-password' feature"
    );
}

#[test]
fn legacy_eof_packet_preserves_server_status() {
    let packet = [0xfe, 0x02, 0x00, 0x08, 0x80];
    let parsed = parse_result_terminator(&packet, false).unwrap();
    assert_eq!(parsed.affected_rows, 0);
    assert_eq!(parsed.last_insert_id, 0);
    assert!(parsed.status.contains(ServerStatus::MORE_RESULTS_EXISTS));
    assert_eq!(parsed.status.bits(), 0x8008);
}

#[test]
fn ok_packet_requires_protocol_41_status_and_warnings() {
    let packet = [0x00, 0x01, 0x02, 0x08, 0x80, 0x03, 0x00];
    let parsed = parse_ok(&packet).unwrap();
    assert_eq!(parsed.affected_rows, 1);
    assert_eq!(parsed.last_insert_id, 2);
    assert!(parsed.status.contains(ServerStatus::MORE_RESULTS_EXISTS));
    assert_eq!(parsed.status.bits(), 0x8008);
    assert!(parse_ok(&packet[..5]).is_err());
}

#[test]
fn date_and_json_binary_values_keep_their_logical_types() {
    let mut date = Reader::new(&[4, 0xe8, 0x07, 8, 30]);
    assert_eq!(decode_date(&mut date).unwrap(), "2024-08-30");
    let mut zero_date = Reader::new(&[0]);
    assert_eq!(decode_date(&mut zero_date).unwrap(), "0000-00-00");

    let column = Column {
        name: "document".to_string(),
        table: None,
        origin_name: None,
        type_code: 245,
        flags: ColumnFlags::empty(),
        decimals: 0,
        charset: BINARY_CHARSET,
    };
    let row = [0x00, 0x00, 0x07, b'{', b'"', b'a', b'"', b':', b'1', b'}'];
    assert_eq!(
        decode_binary_row(&row, &[column]).unwrap(),
        vec![Value::Text("{\"a\":1}".to_string())]
    );
}

#[test]
fn string_protocol_types_use_the_column_charset() {
    let text_column = Column {
        name: "body".to_string(),
        table: None,
        origin_name: None,
        type_code: 252,
        flags: ColumnFlags::empty(),
        decimals: 0,
        charset: 45,
    };
    let blob_column = Column {
        charset: BINARY_CHARSET,
        ..text_column.clone()
    };
    let row = [0, 0, 3, b'f', b'o', b'o'];

    assert_eq!(text_column.declared_type(), "TEXT");
    assert_eq!(blob_column.declared_type(), "BLOB");
    assert_eq!(
        decode_binary_row(&row, &[text_column]).unwrap(),
        vec![Value::Text("foo".to_string())]
    );
    assert_eq!(
        decode_binary_row(&row, &[blob_column]).unwrap(),
        vec![Value::Blob(b"foo".to_vec())]
    );

    assert_eq!(mysql_type_name(253, 45), "VARCHAR");
    assert_eq!(mysql_type_name(253, BINARY_CHARSET), "VARBINARY");
}

#[test]
fn socket_authentication_sends_an_empty_response() {
    assert!(
        auth_response("auth_socket", "ignored", b"nonce")
            .unwrap()
            .is_empty()
    );
    assert!(
        auth_response("unix_socket", "ignored", b"nonce")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn packet_codec_checks_sequence_numbers() {
    let mut wire = io::Cursor::new(Vec::new());
    let mut sequence = 0;
    write_packet(&mut wire, &mut sequence, b"hello").unwrap();
    assert_eq!(sequence, 1);
    wire.set_position(0);
    sequence = 0;
    assert_eq!(read_packet(&mut wire, &mut sequence).unwrap(), b"hello");

    let mut invalid = io::Cursor::new(vec![0, 0, 0, 3]);
    sequence = 0;
    assert_eq!(
        read_packet(&mut invalid, &mut sequence).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn binary_row_decodes_signed_unsigned_and_null() {
    let columns = vec![
        Column {
            name: "signed".to_string(),
            table: None,
            origin_name: None,
            type_code: 3,
            flags: ColumnFlags::empty(),
            decimals: 0,
            charset: 63,
        },
        Column {
            name: "unsigned".to_string(),
            table: None,
            origin_name: None,
            type_code: 8,
            flags: ColumnFlags::UNSIGNED,
            decimals: 0,
            charset: 63,
        },
        Column {
            name: "empty".to_string(),
            table: None,
            origin_name: None,
            type_code: 253,
            flags: ColumnFlags::empty(),
            decimals: 0,
            charset: 45,
        },
    ];
    let mut packet = vec![0, 1 << 4];
    packet.extend_from_slice(&(-5_i32).to_le_bytes());
    packet.extend_from_slice(&(i64::MAX as u64).to_le_bytes());
    let row = decode_binary_row(&packet, &columns).unwrap();
    assert!(matches!(row[0], Value::Integer(-5)));
    assert!(matches!(row[1], Value::Integer(i64::MAX)));
    assert!(matches!(row[2], Value::Null));
}

#[test]
fn binary_row_rejects_unsigned_integers() {
    let column = Column {
        name: "unsigned".to_string(),
        table: None,
        origin_name: None,
        type_code: 8,
        flags: ColumnFlags::UNSIGNED,
        decimals: 0,
        charset: 63,
    };
    let mut packet = vec![0, 0];
    packet.extend_from_slice(&u64::MAX.to_le_bytes());
    assert_eq!(
        decode_binary_row(&packet, &[column])
            .unwrap_err()
            .to_string(),
        "Statement error: MySQL protocol error: unsigned MySQL integer exceeds the supported signed 64-bit range"
    );
}

#[test]
fn float_columns_widen_without_binary_noise() {
    let column = Column {
        name: "ratio".to_string(),
        table: None,
        origin_name: None,
        type_code: 4,
        flags: ColumnFlags::empty(),
        decimals: 31,
        charset: 63,
    };
    let mut packet = vec![0, 0];
    packet.extend_from_slice(&1.1_f32.to_le_bytes());
    assert_eq!(
        decode_binary_row(&packet, &[column]).unwrap(),
        vec![Value::Float(1.1)]
    );
}

#[test]
fn date_times_follow_the_column_precision() {
    let micros = [11, 0xe8, 0x07, 8, 30, 1, 2, 3, 0x40, 0xe2, 0x01, 0x00]; // .123456
    assert_eq!(
        decode_date_time(&mut Reader::new(&micros), 3).unwrap(),
        "2024-08-30 01:02:03.123"
    );
    assert_eq!(
        decode_date_time(&mut Reader::new(&micros), 31).unwrap(),
        "2024-08-30 01:02:03.123456"
    );
    let whole = [7, 0xe8, 0x07, 8, 30, 1, 2, 3];
    assert_eq!(
        decode_date_time(&mut Reader::new(&whole), 6).unwrap(),
        "2024-08-30 01:02:03.000000"
    );
    assert_eq!(
        decode_date_time(&mut Reader::new(&whole), 0).unwrap(),
        "2024-08-30 01:02:03"
    );
    // The server sends only the date of a datetime at midnight
    let midnight = [4, 0xe8, 0x07, 8, 30];
    assert_eq!(
        decode_date_time(&mut Reader::new(&midnight), 0).unwrap(),
        "2024-08-30 00:00:00"
    );
    let time = [12, 0, 0, 0, 0, 0, 1, 2, 3, 0x40, 0xe2, 0x01, 0x00];
    assert_eq!(
        decode_time(&mut Reader::new(&time), 2).unwrap(),
        "01:02:03.12"
    );
}
