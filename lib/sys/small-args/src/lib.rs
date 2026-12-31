/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::collections::{HashMap, HashSet};
use std::env;
use std::fmt::{self, Display, Formatter, Write as _};
use std::process::ExitCode;
use std::str::FromStr;

// MARK: Error
/// An error in the command line, like a missing argument or an invalid value
#[derive(Debug, PartialEq, Eq)]
pub struct Error(String);

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

macro_rules! error {
    ($($arg:tt)*) => {
        Error(format!($($arg)*))
    };
}

// MARK: Command
type RunFn<E> = Box<dyn Fn(&Args) -> Result<(), E>>;

/// A command of the command line, with its arguments, options and what it runs
pub struct Command<E> {
    name: &'static str,
    aliases: Vec<&'static str>,
    description: &'static str,
    args: Vec<Arg>,
    options: Vec<Opt>,
    quiet: bool,
    run: Option<RunFn<E>>,
}

struct Arg {
    name: &'static str,
    description: &'static str,
    required: bool,
    variadic: bool,
}

struct Opt {
    name: &'static str,
    short: Option<char>,
    value: Option<&'static str>,
    description: &'static str,
    required: bool,
    repeated: bool,
}

impl<E> Command<E> {
    /// Create a command with its name and a description for the help
    pub const fn new(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            aliases: Vec::new(),
            description,
            args: Vec::new(),
            options: Vec::new(),
            quiet: false,
            run: None,
        }
    }

    /// Add another name for the command, like `d` for `download`
    pub fn alias(mut self, alias: &'static str) -> Self {
        self.aliases.push(alias);
        self
    }

    /// Add a required argument, the arguments are given in the order they are added
    pub fn arg(self, name: &'static str, description: &'static str) -> Self {
        self.with_arg(name, description, true, false)
    }

    /// Add an optional argument, after the required ones
    pub fn optional_arg(self, name: &'static str, description: &'static str) -> Self {
        self.with_arg(name, description, false, false)
    }

    /// Add a last argument that takes one or more values, read them with [`Args::values`]
    pub fn args(self, name: &'static str, description: &'static str) -> Self {
        self.with_arg(name, description, true, true)
    }

    /// Add an optional `--<name> <value>` option
    pub fn option(
        self,
        name: &'static str,
        value: &'static str,
        description: &'static str,
    ) -> Self {
        self.with_option(name, Some(value), description, false, false)
    }

    /// Add an optional `--<name> <value>` option that can be given more than once, read the values
    /// with [`Args::values`]
    pub fn repeated_option(
        self,
        name: &'static str,
        value: &'static str,
        description: &'static str,
    ) -> Self {
        self.with_option(name, Some(value), description, false, true)
    }

    /// Add a required `--<name> <value>` option
    pub fn required_option(
        self,
        name: &'static str,
        value: &'static str,
        description: &'static str,
    ) -> Self {
        self.with_option(name, Some(value), description, true, false)
    }

    /// Add a `--<name>` flag
    pub fn flag(self, name: &'static str, description: &'static str) -> Self {
        self.with_option(name, None, description, false, false)
    }

    /// Give the option or flag added last a short name, like `-r` for `--release`
    pub fn short(mut self, short: char) -> Self {
        let option = self
            .options
            .last_mut()
            .expect("short needs an option or flag before it");
        option.short = Some(short);
        self
    }

    /// Mark the command as printing its own output, for [`Cli::before`]
    pub const fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }

    /// Set what the command runs, its errors are printed and exit with code 1
    pub fn run(mut self, run: impl Fn(&Args) -> Result<(), E> + 'static) -> Self {
        self.run = Some(Box::new(run));
        self
    }

    /// The name of the command
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Whether the command prints its own output
    pub const fn is_quiet(&self) -> bool {
        self.quiet
    }

    fn with_arg(
        mut self,
        name: &'static str,
        description: &'static str,
        required: bool,
        variadic: bool,
    ) -> Self {
        assert!(
            !required || self.args.iter().all(|arg| arg.required),
            "required argument {name} after an optional one"
        );
        assert!(
            !self.args.iter().any(|arg| arg.variadic),
            "argument {name} after one with more values"
        );
        self.args.push(Arg {
            name,
            description,
            required,
            variadic,
        });
        self
    }

    fn with_option(
        mut self,
        name: &'static str,
        value: Option<&'static str>,
        description: &'static str,
        required: bool,
        repeated: bool,
    ) -> Self {
        self.options.push(Opt {
            name,
            short: None,
            value,
            description,
            required,
            repeated,
        });
        self
    }

    fn names(&self) -> String {
        [self.name]
            .iter()
            .chain(&self.aliases)
            .copied()
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The arguments and options after the name, like `<path> --email <email> [--full]`
    fn signature(&self) -> String {
        let mut signature = String::new();
        for arg in &self.args {
            if arg.required {
                _ = write!(signature, " {}", arg.usage());
            } else {
                _ = write!(signature, " [{}]", arg.usage());
            }
        }
        for option in &self.options {
            if option.required {
                _ = write!(signature, " {}", option.usage());
            } else {
                _ = write!(signature, " [{}]", option.usage());
            }
            if option.repeated {
                signature.push_str("...");
            }
        }
        signature
    }

    /// Parse the arguments of the command line after the name of the command, after `--` they are
    /// all arguments
    fn parse(&self, input: impl IntoIterator<Item = String>) -> Result<Args, Error> {
        let mut args = Args {
            names: self
                .args
                .iter()
                .map(|arg| arg.name)
                .chain(self.options.iter().map(|option| option.name))
                .collect(),
            ..Args::default()
        };
        let mut positional = self.args.iter().peekable();
        let mut only_args = false;
        let mut input = input.into_iter();
        while let Some(token) = input.next() {
            if !only_args && token == "--" {
                only_args = true;
                continue;
            }
            let (option, inline) = if only_args {
                (None, None)
            } else if let Some(long) = token.strip_prefix("--").filter(|name| !name.is_empty()) {
                let (name, inline) = match long.split_once('=') {
                    Some((name, value)) => (name, Some(value.to_string())),
                    None => (long, None),
                };
                let option = self
                    .options
                    .iter()
                    .find(|option| option.name == name)
                    .ok_or_else(|| error!("Unknown option: --{name}"))?;
                (Some(option), inline)
            } else if let Some(short) = token.strip_prefix('-').filter(|short| !short.is_empty()) {
                // A short option with a value can have it right after it, like -Iinclude
                let mut chars = short.chars();
                let c = chars.next().expect("not empty");
                let rest = chars.as_str();
                let option = self
                    .options
                    .iter()
                    .find(|option| {
                        option.short == Some(c) && (rest.is_empty() || option.value.is_some())
                    })
                    .ok_or_else(|| error!("Unknown option: -{short}"))?;
                (Some(option), (!rest.is_empty()).then(|| rest.to_string()))
            } else {
                (None, None)
            };
            let Some(option) = option else {
                let arg = match positional.peek() {
                    Some(arg) if arg.variadic => arg,
                    _ => positional
                        .next()
                        .ok_or_else(|| error!("Unexpected argument: {token}"))?,
                };
                args.values.entry(arg.name).or_default().push(token);
                continue;
            };
            let name = option.name;
            match option.value {
                Some(value) => {
                    let value = inline
                        .or_else(|| input.next())
                        .ok_or_else(|| error!("--{name} needs a <{value}>"))?;
                    let values = args.values.entry(name).or_default();
                    if !option.repeated && !values.is_empty() {
                        return Err(error!("--{name} is given more than once"));
                    }
                    values.push(value);
                }
                None if inline.is_some() => return Err(error!("--{name} takes no value")),
                None => _ = args.flags.insert(name),
            }
        }
        if let Some(arg) = self
            .args
            .iter()
            .find(|arg| arg.required && !args.values.contains_key(arg.name))
        {
            return Err(error!("Missing argument {}", arg.usage()));
        }
        if let Some(option) = self
            .options
            .iter()
            .find(|option| option.required && !args.values.contains_key(option.name))
        {
            return Err(error!("Missing option {}", option.usage()));
        }
        Ok(args)
    }
}

