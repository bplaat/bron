/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env;
use std::process::exit;

use small_auth::cli::{API_HELP, ApiArgs};

#[derive(Default, PartialEq, Eq)]
pub(crate) enum Subcommand {
    #[default]
    Serve,
    ServeE2e,
    Scan,
    Backup,
    Api(ApiArgs),
    Help,
    Version,
}

#[derive(Default)]
pub(crate) struct Args {
    pub subcommand: Subcommand,
    pub path: Option<String>,
    pub full: bool,
}

pub(crate) fn parse_args() -> Args {
    let mut args = Args::default();
    let mut args_iter = env::args().skip(1);
    while let Some(arg) = args_iter.next() {
        match arg.as_str() {
            "serve" => args.subcommand = Subcommand::Serve,
            "serve-e2e" => args.subcommand = Subcommand::ServeE2e,
            "scan" => args.subcommand = Subcommand::Scan,
            "--full" => args.full = true,
            "backup" => {
                args.subcommand = Subcommand::Backup;
                args.path = args_iter.next();
            }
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
        "Usage: bassiemusic [SUBCOMMAND]

Subcommands:
  serve                   Start the HTTP server (default)
  serve-e2e               Start the HTTP server with an in-memory database and music for E2E testing
  scan                    Scan the music folder, also while the server is running
    --full                  Also read the files that did not change
  backup <path>           Write a copy of the database, also while the server is running
{API_HELP}
  help                    Print this help message
  version                 Print the version number"
    );
}
