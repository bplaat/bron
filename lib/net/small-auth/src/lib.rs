/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

pub use crate::crypto::{
    code_challenge, ct_eq, hash_token, is_code_challenge, is_code_verifier, random_token,
};
pub use crate::language::{SYSTEM_LANGUAGE, resolve_language};
pub use crate::rate_limit::{RateLimiter, ip_network};
#[cfg(feature = "accounts")]
pub use crate::{
    context::{Auth, AuthOptions, HasAuth},
    controllers::users::{find_target_user, get_user},
    controllers::{guest_routes, user_routes},
    layers::{auth_optional_pre_layer, auth_required_pre_layer},
    models::session::Session,
    models::user::{User, UserRole, UserTheme, policies},
    password::password_hash,
};

#[cfg(feature = "cli")]
pub mod cli;
mod crypto;
mod language;
pub mod password_reset;
mod rate_limit;

#[cfg(feature = "accounts")]
mod api;
#[cfg(feature = "accounts")]
mod consts;
#[cfg(feature = "accounts")]
mod context;
#[cfg(feature = "accounts")]
mod controllers;
#[cfg(feature = "accounts")]
mod ip_database;
#[cfg(feature = "accounts")]
mod layers;
#[cfg(feature = "accounts")]
mod mails;
#[cfg(feature = "accounts")]
mod models;
#[cfg(feature = "accounts")]
mod oidc;
#[cfg(feature = "accounts")]
mod password;
#[cfg(all(test, feature = "accounts"))]
mod test_utils;
