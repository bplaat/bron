/*
 * Copyright (c) 2024-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env;
use std::process::{Command, Output, Stdio};
use std::time::Instant;

use anyhow::{Context, Result, bail};

use crate::Os;

// BRON_OFFLINE=1 builds only from .cache/ and the local Cargo and npm caches
pub(crate) fn offline() -> bool {
    env::var_os("BRON_OFFLINE").is_some_and(|value| value == "1")
}

// Keeps Cargo off the network too, also in the builds that tests and build scripts start
pub(crate) fn offline_env(command: &mut Command) -> &mut Command {
    if offline() {
        command.env("CARGO_NET_OFFLINE", "true");
    }
    command
}

pub(crate) fn run(command: &mut Command) -> Result<()> {
    let label = display_command(command);
    run_named(command, &label)
}

pub(crate) fn run_named(command: &mut Command, label: &str) -> Result<()> {
    println!("$ {label}");
    let start = Instant::now();
    let status = offline_env(command)
        .status()
        .with_context(|| format!("failed to start {label}"))?;
    println!("[{:.1}s] {label}", start.elapsed().as_secs_f64());
    if !status.success() {
        bail!("command failed with {status}: {label}");
    }
    Ok(())
}

pub(crate) fn capture(command: &mut Command) -> Result<Output> {
    let output = offline_env(command)
        .output()
        .with_context(|| format!("failed to start {}", display_command(command)))?;
    if !output.status.success() {
        bail!(
            "command failed with {}: {}\n{}",
            output.status,
            display_command(command),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(output)
}

// Whether a program can be started, for checks with tools that some platforms lack
pub(crate) fn program_exists(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

pub(crate) fn display_command(command: &Command) -> String {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|argument| argument.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn npm_program(os: Os) -> &'static str {
    if os == Os::Windows { "npm.cmd" } else { "npm" }
}

pub(crate) fn npx_program(os: Os) -> &'static str {
    if os == Os::Windows { "npx.cmd" } else { "npx" }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_names_depend_on_os() {
        assert_eq!(npm_program(Os::Linux), "npm");
        assert_eq!(npm_program(Os::Macos), "npm");
        assert_eq!(npm_program(Os::Windows), "npm.cmd");
        assert_eq!(npx_program(Os::Linux), "npx");
        assert_eq!(npx_program(Os::Windows), "npx.cmd");
    }

    #[test]
    fn display_command_joins_program_and_arguments() {
        let mut command = Command::new("cargo");
        command.args(["build", "--release"]);
        assert_eq!(display_command(&command), "cargo build --release");
    }

    #[test]
    fn program_exists_finds_only_startable_programs() {
        assert!(program_exists("cargo"));
        assert!(!program_exists("xtask-program-that-does-not-exist"));
    }

    #[cfg(unix)]
    #[test]
    fn run_reports_command_exit_status() {
        assert!(run(&mut Command::new("true")).is_ok());
        assert!(run(&mut Command::new("false")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn capture_returns_stdout_on_success() -> Result<()> {
        let output = capture(Command::new("echo").arg("hello"))?;
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hello");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn capture_errors_on_failure_status() {
        assert!(capture(&mut Command::new("false")).is_err());
    }
}
