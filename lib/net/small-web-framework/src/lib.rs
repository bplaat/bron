/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

pub use crate::database::{data_path, open_database, open_test_database};
pub use crate::pagination::{IndexQuery, Pagination};
pub use crate::request::{RequestExt, authorize, field_error, validation_error};
pub use crate::router::RouterBuilderExt;
#[cfg(feature = "cgi")]
pub use crate::serve::serve_cgi;
pub use crate::serve::{bind, is_cgi, serve};
#[cfg(feature = "spa")]
pub use crate::spa::{CSP, spa_file_server, spa_file_server_with_csp};
pub use crate::tasks::{spawn_periodic_task, spawn_task};

pub mod auth;
pub mod commands;
mod database;
pub mod layers;
#[cfg(feature = "mail")]
pub mod mail;
mod pagination;
mod request;
mod router;
mod serve;
#[cfg(feature = "spa")]
mod spa;
mod tasks;

/// The types and traits that handlers and routers use
pub mod prelude {
    pub use anyhow::Result;
    pub use small_http::{HttpError, Method, Request, Response, Status};
    pub use small_router::{Router, RouterBuilder};

    pub use crate::{RequestExt, RouterBuilderExt, authorize};
}
