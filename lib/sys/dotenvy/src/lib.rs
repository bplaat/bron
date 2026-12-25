/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A minimal replacement for the [dotenvy](https://crates.io/crates/dotenvy) crate, it only
//! loads the `.env` file of a given path and never searches parent directories

use std::path::Path;
use std::{env, fmt, fs, io};

/// An error while loading a `.env` file
#[derive(Debug)]
pub enum Error {
    /// The file can't be read
    Io(io::Error),
    /// A line isn't `KEY=value`, with its line number
    LineParse(String, usize),
}

impl Error {
    /// Whether the file doesn't exist
    pub fn not_found(&self) -> bool {
        matches!(self, Self::Io(error) if error.kind() == io::ErrorKind::NotFound)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::LineParse(line, number) => write!(f, "Can't parse line {number}: {line}"),
        }
    }
}

impl std::error::Error for Error {}

/// Loads the `.env` file at a path into the environment, variables that are already set keep
/// their value. Call it at the start of `main`, before other threads read the environment.
pub fn from_path(path: impl AsRef<Path>) -> Result<(), Error> {
    let source = fs::read_to_string(path).map_err(Error::Io)?;
    for (key, value) in parse(&source)? {
        if env::var_os(&key).is_none() {
            // SAFETY: called at the start of the program, before other threads use the environment
            #[allow(unsafe_code)]
            unsafe {
                env::set_var(key, value)
            };
        }
    }
    Ok(())
}

/// Parses the `KEY=value` lines of a `.env` file, with `#` comments, an optional `export` and
/// single or double quoted values
fn parse(source: &str) -> Result<Vec<(String, String)>, Error> {
    let mut variables = Vec::new();
    for (index, line) in source.lines().enumerate() {
        let error = || Error::LineParse(line.to_string(), index + 1);
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let (key, value) = line.split_once('=').ok_or_else(error)?;
        let key = key.trim();
        if key.is_empty()
            || !key
                .chars()
                .all(|char| char.is_ascii_alphanumeric() || matches!(char, '_' | '.'))
        {
            return Err(error());
        }
        let value = value.trim();
        let value = if let Some(rest) = value.strip_prefix('\'') {
            rest.strip_suffix('\'').ok_or_else(error)?.to_string()
        } else if let Some(rest) = value.strip_prefix('"') {
            unescape(rest.strip_suffix('"').ok_or_else(error)?)
        } else {
            // A comment after an unquoted value starts with whitespace
            let end = value.find(" #").unwrap_or(value.len());
            value[..end].trim_end().to_string()
        };
        variables.push((key.to_string(), value));
    }
    Ok(variables)
}

/// Replaces the escapes of a double quoted value
fn unescape(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(char) = chars.next() {
        if char != '\\' {
            output.push(char);
            continue;
        }
        match chars.next() {
            Some('n') => output.push('\n'),
            Some('r') => output.push('\r'),
            Some('t') => output.push('\t'),
            Some(other) => output.push(other),
            None => output.push('\\'),
        }
    }
    output
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_variables_comments_and_quotes() {
        let variables = parse(
            "# Settings\n\nAPP_NAME=BassieMusic\nexport PORT = 8080 # the port\nEMPTY=\n\
             SINGLE='a \"b\" #c'\nDOUBLE=\"line\\none \\\"two\\\"\"\n",
        )
        .unwrap();
        let variables: Vec<_> = (variables.iter())
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        assert_eq!(
            variables,
            [
                ("APP_NAME", "BassieMusic"),
                ("PORT", "8080"),
                ("EMPTY", ""),
                ("SINGLE", "a \"b\" #c"),
                ("DOUBLE", "line\none \"two\""),
            ]
        );
    }

    #[test]
    fn rejects_invalid_lines() {
        for (source, number) in [("A=1\nNO_EQUALS\n", 2), ("BAD KEY=1", 1), ("A=\"open", 1)] {
            assert!(
                matches!(parse(source), Err(Error::LineParse(_, line)) if line == number),
                "{source}"
            );
        }
    }

    #[test]
    fn a_missing_file_is_not_found() {
        let error = from_path("/nonexistent/.env").unwrap_err();
        assert!(error.not_found());
    }

    #[test]
    fn keeps_variables_that_are_already_set() {
        let dir = env::temp_dir().join(format!("dotenvy-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".env");
        fs::write(&path, "PATH=from-file\nDOTENVY_TEST_NEW=new\n").unwrap();
        from_path(&path).unwrap();
        assert_eq!(env::var("DOTENVY_TEST_NEW").unwrap(), "new");
        assert_ne!(env::var("PATH").unwrap(), "from-file");
        fs::remove_dir_all(dir).unwrap();
    }
}
