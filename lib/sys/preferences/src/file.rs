/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::{fs, io};

use crate::Value;

// Serialize read-modify-write operations across all handles in this process.
static LOCK: Mutex<()> = Mutex::new(());

/// Keys mapped to their encoded INI value text, sorted so the file is stable.
type Entries = BTreeMap<String, String>;

pub(super) struct Store {
    path: PathBuf,
}

impl Store {
    #[cfg(not(any(target_os = "wii", target_os = "wiiu")))]
    pub(super) fn new(id: &str) -> io::Result<Self> {
        let dirs = directories::ProjectDirs::from_path(PathBuf::from(id))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "config directory not found"))?;
        Ok(Self {
            path: dirs.config_dir().join("preferences.ini"),
        })
    }

    /// The consoles keep the file on the SD card, in `/data/<app>` like the Homebrew Channel apps.
    #[cfg(any(target_os = "wii", target_os = "wiiu"))]
    pub(super) fn new(id: &str) -> io::Result<Self> {
        let app = id.rsplit('.').next().unwrap_or(id).to_lowercase();
        Ok(Self {
            path: PathBuf::from(format!("/data/{app}/preferences.ini")),
        })
    }

    fn read(&self) -> io::Result<Entries> {
        match fs::read(&self.path) {
            // Damaged lines are skipped, so the next write drops them instead of every call failing
            Ok(bytes) => Ok(parse(&String::from_utf8_lossy(&bytes))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Entries::new()),
            Err(error) => Err(error),
        }
    }

    pub(super) fn get(&self, key: &str) -> io::Result<Option<Value>> {
        let _lock = LOCK
            .lock()
            .map_err(|_| io::Error::other("preferences lock poisoned"))?;
        self.read()?.get(key).map(|value| decode(value)).transpose()
    }

    pub(super) fn set(&self, key: &str, value: Value) -> io::Result<()> {
        let value = match value {
            Value::Bool(value) => value.to_string(),
            Value::Integer(value) => value.to_string(),
            Value::Float(value) => {
                if !value.is_finite() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "float must be finite",
                    ));
                }
                // Debug always keeps a `.0` or exponent, so floats never read back as integers
                format!("{value:?}")
            }
            Value::String(value) => quote(&value),
        };
        self.update(|entries| {
            entries.insert(key.to_owned(), value);
        })
    }

    pub(super) fn remove(&self, key: &str) -> io::Result<()> {
        self.update(|entries| {
            entries.remove(key);
        })
    }

    fn update(&self, change: impl FnOnce(&mut Entries)) -> io::Result<()> {
        let _lock = LOCK
            .lock()
            .map_err(|_| io::Error::other("preferences lock poisoned"))?;
        let mut entries = self.read()?;
        change(&mut entries);
        let mut text = String::new();
        for (key, value) in &entries {
            let key = if is_bare(key) {
                key.clone()
            } else {
                quote(key)
            };
            _ = writeln!(text, "{key} = {value}");
        }
        fs::create_dir_all(self.path.parent().expect("preferences file has a parent"))?;
        fs::write(&self.path, text)
    }
}

// MARK: INI format
/// Parses `key = value` lines, skipping blank lines, `;` or `#` comments, sections and damaged lines.
fn parse(text: &str) -> Entries {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let (key, rest) = if line.starts_with('"') {
                unquote(line)?
            } else {
                let (key, _) = line.split_once('=')?;
                (key.trim().to_owned(), &line[key.len()..])
            };
            let value = rest.trim_start().strip_prefix('=')?.trim();
            (!key.is_empty() && !key.starts_with([';', '#'])).then(|| (key, value.to_owned()))
        })
        .collect()
}

fn decode(value: &str) -> io::Result<Value> {
    if value.starts_with('"') {
        return match unquote(value) {
            Some((string, rest)) if rest.trim().is_empty() => Ok(Value::String(string)),
            _ => Err(invalid_data("unterminated string")),
        };
    }
    if let Ok(value) = value.parse() {
        return Ok(Value::Bool(value));
    }
    if let Ok(value) = value.parse() {
        return Ok(Value::Integer(value));
    }
    match value.parse::<f32>() {
        Ok(number) if number.is_finite() => Ok(Value::Float(number)),
        Ok(_) => Err(invalid_data("float out of range")),
        // Unquoted text is a string, so hand edits like `name = Bastiaan` work
        Err(_) => Ok(Value::String(value.to_owned())),
    }
}

