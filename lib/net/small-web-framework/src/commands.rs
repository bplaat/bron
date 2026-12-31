/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The command line of a web app, made with [`small_args`] from commands
//!
//! ```ignore
//! fn main() -> ExitCode {
//!     commands::cli("notes", env!("CARGO_PKG_VERSION"))
//!         .command(Command::new("serve", "Start the HTTP server").run(|_| serve()))
//!         .command(
//!             Command::new("import", "Import notes from a file")
//!                 .arg("path", "File with the notes")
//!                 .required_option("email", "email", "Email of the user to import the notes for")
//!                 .run(|args| import(args.value("path"), args.value("email"))),
//!         )
//!         .run()
//! }
//! ```

pub use small_args::Args;

pub use self::api::api;
#[cfg(feature = "auth")]
pub use self::api::send_as_admin;

mod api;

/// A command of the command line of a web app
pub type Command = small_args::Command<anyhow::Error>;

/// The command line of a web app
pub type Cli = small_args::Cli<anyhow::Error>;

/// The command line of a web app, which loads the `.env` file of the working directory and starts
/// the logger before a command. Quiet commands only log their warnings and errors, to stderr.
pub fn cli(name: &'static str, version: &'static str) -> Cli {
    Cli::new(name, version).before(|command| {
        _ = dotenvy::from_path(".env");
        _ = if command.is_quiet() {
            log::set_logger(&StderrLogger).map(|()| log::set_max_level(log::LevelFilter::Warn))
        } else {
            simple_logger::init()
        };
    })
}

/// Logs warnings and errors to stderr, which keeps them out of the output of quiet commands
struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("{}: {}", record.level(), record.args());
        }
    }

    fn flush(&self) {}
}
