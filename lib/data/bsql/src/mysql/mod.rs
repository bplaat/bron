/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

pub use crate::mysql::connection::MysqlTransport;
pub(crate) use crate::mysql::connection::{Client, MysqlOptions, OpenedStream, Socket, Stream};
pub(crate) use crate::mysql::statement::{Column, Prepared};
use crate::mysql::utils::*;
use crate::{StatementError, Value};

mod auth;
mod connection;
mod protocol;
mod statement;
mod utils;

use self::auth::*;
use self::protocol::*;
use self::statement::rewrite_named_parameters;

impl Client {
    pub(crate) fn connect(options: &MysqlOptions) -> Result<Self, String> {
        let (mut stream, socket, tls_host, secure) = open_stream(options)?;
        // The timeout only guards connecting, queries may run longer
        socket
            .set_timeout(Some(options.timeout))
            .map_err(|error| error.to_string())?;
        let mut sequence = 0;
        let handshake_packet =
            read_packet(&mut *stream, &mut sequence).map_err(|error| error.to_string())?;
        let handshake = Handshake::parse(&handshake_packet)?;

        let base_capabilities = Capabilities::LONG_PASSWORD
            | Capabilities::LONG_FLAG
            | Capabilities::PROTOCOL_41
            | Capabilities::TRANSACTIONS
            | Capabilities::SECURE_CONNECTION
            | Capabilities::MULTI_STATEMENTS
            | Capabilities::MULTI_RESULTS
            | Capabilities::PS_MULTI_RESULTS
            | Capabilities::PLUGIN_AUTH
            | Capabilities::PLUGIN_AUTH_LENENC_CLIENT_DATA
            | Capabilities::DEPRECATE_EOF;
        let wants_tls = cfg!(feature = "mysql-tls") && tls_host.is_some() && options.tls;
        if wants_tls && !handshake.capabilities.contains(Capabilities::SSL) {
            return Err("MySQL server does not support TLS".to_string());
        }
        let mut capabilities = base_capabilities;
        if options.database.is_some() {
            capabilities |= Capabilities::CONNECT_WITH_DB;
        }
        if wants_tls {
            capabilities |= Capabilities::SSL;
        }
        capabilities &= handshake.capabilities;

        #[cfg(feature = "mysql-tls")]
        if let Some(host) = tls_host
            && wants_tls
        {
            let request = ssl_request(capabilities);
            write_packet(&mut *stream, &mut sequence, &request)
                .map_err(|error| error.to_string())?;
            stream = Box::new(
                tls_connect(&host, stream)
                    .map_err(|error| format!("MySQL TLS handshake failed: {error}"))?,
            );
        }

        let plugin = handshake.auth_plugin.as_str();
        let auth = auth_response(plugin, &options.password, &handshake.scramble)?;
        let response = handshake_response(capabilities, options, plugin, &auth);
        write_packet(&mut *stream, &mut sequence, &response).map_err(|error| error.to_string())?;
        finish_authentication(
            &mut *stream,
            &mut sequence,
            options,
            secure || wants_tls,
            plugin,
        )?;
        socket
            .set_timeout(None)
            .map_err(|error| error.to_string())?;

        Ok(Self {
            stream,
            affected_rows: 0,
            last_insert_id: 0,
            capabilities,
            in_transaction: false,
        })
    }

    pub(crate) fn execute_script(&mut self, sql: &str) -> Result<(), StatementError> {
        let mut payload = Vec::with_capacity(sql.len() + 1);
        payload.push(COM_QUERY);
        payload.extend_from_slice(sql.as_bytes());
        let mut sequence = 0;
        write_packet(&mut *self.stream, &mut sequence, &payload).map_err(statement_io)?;
        loop {
            let status = self.drain_query_response(&mut sequence)?;
            self.in_transaction = status.contains(ServerStatus::IN_TRANS);
            if !status.contains(ServerStatus::MORE_RESULTS_EXISTS) {
                return Ok(());
            }
        }
    }

