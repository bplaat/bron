/*
 * Copyright (c) 2023-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::time::Duration;

#[cfg(feature = "multi-threaded")]
pub use threadpool::Options as ThreadPoolOptions;

pub use crate::client::Client;
pub use crate::enums::{Method, Status};
pub use crate::error::HttpError;
pub use crate::header_map::HeaderMap;
pub use crate::request::{InvalidTrustedProxyError, Request, trusted_proxies_from_env};
pub use crate::response::Response;
pub use crate::response_stream::ResponseStream;
#[cfg(feature = "cgi")]
pub use crate::serve::serve_cgi;
pub use crate::serve::{bind_all_interfaces, serve_single_threaded};
#[cfg(feature = "multi-threaded")]
pub use crate::serve::{serve, serve_with_options};

mod client;
mod enums;
mod error;
mod file;
mod header_map;
mod parse;
mod request;
mod response;
mod response_stream;
mod serve;

// MARK: Constants
pub(crate) const KEEP_ALIVE_TIMEOUT: Duration = Duration::from_secs(5);
/// Longest time to read a whole request, like the default read timeout of Traefik
pub(crate) const REQUEST_READ_TIMEOUT: Duration = Duration::from_secs(60);
pub(crate) const ACCEPT_ERROR_DELAY: Duration = Duration::from_millis(100);
/// Most threads of streamed responses and taken over connections like WebSockets at once
pub(crate) const MAX_CONNECTION_THREADS: usize = 1024;
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Connect timeout of an address with another resolved address to try after it
pub(crate) const FALLBACK_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
pub(crate) const IO_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest pause of a client that reads a streamed body, TCP itself gives up earlier on lost peers
pub(crate) const STREAM_WRITE_TIMEOUT: Duration = Duration::from_secs(60 * 60);
pub(crate) const STREAM_BUFFER_SIZE: usize = 64 * 1024;
pub(crate) const MAX_REDIRECTS: usize = 5;
pub(crate) const MAX_REQUEST_BODY: usize = 64 * 1024 * 1024;
pub(crate) const MAX_RESPONSE_BODY: usize = 64 * 1024 * 1024;
pub(crate) const MAX_HEADERS: usize = 100;
pub(crate) const MAX_HEADER_LINE: u64 = 8 * 1024;
