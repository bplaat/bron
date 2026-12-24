/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use bassiemusic_shared::test_utils::{TestClient, TestLibrary};
use small_web_framework::auth::test_utils::create_test_user_with_session_and_role;
use small_web_framework::auth::{Auth, User, UserRole};
use small_web_framework::prelude::*;

use crate::TABLES;
use crate::context::{AUTH_OPTIONS, Context};

/// An empty library that also has the tables of users
pub(crate) fn library() -> TestLibrary {
    TestLibrary::with_tables(TABLES)
}

/// The context of a server with a library
pub(crate) fn context(library: &TestLibrary) -> Context {
    let auth = Auth::new(AUTH_OPTIONS, library.ctx.database.clone());
    Context::new(auth, library.ctx.clone())
}

/// Sends requests to the server with the session of a new user
pub(crate) struct Client {
    pub router: Router<Context>,
    pub user: User,
    pub token: String,
}

impl Client {
    pub(crate) fn new(ctx: &Context, role: UserRole) -> Self {
        let (user, token) = create_test_user_with_session_and_role(ctx, role);
        Self {
            router: crate::router(ctx.clone()),
            user,
            token,
        }
    }
}

impl TestClient for Client {
    fn send(&self, req: Request) -> Response {
        self.router.handle(&req.bearer_auth(&self.token))
    }
}
