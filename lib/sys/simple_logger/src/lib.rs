/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A minimal replacement for the [simple_logger](https://crates.io/crates/simple_logger) crate
//!
//! Android discards stdout, so debug builds log to logcat there and release builds stay silent.

use std::env;
#[cfg(not(target_os = "android"))]
use std::io::{self, IsTerminal};

#[cfg(not(target_os = "android"))]
use jiff::Timestamp;
#[cfg(not(target_os = "android"))]
use log::Level;
use log::{LevelFilter, Metadata, Record};

// MARK: SimpleLogger
/// Simple logger that logs to stdout, or to logcat in Android debug builds
pub struct SimpleLogger {
    max_level: LevelFilter,
    #[cfg(not(target_os = "android"))]
    use_colors: bool,
}

impl Default for SimpleLogger {
    fn default() -> Self {
        Self::new_with_level(
            env::var("RUST_LOG")
                .ok()
                .and_then(|level| level.parse().ok())
                .unwrap_or(LevelFilter::Info),
        )
    }
}

impl SimpleLogger {
    /// Create a new logger with the level of the `RUST_LOG` environment variable, like `debug`,
    /// info by default
    pub fn new() -> Self {
        SimpleLogger::default()
    }

    /// Create a new logger with the given log level
    #[cfg_attr(
        target_os = "android",
        allow(
            clippy::missing_const_for_fn,
            reason = "only const without the terminal check of the other platforms"
        )
    )]
    pub fn new_with_level(level: LevelFilter) -> Self {
        Self {
            max_level: level,
            #[cfg(not(target_os = "android"))]
            use_colors: io::stdout().is_terminal()
                && env::var_os("NO_COLOR").is_none()
                && env::var_os("CI").is_none(),
        }
    }

    /// Set global logger to this logger
    pub fn init(self) -> Result<(), log::SetLoggerError> {
        #[cfg(windows)]
        if self.use_colors {
            _ = enable_ansi_support::enable_ansi_support();
        }

        log::set_max_level(self.max_level);
        log::set_boxed_logger(Box::new(self))
    }
}

impl log::Log for SimpleLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= self.max_level
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            cfg_select! {
                target_os = "android" => {
                    #[cfg(debug_assertions)]
                    logcat::write(record);
                }
                _ => self.print(record),
            }
        }
    }

    fn flush(&self) {}
}

#[cfg(not(target_os = "android"))]
impl SimpleLogger {
    fn print(&self, record: &Record) {
        let level = if self.use_colors {
            match record.level() {
                Level::Error => "\x1b[31mE\x1b[0m", // Red
                Level::Warn => "\x1b[33mW\x1b[0m",  // Yellow
                Level::Info => "\x1b[32mI\x1b[0m",  // Green
                Level::Debug => "\x1b[34mD\x1b[0m", // Blue
                Level::Trace => "\x1b[35mT\x1b[0m", // Magenta
            }
        } else {
            match record.level() {
                Level::Error => "E",
                Level::Warn => "W",
                Level::Info => "I",
                Level::Debug => "D",
                Level::Trace => "T",
            }
        };

        println!(
            "{} {} {}: {}",
            Timestamp::now(),
            level,
            record.target(),
            record.args()
        );
    }
}

// MARK: Logcat
#[cfg(all(target_os = "android", debug_assertions))]
#[allow(unsafe_code)]
mod logcat {
    use std::ffi::{CString, c_char, c_int};
    use std::sync::OnceLock;

    use log::{Level, Record};

    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }

    fn c_string(text: String) -> CString {
        CString::new(text.replace('\0', "")).unwrap_or_default()
    }

    /// Write a record to logcat with its level as priority, tagged with the binary name like
    /// the bwindow panic hook.
    pub(super) fn write(record: &Record) {
        static TAG: OnceLock<CString> = OnceLock::new();
        let tag = TAG.get_or_init(|| c_string(std::env::args().next().unwrap_or_default()));
        let priority = match record.level() {
            Level::Error => 6,
            Level::Warn => 5,
            Level::Info => 4,
            Level::Debug => 3,
            Level::Trace => 2,
        };
        let message = c_string(format!("{}: {}", record.target(), record.args()));
        // SAFETY: tag and message are NUL-terminated strings that outlive the call.
        unsafe { __android_log_write(priority, tag.as_ptr(), message.as_ptr()) };
    }
}

// MARK: Utils

/// Initialize the global logger with the level of `RUST_LOG`, info by default
pub fn init() -> Result<(), log::SetLoggerError> {
    SimpleLogger::new().init()
}

/// Initialize the global logger with the given log level
pub fn init_with_level(level: LevelFilter) -> Result<(), log::SetLoggerError> {
    SimpleLogger::new_with_level(level).init()
}
