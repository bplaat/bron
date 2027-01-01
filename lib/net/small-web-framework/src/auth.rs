/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! User accounts with password and OIDC login, sessions and password reset (`auth` feature),
//! made from the tokens, rate limiter and reset links that apps with their own users also use

pub use self::crypto::{
    code_challenge, ct_eq, hash_token, is_code_challenge, is_code_verifier, random_token,
};
pub use self::language::{SYSTEM_LANGUAGE, resolve_language};
pub use self::rate_limit::{RateLimiter, ip_network};
#[cfg(feature = "auth")]
pub use self::{
    context::{Auth, AuthOptions, HasAuth},
    controllers::users::{find_target_user, get_user},
    controllers::{guest_routes, user_routes},
    layers::{CSRF_HEADER, auth_optional_pre_layer, auth_required_pre_layer},
    models::session::Session,
    models::user::{User, UserRole, UserTheme, policies},
    password::password_hash,
};

mod crypto;
mod language;
pub mod password_reset;
mod rate_limit;

#[cfg(feature = "auth")]
mod api;
#[cfg(feature = "auth")]
mod consts;
#[cfg(feature = "auth")]
mod context;
#[cfg(feature = "auth")]
mod controllers;
#[cfg(feature = "auth")]
mod ip_database;
#[cfg(feature = "auth")]
mod layers;
#[cfg(feature = "auth")]
mod mails;
#[cfg(feature = "auth")]
mod models;
#[cfg(feature = "auth")]
mod oidc;
#[cfg(feature = "auth")]
mod password;
#[cfg(all(feature = "auth", any(test, feature = "test-utils")))]
pub mod test_utils;
