/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::time::Duration;

use bassiemusic_shared::test_utils::{TestClient, TestLibrary};
use jiff::Timestamp;
use small_auth::{Auth, Session, User, UserRole, hash_token};
use small_http::{Request, Response};
use small_router::Router;
use uuid::Uuid;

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
        let user = User {
            first_name: "Test".to_string(),
            last_name: "User".to_string(),
            email: format!("test-{}@example.com", Uuid::now_v7()),
            role,
            ..Default::default()
        };
        ctx.auth.insert_user(user.clone()).unwrap();
        let token = format!("test-token-{}", user.id);
        ctx.auth
            .insert_session(Session {
                user_id: user.id,
                token_hash: hash_token(&token),
                expires_at: Timestamp::now() + Duration::from_secs(3600),
                ..Default::default()
            })
            .unwrap();
        Self {
            router: crate::router(ctx.clone()).build(),
            user,
            token,
        }
    }
}

impl TestClient for Client {
    fn send(&self, req: Request) -> Response {
        self.router
            .handle(&req.header("Authorization", format!("Bearer {}", self.token)))
    }
}