impl Arg {
    fn usage(&self) -> String {
        if self.variadic {
            format!("<{}>...", self.name)
        } else {
            format!("<{}>", self.name)
        }
    }
}

impl Opt {
    fn usage(&self) -> String {
        match self.value {
            Some(value) => format!("--{} <{value}>", self.name),
            None => format!("--{}", self.name),
        }
    }

    fn help(&self) -> String {
        match self.short {
            Some(short) => format!("-{short}, {}", self.usage()),
            None => self.usage(),
        }
    }
}

// MARK: Args
/// The parsed arguments and options of a command
#[derive(Debug, Default)]
pub struct Args {
    names: Vec<&'static str>,
    values: HashMap<&'static str, Vec<String>>,
    flags: HashSet<&'static str>,
}

impl Args {
    /// The value of an argument or option, when it is given
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values(name).last().map(String::as_str)
    }

    /// All values of an argument with more values or a repeated option, in the order they are given
    pub fn values(&self, name: &str) -> &[String] {
        self.check(name);
        self.values.get(name).map_or(&[], Vec::as_slice)
    }

    /// The value of a required argument or option, which the parser checked
    pub fn value(&self, name: &str) -> &str {
        self.get(name)
            .unwrap_or_else(|| panic!("{name} is not a required argument or option"))
    }

    /// The value of an argument or option parsed as a `T`, when it is given
    pub fn parse<T: FromStr>(&self, name: &str) -> Result<Option<T>, Error> {
        self.get(name)
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| error!("Invalid value for {name}: {value}"))
            })
            .transpose()
    }

    /// Whether a flag is given
    pub fn flag(&self, name: &str) -> bool {
        self.check(name);
        self.flags.contains(name)
    }

    fn check(&self, name: &str) {
        debug_assert!(
            self.names.contains(&name),
            "{name} is not an argument or option of the command"
        );
    }
}

