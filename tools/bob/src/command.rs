/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fmt::{self, Debug, Display, Formatter};
use std::fs;
use std::io::ErrorKind;
use std::process::{Command, Output, exit};

/// A command of a task that runs without a shell, so its arguments can have any character
#[derive(Clone)]
pub(crate) struct Cmd {
    args: Vec<String>,
    env: Vec<(String, String)>,
    quiet: bool,
    replaces: Option<String>,
}

impl Cmd {
    pub(crate) fn new(program: impl Into<String>) -> Self {
        Self {
            args: vec![program.into()],
            env: Vec::new(),
            quiet: false,
            replaces: None,
        }
    }

    pub(crate) fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub(crate) fn args(mut self, args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// Sets an environment variable, its value is a secret that is never printed
    pub(crate) fn secret(mut self, name: &str, value: &str) -> Self {
        self.env.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Hides the output of the command, unless it fails
    pub(crate) const fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }

    /// Removes a file first, for commands that add to a file that already exists
    pub(crate) fn replaces(mut self, path: &str) -> Self {
        self.replaces = Some(path.to_owned());
        self
    }

    pub(crate) fn run(&self) {
        if let Some(path) = &self.replaces
            && let Err(error) = fs::remove_file(path)
            && error.kind() != ErrorKind::NotFound
        {
            eprintln!("Can't remove {path}: {error}");
            exit(1);
        }
        let mut command = Command::new(&self.args[0]);
        command.args(&self.args[1..]);
        command.envs(self.env.iter().map(|(name, value)| (name, value)));
        let output = if self.quiet {
            command.output()
        } else {
            command.status().map(|status| Output {
                status,
                stdout: Vec::new(),
                stderr: Vec::new(),
            })
        }
        .unwrap_or_else(|error| {
            if error.kind() == ErrorKind::NotFound {
                eprintln!(
                    "Can't find {}, see the requirements in the README of bob",
                    self.args[0]
                );
            } else {
                eprintln!("Failed to execute command: {self}: {error}");
            }
            exit(1)
        });
        // The errors of quiet commands can be on both
        if self.quiet {
            eprint!("{}", String::from_utf8_lossy(&output.stderr));
            if !output.status.success() {
                eprint!("{}", String::from_utf8_lossy(&output.stdout));
            }
        }
        if !output.status.success() {
            eprintln!("Command failed: {self}");
            exit(1);
        }
    }
}

impl Display for Cmd {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        for (index, arg) in self.args.iter().enumerate() {
            if index > 0 {
                write!(f, " ")?;
            }
            if arg.contains(char::is_whitespace) {
                write!(f, "'{arg}'")?;
            } else {
                write!(f, "{arg}")?;
            }
        }
        Ok(())
    }
}

impl Debug for Cmd {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(self, f)
    }
}

/// Splits the flags of a manifest or pkg-config on spaces, except in quotes
pub(crate) fn split_flags(flags: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut arg = None::<String>;
    let mut quote = None;
    for char in flags.chars() {
        match quote {
            Some(end) if char == end => quote = None,
            None if char == '"' || char == '\'' => {
                quote = Some(char);
                arg.get_or_insert_default();
            }
            None if char.is_whitespace() => args.extend(arg.take()),
            _ => arg.get_or_insert_default().push(char),
        }
    }
    args.extend(arg);
    args
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_flags_outside_quotes() {
        assert_eq!(
            split_flags(" -Wall  -DNAME='a b' \"-I/some dir\" '' "),
            ["-Wall", "-DNAME=a b", "-I/some dir", ""]
        );
        assert!(split_flags(" ").is_empty());
    }

    #[test]
    fn prints_arguments_but_no_secrets() {
        let cmd = Cmd::new("sign")
            .arg("my app.apk")
            .secret("PASSWORD", "hunter2");
        assert_eq!(cmd.to_string(), "sign 'my app.apk'");
        assert_eq!(format!("{cmd:?}"), "sign 'my app.apk'");
    }
}