    fn drain_query_response(&mut self, sequence: &mut u8) -> Result<ServerStatus, StatementError> {
        let packet = read_packet(&mut *self.stream, sequence).map_err(statement_io)?;
        if packet.first() == Some(&0xff) {
            return Err(server_error(&packet));
        }
        if packet.first() == Some(&0xfb) {
            return Err(StatementError::broken_connection(
                "MySQL LOCAL INFILE requests are not supported",
            ));
        }
        if matches!(packet.first(), Some(0x00 | 0xfe)) {
            let ok = parse_ok(&packet)?;
            self.affected_rows = ok.affected_rows;
            self.last_insert_id = ok.last_insert_id;
            return Ok(ok.status);
        }
        let mut reader = Reader::new(&packet);
        let column_count = usize::try_from(reader.lenenc_int()?)
            .map_err(|_| protocol_error("MySQL column count is too large"))?;
        for _ in 0..column_count {
            let packet = read_packet(&mut *self.stream, sequence).map_err(statement_io)?;
            if packet.first() == Some(&0xff) {
                return Err(server_error(&packet));
            }
        }
        if column_count > 0 && !self.deprecates_eof() {
            let packet = read_packet(&mut *self.stream, sequence).map_err(statement_io)?;
            parse_result_terminator(&packet, false)?;
        }
        loop {
            let packet = read_packet(&mut *self.stream, sequence).map_err(statement_io)?;
            if packet.first() == Some(&0xff) {
                return Err(server_error(&packet));
            }
            if is_result_terminator(&packet) {
                let ok = parse_result_terminator(&packet, self.deprecates_eof())?;
                return Ok(ok.status);
            }
        }
    }

    pub(crate) fn prepare(&mut self, query: &str) -> Result<Prepared, StatementError> {
        let (rewritten, parameter_names) = rewrite_named_parameters(query)?;
        let mut payload = Vec::with_capacity(rewritten.len() + 1);
        payload.push(COM_STMT_PREPARE);
        payload.extend_from_slice(rewritten.as_bytes());
        let mut sequence = 0;
        write_packet(&mut *self.stream, &mut sequence, &payload).map_err(statement_io)?;
        let packet = read_packet(&mut *self.stream, &mut sequence).map_err(statement_io)?;
        if packet.first() == Some(&0xff) {
            return Err(server_error(&packet));
        }
        let mut reader = Reader::new(&packet);
        if reader.u8()? != 0 {
            return Err(protocol_error("invalid COM_STMT_PREPARE response"));
        }
        let id = reader.u32()?;
        let column_count = reader.u16()? as usize;
        let parameter_count = reader.u16()? as usize;
        reader.skip(1)?;
        let _warnings = reader.u16()?;

        for _ in 0..parameter_count {
            let packet = read_packet(&mut *self.stream, &mut sequence).map_err(statement_io)?;
            parse_column(&packet)?;
        }
        if parameter_count > 0 && !self.deprecates_eof() {
            let packet = read_packet(&mut *self.stream, &mut sequence).map_err(statement_io)?;
            parse_result_terminator(&packet, false)?;
        }
        let mut columns = Vec::with_capacity(column_count);
        for _ in 0..column_count {
            let packet = read_packet(&mut *self.stream, &mut sequence).map_err(statement_io)?;
            columns.push(parse_column(&packet)?);
        }
        if column_count > 0 && !self.deprecates_eof() {
            let packet = read_packet(&mut *self.stream, &mut sequence).map_err(statement_io)?;
            parse_result_terminator(&packet, false)?;
        }
        if parameter_names.len() != parameter_count {
            return Err(protocol_error("prepared parameter count mismatch"));
        }
        Ok(Prepared {
            id,
            query: query.to_string(),
            parameter_names,
            params: (0..parameter_count).map(|_| None).collect(),
            columns,
            rows: Vec::new(),
            row_index: 0,
            current_row: None,
            executed: false,
        })
    }

