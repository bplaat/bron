/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fmt::{self, Display, Formatter};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::str::FromStr;
use std::time::Duration;

// MARK: LogEntry
pub(crate) struct LogEntry {
    pub path: String,
    pub mtime: Duration,
    pub hash: Option<[u8; 20]>,
}

impl FromStr for LogEntry {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // The path is first and can have spaces
        let error = || "Invalid log entry format".to_string();
        let (rest, last) = s.rsplit_once(' ').ok_or_else(error)?;
        let (rest, hash) = if last.len() == 40 {
            let mut hash = [0u8; 20];
            for (i, byte) in hash.iter_mut().enumerate() {
                *byte = last
                    .get(i * 2..i * 2 + 2)
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                    .ok_or_else(error)?;
            }
            (rest, Some(hash))
        } else {
            (s, None)
        };
        let (rest, nanos) = rest.rsplit_once(' ').ok_or_else(error)?;
        let (path, secs) = rest.rsplit_once(' ').ok_or_else(error)?;

        Ok(LogEntry {
            path: path.to_string(),
            mtime: Duration::new(
                secs.parse().map_err(|_| error())?,
                nanos.parse().map_err(|_| error())?,
            ),
            hash,
        })
    }
}

impl Display for LogEntry {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} {}",
            self.path,
            self.mtime.as_secs(),
            self.mtime.subsec_nanos()
        )?;
        if let Some(hash) = &self.hash {
            write!(f, " ")?;
            for byte in hash {
                write!(f, "{byte:02x}")?;
            }
        }
        Ok(())
    }
}

// MARK: Log
pub(crate) struct Log {
    file: File,
    entries: Vec<LogEntry>,
}

impl Log {
    pub(crate) fn new(path: &str) -> Self {
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)
            .unwrap_or_else(|_| panic!("Can't open file: {path}"));

        let mut contents = String::new();
        file.read_to_string(&mut contents)
            .unwrap_or_else(|_| panic!("Can't read file: {path}"));

        let entries = match contents
            .lines()
            .map(|line| line.parse::<LogEntry>())
            .collect::<Result<Vec<_>, _>>()
        {
            Ok(entries) => entries,
            Err(_) => {
                // Truncate the file if corrupt and return empty log
                file.set_len(0)
                    .unwrap_or_else(|_| panic!("Can't truncate file: {path}"));
                Vec::new()
            }
        };
        Log { file, entries }
    }

    pub(crate) fn get(&self, path: &str) -> Option<&LogEntry> {
        self.entries.iter().rev().find(|entry| entry.path == path)
    }

    pub(crate) fn add(&mut self, entry: LogEntry) {
        writeln!(self.file, "{entry}").unwrap_or_else(|_| panic!("Can't write to file"));
        self.entries.push(entry);
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_entries_it_writes() {
        for hash in [None, Some([7; 20])] {
            let line = LogEntry {
                path: "task:target/my file.o".to_string(),
                mtime: Duration::new(12, 34),
                hash,
            }
            .to_string();
            let entry = line.parse::<LogEntry>().unwrap();
            assert_eq!(entry.path, "task:target/my file.o");
            assert_eq!(entry.mtime, Duration::new(12, 34));
            assert_eq!(entry.hash, hash);
        }
        assert!("target/file 12".parse::<LogEntry>().is_err());
    }
}