/// Keys of plain ASCII word characters are written without quotes.
fn is_bare(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

fn quote(text: &str) -> String {
    let mut quoted = String::from('"');
    for char in text.chars() {
        match char {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            '\0' => quoted.push_str("\\0"),
            char if char.is_control() => _ = write!(quoted, "\\u{{{:x}}}", u32::from(char)),
            char => quoted.push(char),
        }
    }
    quoted.push('"');
    quoted
}

/// Reads the quoted string at the start of `text`, returning it and the text after the closing quote.
fn unquote(text: &str) -> Option<(String, &str)> {
    let mut chars = text.strip_prefix('"')?.char_indices();
    let mut string = String::new();
    while let Some((index, char)) = chars.next() {
        match char {
            '"' => return Some((string, &text[index + 2..])),
            '\\' => string.push(match chars.next()?.1 {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                '0' => '\0',
                'u' => {
                    let hex = chars.as_str().strip_prefix('{')?.split_once('}')?.0;
                    let char = char::from_u32(u32::from_str_radix(hex, 16).ok()?)?;
                    chars.nth(hex.len() + 1)?;
                    char
                }
                char => char,
            }),
            char => string.push(char),
        }
    }
    None
}

fn invalid_data(error: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    fn test_store() -> (Store, tempfile::TempDir) {
        let directory = tempfile::tempdir().expect("test directory");
        let store = Store {
            path: directory.path().join("preferences.ini"),
        };
        (store, directory)
    }

    #[test]
    fn round_trip_and_reopen() {
        let (test, _directory) = test_store();
        assert_eq!(test.get("missing").expect("get"), None);
        for value in [
            Value::Bool(true),
            Value::Integer(i64::MIN),
            Value::Integer(i64::MAX),
            Value::Float(1.0),
            Value::Float(-0.0),
            Value::Float(f32::MAX),
            Value::Float(f32::MIN_POSITIVE),
            Value::String("caf\u{e9}\0\u{1f980}".into()),
            Value::String(String::new()),
        ] {
            test.set("key", value.clone()).expect("set");
            let reopened = Store {
                path: test.path.clone(),
            };
            assert_eq!(reopened.get("key").expect("get"), Some(value));
        }
        test.remove("key").expect("remove");
        test.remove("missing").expect("remove missing");
        assert_eq!(test.get("key").expect("get"), None);
    }

    #[test]
    fn preserves_changes_from_other_handles() {
        let (test, _directory) = test_store();
        let other = Store {
            path: test.path.clone(),
        };
        test.set("first", Value::Bool(true)).expect("set");
        other.set("second", Value::Integer(42)).expect("set");
        assert_eq!(test.get("second").expect("get"), Some(Value::Integer(42)));
        assert_eq!(other.get("first").expect("get"), Some(Value::Bool(true)));
    }

    #[test]
    fn creates_nested_directories_and_replaces_existing_preferences() {
        let (test, _directory) = test_store();
        let store = Store {
            path: test
                .path
                .parent()
                .expect("parent")
                .join("app/config/preferences.ini"),
        };
        store.set("key", Value::Bool(true)).expect("first write");
        store.set("key", Value::Bool(false)).expect("replace");
        assert_eq!(store.get("key").expect("get"), Some(Value::Bool(false)));
        store.remove("key").expect("remove");
        assert_eq!(store.get("key").expect("removed key"), None);
        assert_eq!(
            fs::read_dir(store.path.parent().expect("parent"))
                .expect("entries")
                .count(),
            1
        );
    }

    #[test]
    fn corrupt_file_reads_as_empty_and_is_replaced() {
        let (test, _directory) = test_store();
        for bytes in [
            b"broken".as_slice(),
            b"",
            b"key",
            b"\"key = true",
            b"\xff\xfe",
        ] {
            fs::write(&test.path, bytes).expect("write");
            assert_eq!(test.get("key").expect("get"), None);
            test.set("key", Value::Bool(true)).expect("set");
            assert_eq!(test.get("key").expect("get"), Some(Value::Bool(true)));
        }
    }

    #[test]
    fn writes_readable_ini() {
        let (test, _directory) = test_store();
        test.set("volume", Value::Float(0.75)).expect("set");
        test.set("launches", Value::Integer(42)).expect("set");
        test.set("dark_mode", Value::Bool(true)).expect("set");
        test.set("username", Value::String("Bas \"B\"\n".into()))
            .expect("set");
        test.set("odd key=\0", Value::Float(1.0)).expect("set");
        assert_eq!(
            fs::read_to_string(&test.path).expect("read"),
            "dark_mode = true\nlaunches = 42\n\"odd key=\\0\" = 1.0\nusername = \"Bas \\\"B\\\"\\n\"\nvolume = 0.75\n"
        );
    }

    #[test]
    fn reads_hand_edited_ini() {
        let (test, _directory) = test_store();
        fs::write(
            &test.path,
            "; comment\n# comment\n[section]\n\n  name =  Bastiaan  \nquoted=\"a\\u{1f980}\\tb\"\nbig = 1e400\nbroken = \"open\nlast = 1\nlast = 2\n",
        )
        .expect("write");
        let get = |key| test.get(key);
        assert_eq!(
            get("name").expect("get"),
            Some(Value::String("Bastiaan".into()))
        );
        assert_eq!(
            get("quoted").expect("get"),
            Some(Value::String("a\u{1f980}\tb".into()))
        );
        assert!(get("big").is_err());
        assert!(get("broken").is_err());
        assert_eq!(get("last").expect("get"), Some(Value::Integer(2)));
        assert_eq!(get("[section]").expect("get"), None);
    }

    #[test]
    fn rejects_non_finite_floats() {
        let (test, _directory) = test_store();
        for number in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(test.set("key", Value::Float(number)).is_err());
        }
        assert!(!test.path.exists());
    }

    #[test]
    fn resolves_application_config_directory() {
        let id = "nl.bplaat.preferences-tests";
        let store = Store::new(id).expect("store");
        let dirs = directories::ProjectDirs::from_path(id.into()).expect("directories");
        assert_eq!(store.path, dirs.config_dir().join("preferences.ini"));
    }
}