    pub(crate) fn execute_prepared(
        &mut self,
        statement: &mut Prepared,
    ) -> Result<(), StatementError> {
        if let Some(index) = statement.params.iter().position(Option::is_none) {
            return Err(StatementError::new(format!(
                "parameter {index} is not bound in statement '{}'",
                statement.query
            )));
        }
        let mut payload = Vec::new();
        payload.push(COM_STMT_EXECUTE);
        payload.extend_from_slice(&statement.id.to_le_bytes());
        payload.push(0);
        payload.extend_from_slice(&1_u32.to_le_bytes());
        if !statement.params.is_empty() {
            let mut null_bitmap = vec![0_u8; statement.params.len().div_ceil(8)];
            for (index, value) in statement.params.iter().enumerate() {
                if matches!(value, Some(Value::Null)) {
                    null_bitmap[index / 8] |= 1 << (index % 8);
                }
            }
            payload.extend_from_slice(&null_bitmap);
            payload.push(1);
            for value in &statement.params {
                payload.push(parameter_type(value.as_ref().expect("checked above")));
                payload.push(0);
            }
            for value in &statement.params {
                encode_parameter(&mut payload, value.as_ref().expect("checked above"))?;
            }
        }

        let mut sequence = 0;
        write_packet(&mut *self.stream, &mut sequence, &payload).map_err(statement_io)?;
        let first = read_packet(&mut *self.stream, &mut sequence).map_err(statement_io)?;
        if first.first() == Some(&0xff) {
            return Err(server_error(&first));
        }
        statement.rows.clear();
        statement.row_index = 0;
        statement.current_row = None;
        if matches!(first.first(), Some(0x00 | 0xfe)) {
            let ok = parse_ok(&first)?;
            self.affected_rows = ok.affected_rows;
            self.last_insert_id = ok.last_insert_id;
            let mut status = ok.status;
            while status.contains(ServerStatus::MORE_RESULTS_EXISTS) {
                status = self.drain_query_response(&mut sequence)?;
            }
            statement.columns.clear();
            statement.executed = true;
            self.in_transaction = status.contains(ServerStatus::IN_TRANS);
            return Ok(());
        }

        let mut reader = Reader::new(&first);
        let column_count = usize::try_from(reader.lenenc_int()?)
            .map_err(|_| protocol_error("MySQL column count is too large"))?;
        let mut columns = Vec::with_capacity(column_count);
        for _ in 0..column_count {
            let packet = read_packet(&mut *self.stream, &mut sequence).map_err(statement_io)?;
            columns.push(parse_column(&packet)?);
        }
        if column_count > 0 && !self.deprecates_eof() {
            let packet = read_packet(&mut *self.stream, &mut sequence).map_err(statement_io)?;
            parse_result_terminator(&packet, false)?;
        }
        let status = loop {
            let packet = read_packet(&mut *self.stream, &mut sequence).map_err(statement_io)?;
            if packet.first() == Some(&0xff) {
                return Err(server_error(&packet));
            }
            if is_result_terminator(&packet) {
                let ok = parse_result_terminator(&packet, self.deprecates_eof())?;
                self.affected_rows = ok.affected_rows;
                self.last_insert_id = ok.last_insert_id;
                break ok.status;
            }
            statement.rows.push(decode_binary_row(&packet, &columns)?);
        };
        let mut status = status;
        while status.contains(ServerStatus::MORE_RESULTS_EXISTS) {
            status = self.drain_query_response(&mut sequence)?;
        }
        self.in_transaction = status.contains(ServerStatus::IN_TRANS);
        statement.columns = columns;
        statement.executed = true;
        Ok(())
    }

    /// Checks that the server still has the connection open
    pub(crate) fn ping(&mut self) -> Result<(), StatementError> {
        let mut sequence = 0;
        write_packet(&mut *self.stream, &mut sequence, &[COM_PING]).map_err(statement_io)?;
        let packet = read_packet(&mut *self.stream, &mut sequence).map_err(statement_io)?;
        if packet.first() == Some(&0xff) {
            return Err(server_error(&packet));
        }
        parse_ok(&packet).map(|_| ())
    }