// MARK: Cli
type BeforeFn<E> = Box<dyn Fn(&Command<E>)>;

/// The command line of an app: runs its commands and prints their help
pub struct Cli<E> {
    name: &'static str,
    version: &'static str,
    commands: Vec<Command<E>>,
    before: Option<BeforeFn<E>>,
    single: bool,
}

impl<E: Display> Cli<E> {
    /// Create the command line of an app, the first command runs without arguments
    pub const fn new(name: &'static str, version: &'static str) -> Self {
        Self {
            name,
            version,
            commands: Vec::new(),
            before: None,
            single: false,
        }
    }

    /// Create the command line of a tool without subcommands, which runs the command with all
    /// arguments, like `cc [OPTIONS] <file>...`
    pub fn single(name: &'static str, version: &'static str, command: Command<E>) -> Self {
        let mut cli = Self::new(name, version).command(command);
        cli.single = true;
        cli
    }

    /// Add a command
    pub fn command(mut self, command: Command<E>) -> Self {
        assert!(!self.single, "a single command line has one command");
        assert!(command.run.is_some(), "command {} has no run", command.name);
        self.commands.push(command);
        self
    }

    /// Add commands
    pub fn commands(self, commands: impl IntoIterator<Item = Command<E>>) -> Self {
        commands.into_iter().fold(self, Self::command)
    }

    /// Set what runs before a command, after its arguments are parsed
    pub fn before(mut self, before: impl Fn(&Command<E>) + 'static) -> Self {
        self.before = Some(Box::new(before));
        self
    }

    /// Run the command of the arguments of the process
    pub fn run(self) -> ExitCode {
        self.run_with(env::args().skip(1))
    }

