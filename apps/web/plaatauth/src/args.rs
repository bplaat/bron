/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env;
use std::process::exit;

use small_auth::cli::{API_HELP, ApiArgs};

#[derive(PartialEq, Eq)]
pub(crate) enum Subcommand {
    Serve,
    ServeE2e,
    ImportAuthentik,
    RotateKey,
    Api(ApiArgs),
    Help,
    Version,
}

pub(crate) struct Args {
    pub subcommand: Subcommand,
    pub path: Option<String>,
}

pub(crate) fn parse_args() -> Args {
    let mut args = Args {
        subcommand: Subcommand::Serve,
        path: None,
    };
    let mut args_iter = env::args().skip(1);
    while let Some(arg) = args_iter.next() {
        match arg.as_str() {
            "serve" => args.subcommand = Subcommand::Serve,
            "serve-e2e" => args.subcommand = Subcommand::ServeE2e,
            "import-authentik" => {
                args.subcommand = Subcommand::ImportAuthentik;
                args.path = args_iter.next();
            }
            "rotate-key" => args.subcommand = Subcommand::RotateKey,
            "api" => match ApiArgs::parse(args_iter.by_ref()) {
                Ok(api) => args.subcommand = Subcommand::Api(api),
                Err(error) => {
                    eprintln!("{error}");
                    exit(1);
                }
            },
            "help" | "-h" | "--help" => args.subcommand = Subcommand::Help,
            "version" | "--version" => args.subcommand = Subcommand::Version,
            _ => {
                eprintln!("Unknown argument: {arg}");
                exit(1);
            }
        }
    }
    args
}

pub(crate) fn subcommand_help() {
    println!(
        "Usage: plaatauth [SUBCOMMAND]

Subcommands:
  serve                     Start the HTTP server (default)
  serve-e2e                 Start the HTTP server with in-memory test database (for E2E testing)
  import-authentik <path>   Import an Authentik export into an empty database
  rotate-key                Add a new signing key, restart the server to use it
{API_HELP}
  help                      Print this help message
  version                   Print the version number"
    );
}
