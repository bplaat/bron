/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use small_router::RouterBuilder;

#[cfg(feature = "auth")]
use crate::auth::{self, HasAuth};
use crate::layers;

// MARK: RouterBuilderExt
/// Add the layers and routes of the framework to a router, they apply to the routes added after
/// them
///
/// ```ignore
/// RouterBuilder::with(ctx)
///     .log_requests()
///     .security_headers()
///     .cors(origin)
///     .auth_optional()
///     .get("/api", home)
///     .guest_routes()
///     .spa::<WebAssets>()
///     .auth_required()
///     .user_routes()
///     .get("/api/notes", notes_index)
///     .build()
/// ```
pub trait RouterBuilderExt<C>: Sized {
    /// Log the method, path and response status of each request
    fn log_requests(self) -> Self;

    /// Add the security headers of [`layers::security_headers_post_layer`]
    fn security_headers(self) -> Self;

    /// Allow requests from `origin`, which may be `*`
    fn cors(self, origin: impl Into<String>) -> Self;

    /// Require the custom `header` on changing API requests, see [`layers::csrf_pre_layer`]
    fn csrf(self, header: &'static str, value: &'static str) -> Self;

    /// Serve the embedded files of a single page app, see [`crate::spa_file_server`]
    #[cfg(feature = "spa")]
    fn spa<E: rust_embed::RustEmbed + 'static>(self) -> Self;

    /// Serve the embedded files of a single page app with another Content-Security-Policy, see
    /// [`crate::spa_file_server_with_csp`]
    #[cfg(feature = "spa")]
    fn spa_with_csp<E: rust_embed::RustEmbed + 'static>(self, csp: &'static str) -> Self;

    /// Set the user of requests with a valid session token
    #[cfg(feature = "auth")]
    fn auth_optional(self) -> Self
    where
        C: HasAuth;

    /// Stop requests without a valid session token
    #[cfg(feature = "auth")]
    fn auth_required(self) -> Self
    where
        C: HasAuth;

    /// Add the routes to log in and reset a password, see [`auth::guest_routes`]
    #[cfg(feature = "auth")]
    fn guest_routes(self) -> Self
    where
        C: HasAuth;

    /// Add the routes of users and sessions, see [`auth::user_routes`]
    #[cfg(feature = "auth")]
    fn user_routes(self) -> Self
    where
        C: HasAuth;
}

impl<C: Clone + Send + Sync + 'static> RouterBuilderExt<C> for RouterBuilder<C> {
    fn log_requests(self) -> Self {
        self.post_layer(layers::log_post_layer)
    }

    fn security_headers(self) -> Self {
        self.post_layer(layers::security_headers_post_layer)
    }

    fn cors(self, origin: impl Into<String>) -> Self {
        let origin = origin.into();
        self.pre_layer(layers::cors_pre_layer(origin.clone()))
            .post_layer(layers::cors_post_layer(origin))
    }

    fn csrf(self, header: &'static str, value: &'static str) -> Self {
        self.pre_layer(layers::csrf_pre_layer(header, value))
    }

    #[cfg(feature = "spa")]
    fn spa<E: rust_embed::RustEmbed + 'static>(self) -> Self {
        self.spa_with_csp::<E>(crate::CSP)
    }

    #[cfg(feature = "spa")]
    fn spa_with_csp<E: rust_embed::RustEmbed + 'static>(self, csp: &'static str) -> Self {
        self.pre_layer(move |req, _| crate::spa_file_server_with_csp::<E>(req, csp))
    }

    #[cfg(feature = "auth")]
    fn auth_optional(self) -> Self
    where
        C: HasAuth,
    {
        self.pre_layer(auth::auth_optional_pre_layer)
    }

    #[cfg(feature = "auth")]
    fn auth_required(self) -> Self
    where
        C: HasAuth,
    {
        self.pre_layer(auth::auth_required_pre_layer)
    }

    #[cfg(feature = "auth")]
    fn guest_routes(self) -> Self
    where
        C: HasAuth,
    {
        auth::guest_routes(self)
    }

    #[cfg(feature = "auth")]
    fn user_routes(self) -> Self
    where
        C: HasAuth,
    {
        auth::user_routes(self)
    }
}