    /// Run the command of the arguments
    pub fn run_with(&self, args: impl IntoIterator<Item = String>) -> ExitCode {
        let mut args = args.into_iter().peekable();
        if self.single {
            if args.peek().is_some_and(|arg| arg == "--version") {
                println!("{} v{}", self.name, self.version);
                return ExitCode::SUCCESS;
            }
            return self.run_command(&self.commands[0], args.collect());
        }
        let name = args.next();
        let command = match name.as_deref() {
            None => self.commands.first(),
            Some("help" | "-h" | "--help") => {
                match args.next() {
                    Some(name) => match self.find(&name) {
                        Some(command) => println!("{}", self.command_help(command)),
                        None => return self.unknown(&name),
                    },
                    None => println!("{}", self.help()),
                }
                return ExitCode::SUCCESS;
            }
            Some("version" | "--version") => {
                println!("{} v{}", self.name, self.version);
                return ExitCode::SUCCESS;
            }
            Some(name) => match self.find(name) {
                Some(command) => Some(command),
                None => return self.unknown(name),
            },
        };
        let Some(command) = command else {
            println!("{}", self.help());
            return ExitCode::SUCCESS;
        };

        self.run_command(command, args.collect())
    }

    fn run_command(&self, command: &Command<E>, args: Vec<String>) -> ExitCode {
        if args
            .iter()
            .take_while(|arg| *arg != "--")
            .any(|arg| arg == "-h" || arg == "--help")
        {
            println!("{}", self.command_help(command));
            return ExitCode::SUCCESS;
        }
        let args = match command.parse(args) {
            Ok(args) => args,
            Err(err) => {
                eprintln!("Error: {err}\n\nUsage: {}", self.usage(command));
                return ExitCode::FAILURE;
            }
        };
        if let Some(before) = &self.before {
            before(command);
        }
        let run = command.run.as_ref().expect("checked when added");
        match run(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Error: {err:#}");
                ExitCode::FAILURE
            }
        }
    }

    fn find(&self, name: &str) -> Option<&Command<E>> {
        self.commands
            .iter()
            .find(|command| command.name == name || command.aliases.contains(&name))
    }

    fn unknown(&self, name: &str) -> ExitCode {
        eprintln!(
            "Error: Unknown subcommand: {name}\n\nRun '{} help' for the subcommands",
            self.name
        );
        ExitCode::FAILURE
    }

    fn usage(&self, command: &Command<E>) -> String {
        if self.single {
            format!("{}{}", self.name, command.signature())
        } else {
            format!("{} {}{}", self.name, command.name, command.signature())
        }
    }

    fn help(&self) -> String {
        let mut rows = self
            .commands
            .iter()
            .enumerate()
            .map(|(index, command)| {
                let usage = format!("{}{}", command.names(), command.signature());
                let description = if index == 0 {
                    format!("{} (default)", command.description)
                } else {
                    command.description.to_string()
                };
                (usage, description)
            })
            .collect::<Vec<_>>();
        rows.push((
            "help [<subcommand>]".to_string(),
            "Print this help message or the help of a subcommand".to_string(),
        ));
        rows.push((
            "version".to_string(),
            "Print the version number".to_string(),
        ));
        format!(
            "Usage: {name} [SUBCOMMAND] [OPTIONS]\n\nSubcommands:\n{}\nRun '{name} help <subcommand>' for its arguments and options",
            table(&rows),
            name = self.name
        )
    }

    fn command_help(&self, command: &Command<E>) -> String {
        let mut help = format!(
            "Usage: {}\n\n{}\n",
            self.usage(command),
            command.description
        );
        if !command.aliases.is_empty() {
            _ = writeln!(help, "\nAliases: {}", command.aliases.join(", "));
        }
        if !command.args.is_empty() {
            let rows = command
                .args
                .iter()
                .map(|arg| (arg.usage(), arg.description.to_string()))
                .collect::<Vec<_>>();
            _ = write!(help, "\nArguments:\n{}", table(&rows));
        }
        let mut rows = command
            .options
            .iter()
            .map(|option| (option.help(), option.description.to_string()))
            .collect::<Vec<_>>();
        rows.push((
            "-h, --help".to_string(),
            "Print this help message".to_string(),
        ));
        _ = write!(help, "\nOptions:\n{}", table(&rows));
        help.trim_end().to_string()
    }
}

