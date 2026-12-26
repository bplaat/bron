/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::env;
use std::net::{Ipv4Addr, TcpListener};
use std::path::PathBuf;
use std::process::exit;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use bassiemusic::context::{AUTH_OPTIONS, Context};
use bassiemusic::{TABLES, e2e, router, tasks};
use bassiemusic_shared::spotify::SpotifyCredentials;
use bassiemusic_shared::{context, database};
use small_auth::Auth;

use crate::args::{Args, Subcommand, parse_args, subcommand_help};

mod args;

const DEFAULT_SCAN_INTERVAL_MINUTES: u64 = 5;

fn main() {
    // Load environment variables
    _ = dotenvy::from_path(".env");

    let args = parse_args();
    let result = match args.subcommand {
        Subcommand::Help => {
            subcommand_help();
            return;
        }
        Subcommand::Version => {
            println!("bassiemusic v{}", env!("CARGO_PKG_VERSION"));
            return;
        }
        _ => run(&args),
    };
    if let Err(error) = result {
        eprintln!("Error: {error:#}");
        exit(1);
    }
}

fn run(args: &Args) -> Result<()> {
    // The api command only prints the response
    if !matches!(args.subcommand, Subcommand::Api(_)) {
        simple_logger::init()?;
    }

    if args.subcommand == Subcommand::ServeE2e {
        let ctx = e2e::context()?;
        return serve(
            ctx,
            Ipv4Addr::LOCALHOST,
            env_number("SERVER_PORT")?.unwrap_or(0),
        );
    }

    let data_path = PathBuf::from(env::var("DATA_PATH").unwrap_or_else(|_| ".".to_string()));
    let database_path = data_path.join("database.db");
    if args.subcommand == Subcommand::Backup {
        let Some(path) = &args.path else {
            bail!("usage: bassiemusic backup <path>");
        };
        return database::backup(database_path, path);
    }

    std::fs::create_dir_all(&data_path)
        .with_context(|| format!("can't create {}", data_path.display()))?;
    let database = database::open(database_path, TABLES)?;
    let music_path =
        env::var_os("MUSIC_PATH").map_or_else(|| PathBuf::from("music"), PathBuf::from);
    let library = context::Context::new(database.clone(), music_path, &data_path);
    if let (Ok(client_id), Ok(client_secret)) = (
        env::var("SPOTIFY_CLIENT_ID"),
        env::var("SPOTIFY_CLIENT_SECRET"),
    ) {
        library.spotify.set_credentials(Some(SpotifyCredentials {
            client_id,
            client_secret,
        }));
    }
    if args.subcommand == Subcommand::Scan {
        return library.scan(args.full);
    }
    let server_origin = env::var("SERVER_ORIGIN").unwrap_or_else(|_| "*".to_string());
    let auth = Auth::from_env(AUTH_OPTIONS, database, server_origin)?;
    let ctx = Context::new(auth, library);
    if let Subcommand::Api(api) = &args.subcommand {
        let router = router(ctx.clone()).build();
        let success = small_auth::cli::run_api(api, &ctx.auth, |req| router.handle(req))?;
        exit(i32::from(!success));
    }

    let interval = env_number("SCAN_INTERVAL")?.unwrap_or(DEFAULT_SCAN_INTERVAL_MINUTES);
    let interval = (interval > 0).then(|| Duration::from_secs(interval * 60));
    tasks::start_scan_task(ctx.clone(), interval)?;
    let ip_database_path = data_path.join("dbip-city-lite.mmdb");
    tasks::start_ip_database_task(ctx.clone(), ip_database_path.display().to_string())?;
    let port = env_number("SERVER_PORT")?.unwrap_or(8080);
    serve(ctx, Ipv4Addr::UNSPECIFIED, port)
}

fn serve(ctx: Context, host: Ipv4Addr, port: u16) -> Result<()> {
    let listener =
        TcpListener::bind((host, port)).with_context(|| format!("can't bind to port {port}"))?;
    let port = listener.local_addr()?.port();
    let router = router(ctx).build();
    log::info!("Server is listening on: http://localhost:{port}/");
    small_http::serve(listener, move |req| router.handle(req));
    Ok(())
}

/// A number in an environment variable, none when it is not set
fn env_number<T: std::str::FromStr>(name: &str) -> Result<Option<T>> {
    match env::var(name) {
        Ok(value) if !value.is_empty() => match value.parse() {
            Ok(value) => Ok(Some(value)),
            Err(_) => bail!("{name} is not a valid number"),
        },
        _ => Ok(None),
    }
}
