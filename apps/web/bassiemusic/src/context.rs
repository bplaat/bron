/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! What the requests of the API share.

use bassiemusic_shared as shared;
use small_auth::{Auth, AuthOptions, HasAuth};

/// How BassieMusic uses its accounts
pub const AUTH_OPTIONS: AuthOptions = AuthOptions {
    app_name: "BassieMusic",
    oidc_login_cookie: "bassiemusic_oidc_login",
    app_logins: true,
    password_reset: true,
    login_alerts: true,
};

/// The context of a request
#[derive(Clone)]
pub struct Context {
    /// The accounts, and the user of the request
    pub auth: Auth,
    /// The music library
    pub library: shared::context::Context,
}

impl Context {
    /// A context with accounts in the database of the library
    pub const fn new(auth: Auth, mut library: shared::context::Context) -> Self {
        library.playlist_owner =
            "(SELECT trim(first_name || ' ' || last_name) FROM users WHERE id = p.user_id)";
        Self { auth, library }
    }
}

impl HasAuth for Context {
    fn auth(&self) -> &Auth {
        &self.auth
    }

    fn auth_mut(&mut self) -> &mut Auth {
        &mut self.auth
    }
}