    pub(crate) fn reset(&mut self, statement: &mut Prepared) -> Result<(), StatementError> {
        let mut payload = Vec::with_capacity(5);
        payload.push(COM_STMT_RESET);
        payload.extend_from_slice(&statement.id.to_le_bytes());
        let mut sequence = 0;
        write_packet(&mut *self.stream, &mut sequence, &payload).map_err(statement_io)?;
        let packet = read_packet(&mut *self.stream, &mut sequence).map_err(statement_io)?;
        if packet.first() == Some(&0xff) {
            return Err(server_error(&packet));
        }
        parse_ok(&packet)?;
        statement.rows.clear();
        statement.row_index = 0;
        statement.current_row = None;
        statement.executed = false;
        Ok(())
    }

    pub(crate) fn close(&mut self, statement_id: u32) -> Result<(), StatementError> {
        let mut payload = Vec::with_capacity(5);
        payload.push(COM_STMT_CLOSE);
        payload.extend_from_slice(&statement_id.to_le_bytes());
        let mut sequence = 0;
        write_packet(&mut *self.stream, &mut sequence, &payload).map_err(statement_io)
    }

    const fn deprecates_eof(&self) -> bool {
        self.capabilities.contains(Capabilities::DEPRECATE_EOF)
    }
}

/// Perform a TLS handshake: rustls with Graviola crypto (TLS 1.3 preferred, hybrid post-quantum
/// key exchange) and the platform's certificate verifier.
#[cfg(feature = "mysql-tls")]
fn tls_connect(
    host: &str,
    mut stream: Box<dyn Stream>,
) -> Result<rustls::StreamOwned<rustls::ClientConnection, Box<dyn Stream>>, String> {
    use std::sync::{Arc, LazyLock};

    use rustls::pki_types::ServerName;
    use rustls::{ClientConfig, ClientConnection, StreamOwned};
    use rustls_platform_verifier::BuilderVerifierExt;

    static CONFIG: LazyLock<Result<Arc<ClientConfig>, String>> = LazyLock::new(|| {
        Ok(Arc::new(
            ClientConfig::builder_with_provider(Arc::new(rustls_graviola::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|error| error.to_string())?
                .with_platform_verifier()
                .map_err(|error| error.to_string())?
                .with_no_client_auth(),
        ))
    });

    let config = CONFIG.clone()?;
    let server_name = ServerName::try_from(host.to_string()).map_err(|error| error.to_string())?;
    let mut conn = ClientConnection::new(config, server_name).map_err(|error| error.to_string())?;
    while conn.is_handshaking() {
        conn.complete_io(&mut stream)
            .map_err(|error| error.to_string())?;
    }
    Ok(StreamOwned::new(conn, stream))
}

fn open_stream(options: &MysqlOptions) -> Result<OpenedStream, String> {
    match &options.transport {
        MysqlTransport::Tcp { host, port, tls: _ } => {
            let stream = connect_tcp(host, *port, options.timeout)?;
            let socket = Socket::Tcp(stream.try_clone().map_err(|error| error.to_string())?);
            Ok((Box::new(stream), socket, Some(host.clone()), false))
        }
        #[cfg(unix)]
        MysqlTransport::Unix { path } => {
            use std::os::unix::net::UnixStream;
            let stream = UnixStream::connect(path).map_err(|error| error.to_string())?;
            let socket = Socket::Unix(stream.try_clone().map_err(|error| error.to_string())?);
            Ok((Box::new(stream), socket, None, true))
        }
    }
}

/// Connects to the first resolved address that accepts, like both `::1` and `127.0.0.1` for
/// `localhost`
fn connect_tcp(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    let mut last_error = format!("could not resolve MySQL host '{host}'");
    for address in (host, port)
        .to_socket_addrs()
        .map_err(|error| error.to_string())?
    {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(stream) => return Ok(stream),
            Err(error) => last_error = error.to_string(),
        }
    }
    Err(last_error)
}

// MARK: Tests
#[cfg(test)]
mod tests;