/// Rows of two columns, the second one aligned
fn table(rows: &[(String, String)]) -> String {
    let width = rows.iter().map(|(left, _)| left.len()).max().unwrap_or(0);
    rows.iter().fold(String::new(), |mut table, (left, right)| {
        _ = writeln!(table, "  {left:width$}    {right}");
        table
    })
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

    fn command() -> Command<String> {
        Command::new("import", "Import notes from a file")
            .alias("i")
            .arg("path", "File with the notes")
            .optional_arg("name", "Name of the import")
            .required_option("email", "email", "Email of the user")
            .option("limit", "count", "Import at most <count> notes")
            .short('l')
            .flag("full", "Also import the archived notes")
            .short('f')
            .run(|_| Ok(()))
    }

    fn parse(args: &[&str]) -> Result<Args, Error> {
        command().parse(args.iter().map(|arg| (*arg).to_string()))
    }

    #[test]
    fn test_parse() {
        let args = parse(&["notes.zip", "--email", "test@example.com", "--full"]).unwrap();
        assert_eq!(args.value("path"), "notes.zip");
        assert_eq!(args.get("name"), None);
        assert_eq!(args.value("email"), "test@example.com");
        assert!(args.flag("full"));

        let args = parse(&["--email=test@example.com", "notes.zip", "Keep", "-"]);
        assert_eq!(args.unwrap_err().to_string(), "Unexpected argument: -");
        let args = parse(&["--email=test@example.com", "notes.zip", "Keep"]).unwrap();
        assert_eq!(args.value("name"), "Keep");
        assert!(!args.flag("full"));
    }

    #[test]
    fn test_parse_short_and_typed() {
        let args = parse(&["notes.zip", "--email=a", "-l", "5", "-f"]).unwrap();
        assert_eq!(args.parse::<usize>("limit"), Ok(Some(5)));
        assert!(args.flag("full"));
        let args = parse(&["notes.zip", "--email=a"]).unwrap();
        assert_eq!(args.parse::<usize>("limit"), Ok(None));
        let args = parse(&["notes.zip", "--email=a", "--limit=many"]).unwrap();
        assert_eq!(
            args.parse::<usize>("limit").unwrap_err().to_string(),
            "Invalid value for limit: many"
        );
    }

    #[test]
    fn test_parse_errors() {
        for (args, error) in [
            (&["--email", "a"][..], "Missing argument <path>"),
            (&["notes.zip"], "Missing option --email <email>"),
            (&["notes.zip", "--email"], "--email needs a <email>"),
            (&["notes.zip", "--other"], "Unknown option: --other"),
            (&["notes.zip", "-x"], "Unknown option: -x"),
            (&["notes.zip", "--full=yes"], "--full takes no value"),
        ] {
            assert_eq!(parse(args).unwrap_err().to_string(), error);
        }
    }

    #[test]
    #[should_panic(expected = "other is not an argument or option of the command")]
    fn test_undeclared_name() {
        parse(&["notes.zip", "--email=a"]).unwrap().flag("other");
    }

    #[test]
    fn test_help() {
        let cli = Cli::new("notes", "1.0.0")
            .command(Command::new("serve", "Start the HTTP server").run(|_| Ok(())))
            .command(command());
        assert_eq!(
            cli.help(),
            "Usage: notes [SUBCOMMAND] [OPTIONS]

Subcommands:
  serve                                                                   Start the HTTP server (default)
  import, i <path> [<name>] --email <email> [--limit <count>] [--full]    Import notes from a file
  help [<subcommand>]                                                     Print this help message or the help of a subcommand
  version                                                                 Print the version number

Run 'notes help <subcommand>' for its arguments and options"
        );
        assert_eq!(
            cli.command_help(&cli.commands[1]),
            "Usage: notes import <path> [<name>] --email <email> [--limit <count>] [--full]

Import notes from a file

Aliases: i

Arguments:
  <path>    File with the notes
  <name>    Name of the import

Options:
  --email <email>        Email of the user
  -l, --limit <count>    Import at most <count> notes
  -f, --full             Also import the archived notes
  -h, --help             Print this help message"
        );
    }

    fn compiler() -> Command<String> {
        Command::new("cc", "Compile source files")
            .args("file", "Source files")
            .repeated_option("include", "path", "Add an include path")
            .short('I')
            .option("output", "file", "Write the output to <file>")
            .short('o')
            .flag("run", "Run the executable")
            .short('r')
            .run(|_| Ok(()))
    }

    #[test]
    fn test_parse_values_and_rest() {
        let parse = |args: &[&str]| compiler().parse(args.iter().map(|arg| (*arg).to_string()));
        let args = parse(&[
            "a.c",
            "-Iinclude",
            "b.c",
            "--include",
            "lib",
            "-I",
            "src",
            "-oout",
        ])
        .unwrap();
        assert_eq!(args.values("file"), ["a.c", "b.c"]);
        assert_eq!(args.values("include"), ["include", "lib", "src"]);
        assert_eq!(args.get("output"), Some("out"));
        assert!(args.values("output").len() == 1);

        // After -- everything is an argument
        let args = parse(&["-r", "--", "-o", "--run"]).unwrap();
        assert_eq!(args.values("file"), ["-o", "--run"]);
        assert!(args.flag("run"));

        for (args, error) in [
            (&["-r"][..], "Missing argument <file>..."),
            (
                &["a.c", "-o", "x", "-o", "y"],
                "--output is given more than once",
            ),
            (&["a.c", "-rx"], "Unknown option: -rx"),
        ] {
            assert_eq!(parse(args).unwrap_err().to_string(), error);
        }
        assert_eq!(
            compiler().signature(),
            " <file>... [--include <path>]... [--output <file>] [--run]"
        );
    }

    #[test]
    fn test_single() {
        let ran = Rc::new(Cell::new(0));
        let files = ran.clone();
        let cli = Cli::single(
            "cc",
            "1.0.0",
            Command::new("cc", "Compile source files")
                .args("file", "Source files")
                .run(move |args| {
                    files.set(args.values("file").len());
                    Ok::<(), String>(())
                }),
        );
        let run = |args: &[&str]| cli.run_with(args.iter().map(|arg| (*arg).to_string()));
        assert_eq!(run(&["a.c", "b.c"]), ExitCode::SUCCESS);
        assert_eq!(ran.get(), 2);
        assert_eq!(run(&[]), ExitCode::FAILURE);
        assert_eq!(run(&["--help"]), ExitCode::SUCCESS);
        assert_eq!(run(&["--version"]), ExitCode::SUCCESS);
        // A file named --help after -- is compiled
        assert_eq!(run(&["--", "--help"]), ExitCode::SUCCESS);
        assert_eq!(ran.get(), 1);
        assert_eq!(cli.usage(&cli.commands[0]), "cc <file>...");
    }

    #[test]
    fn test_run() {
        let ran = Rc::new(Cell::new(""));
        let before = ran.clone();
        let cli = Cli::new("notes", "1.0.0")
            .command(
                Command::new("fail", "Fail")
                    .quiet()
                    .run(|_| Err("failed".to_string())),
            )
            .command(command())
            .before(move |command| before.set(command.name()));
        let run = |args: &[&str]| cli.run_with(args.iter().map(|arg| (*arg).to_string()));
        assert_eq!(run(&["fail"]), ExitCode::FAILURE);
        assert_eq!(ran.get(), "fail");
        assert_eq!(run(&["import"]), ExitCode::FAILURE);
        assert_eq!(run(&["other"]), ExitCode::FAILURE);
        assert_eq!(run(&["i", "notes.zip", "--email=a"]), ExitCode::SUCCESS);
        assert_eq!(ran.get(), "import");
        assert_eq!(run(&["import", "--help"]), ExitCode::SUCCESS);
        assert_eq!(run(&["help", "i"]), ExitCode::SUCCESS);
        assert_eq!(run(&["version"]), ExitCode::SUCCESS);
    }
}
