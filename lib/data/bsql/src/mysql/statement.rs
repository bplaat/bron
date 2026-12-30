/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use super::utils::protocol_error;
use crate::connection::InnerConnection;
use crate::statement::PreparedStatement;
use crate::{ColumnType, StatementError, Value};

#[derive(Debug, Clone)]
pub(crate) struct Column {
    pub(crate) name: String,
    pub(crate) table: Option<String>,
    pub(crate) origin_name: Option<String>,
    pub(crate) type_code: u8,
    pub(crate) flags: super::ColumnFlags,
    pub(crate) decimals: u8,
    pub(crate) charset: u16,
}

impl Column {
    pub(crate) fn declared_type(&self) -> String {
        super::mysql_type_name(self.type_code, self.charset).to_string()
    }
}

pub(crate) struct Prepared {
    pub(crate) id: u32,
    pub(crate) query: String,
    pub(crate) parameter_names: Vec<Option<String>>,
    pub(crate) params: Vec<Option<Value>>,
    pub(crate) columns: Vec<Column>,
    pub(crate) rows: Vec<Vec<Value>>,
    pub(crate) row_index: usize,
    pub(crate) current_row: Option<usize>,
    pub(crate) executed: bool,
}

impl PreparedStatement for Prepared {
    fn reset(&mut self, connection: &mut InnerConnection) -> Result<(), StatementError> {
        connection.mysql_mut()?.reset(self)
    }

    fn bind_value(&mut self, index: i32, value: Value) -> Result<(), StatementError> {
        let index = usize::try_from(index)
            .map_err(|_| StatementError::new(format!("parameter index {index} is out of range")))?;
        let slot = self.params.get_mut(index).ok_or_else(|| {
            StatementError::new(format!("parameter index {index} is out of range"))
        })?;
        *slot = Some(value);
        self.executed = false;
        Ok(())
    }

    fn bind_named_value(&mut self, name: &str, value: Value) -> Result<(), StatementError> {
        let mut found = false;
        for (index, parameter_name) in self.parameter_names.iter().enumerate() {
            if parameter_name.as_deref() == Some(name) {
                self.params[index] = Some(value.clone());
                found = true;
            }
        }
        if !found {
            return Err(StatementError::new(format!(
                "Parameter '{name}' not found in statement"
            )));
        }
        self.executed = false;
        Ok(())
    }

    fn step(&mut self, connection: &mut InnerConnection) -> Result<Option<()>, StatementError> {
        let client = connection.mysql_mut()?;
        if !self.executed {
            client.execute_prepared(self)?;
        }
        if self.row_index < self.rows.len() {
            self.current_row = Some(self.row_index);
            self.row_index += 1;
            Ok(Some(()))
        } else {
            self.current_row = None;
            Ok(None)
        }
    }

    fn column_count(&self) -> i32 {
        self.columns.len() as i32
    }
    fn column_name(&self, index: i32) -> String {
        self.columns[index as usize].name.clone()
    }
    fn column_type(&self, index: i32) -> ColumnType {
        column_type(&self.rows[self.current_row.expect("current row checked")][index as usize])
    }
    fn column_declared_type(&self, index: i32) -> Option<String> {
        Some(self.columns[index as usize].declared_type())
    }
    fn column_table_name(&self, index: i32) -> Option<String> {
        self.columns[index as usize].table.clone()
    }
    fn column_origin_name(&self, index: i32) -> Option<String> {
        self.columns[index as usize].origin_name.clone()
    }
    fn column_value(&self, index: i32) -> Value {
        self.rows[self.current_row.expect("current row checked")][index as usize].clone()
    }
    fn close(&mut self, connection: &mut InnerConnection) -> Result<(), StatementError> {
        connection.mysql_mut()?.close(self.id)
    }
}

pub(crate) const fn column_type(value: &Value) -> ColumnType {
    match value {
        Value::Null => ColumnType::Null,
        Value::Integer(_) => ColumnType::Integer,
        Value::Float(_) => ColumnType::Float,
        Value::Text(_) => ColumnType::Text,
        Value::Blob(_) => ColumnType::Blob,
    }
}

pub(super) fn rewrite_named_parameters(
    query: &str,
) -> Result<(String, Vec<Option<String>>), StatementError> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        Normal,
        Single,
        Double,
        Backtick,
        LineComment,
        BlockComment,
    }
    let bytes = query.as_bytes();
    let mut output = Vec::with_capacity(query.len());
    let mut names = Vec::new();
    let mut state = State::Normal;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        match state {
            State::Normal => {
                if byte == b'\'' {
                    state = State::Single;
                } else if byte == b'"' {
                    state = State::Double;
                } else if byte == b'`' {
                    state = State::Backtick;
                } else if byte == b'#'
                    || (byte == b'-'
                        && bytes.get(index + 1) == Some(&b'-')
                        && bytes.get(index + 2).is_none_or(u8::is_ascii_whitespace))
                {
                    state = State::LineComment;
                } else if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
                    state = State::BlockComment;
                } else if byte == b'?' {
                    names.push(None);
                } else if byte == b':'
                    && bytes
                        .get(index + 1)
                        .is_some_and(|next| next.is_ascii_alphabetic() || *next == b'_')
                {
                    let start = index;
                    index += 1;
                    while bytes
                        .get(index)
                        .is_some_and(|next| next.is_ascii_alphanumeric() || *next == b'_')
                    {
                        index += 1;
                    }
                    names.push(Some(query[start..index].to_string()));
                    output.push(b'?');
                    continue;
                }
            }
            State::Single if byte == b'\'' => {
                if bytes.get(index + 1) == Some(&b'\'') {
                    output.push(b'\'');
                    index += 1;
                } else {
                    state = State::Normal;
                }
            }
            State::Single | State::Double if byte == b'\\' => {
                output.push(b'\\');
                if let Some(next) = bytes.get(index + 1) {
                    output.push(*next);
                    index += 2;
                    continue;
                }
            }
            State::Double if byte == b'"' => {
                if bytes.get(index + 1) == Some(&b'"') {
                    output.push(b'"');
                    index += 1;
                } else {
                    state = State::Normal;
                }
            }
            State::Backtick if byte == b'`' => {
                if bytes.get(index + 1) == Some(&b'`') {
                    output.push(b'`');
                    index += 1;
                } else {
                    state = State::Normal;
                }
            }
            State::LineComment if byte == b'\n' => state = State::Normal,
            State::BlockComment if byte == b'*' && bytes.get(index + 1) == Some(&b'/') => {
                output.push(b'*');
                output.push(b'/');
                index += 2;
                state = State::Normal;
                continue;
            }
            _ => {}
        }
        output.push(byte);
        index += 1;
    }
    if state == State::BlockComment {
        return Err(protocol_error("unterminated SQL block comment"));
    }
    let output = String::from_utf8(output)
        .map_err(|_| protocol_error("rewritten SQL is not valid UTF-8"))?;
    Ok((output, names))
}
