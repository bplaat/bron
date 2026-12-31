# Small-Args Rust library

A small command line library without dependencies, made from commands. Each command declares its
arguments, options and flags, and the help and the errors are made from those declarations.

## Getting Started

```rust,no_run
use std::error::Error;
use std::process::ExitCode;

use small_args::{Cli, Command};

fn main() -> ExitCode {
    Cli::<Box<dyn Error>>::new("notes", env!("CARGO_PKG_VERSION"))
        .command(Command::new("serve", "Start the HTTP server").run(|_| {
            println!("Serving");
            Ok(())
        }))
        .command(
            Command::new("import", "Import notes from a file")
                .alias("i")
                .arg("path", "File with the notes")
                .required_option("email", "email", "Email of the user to import the notes for")
                .option("limit", "count", "Import at most <count> notes")
                .short('l')
                .flag("full", "Also import the archived notes")
                .run(|args| {
                    let limit = args.parse::<usize>("limit")?.unwrap_or(100);
                    println!("Importing {} for {}", args.value("path"), args.value("email"));
                    println!("At most {limit} notes, archived too: {}", args.flag("full"));
                    Ok(())
                }),
        )
        .run()
}
```

The command line then has a help made from the commands:

```text
$ notes help
Usage: notes [SUBCOMMAND] [OPTIONS]

Subcommands:
  serve                                                          Start the HTTP server (default)
  import, i <path> --email <email> [--limit <count>] [--full]    Import notes from a file
  help [<subcommand>]                                            Print this help message or the help of a subcommand
  version                                                        Print the version number

Run 'notes help <subcommand>' for its arguments and options
```

- Without a subcommand the first command runs
- `help <subcommand>` and `<subcommand> --help` print the arguments and options of a command
- Options are given as `--name value`, `--name=value` or with their short name `-n value`
- A wrong command line prints the error with the usage of the command and exits with code 1, just
  like the errors that a command returns
- `Command::args` takes one or more values and `Command::repeated_option` can be given more than
  once, `Args::values` reads them. After `--` every value is an argument, and a short option can
  have its value right after it, like `-Iinclude`
- `Cli::single` makes the command line of a tool without subcommands, like `cc [OPTIONS] <file>...`
- `Cli::before` runs before each command, for example to set up logging, and `Command::quiet` marks
  the commands that print their own output for it

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
