# Small-Auth Rust library

User accounts for the web apps in this repository, made for [small-http](../small-http),
[small-router](../small-router) and [bsql](../../data/bsql).

## Features

- Email and password and/or OpenID Connect (OIDC) login, also for native apps
- User management with a normal and an admin role
- Sessions with their device and location, only the hashes of their tokens are stored
- Password reset links by mail with [small-mailer](../small-mailer)
- Mails about logins from new devices or countries
- Rate limits for logins and password resets

Apps with their own user model can turn off the default `accounts` feature. They then only get the
tokens, the rate limiter and the password reset tokens.

## Getting Started

Add the accounts to the request context of your app and add their routes to your router:

```rs
use small_auth::{Auth, AuthOptions, HasAuth};
use small_router::{Router, RouterBuilder};

#[derive(Clone)]
struct Context {
    auth: Auth,
}

impl HasAuth for Context {
    fn auth(&self) -> &Auth {
        &self.auth
    }

    fn auth_mut(&mut self) -> &mut Auth {
        &mut self.auth
    }
}

fn router(ctx: Context) -> Router<Context> {
    let router = RouterBuilder::with(ctx).pre_layer(small_auth::auth_optional_pre_layer);
    let router = small_auth::guest_routes(router).pre_layer(small_auth::auth_required_pre_layer);
    small_auth::user_routes(router).build()
}
```

## Database

The app owns the database, so add the `users`, `sessions` and `password_resets` tables to its
migrations. Copy them from [the migrations of the tests](src/test_migrations). With the default
features off only `password_resets` is needed.

The app also documents the routes in its own `openapi.yaml`, with the bodies in
[src/api.rs](src/api.rs).

## Command line

The `cli` feature, which `accounts` turns on, has the `api` subcommand of the servers:
`cli::ApiArgs` parses `api <method> <path> [<body>] [--as <email>]` and `cli::run_api` sends the
request to the router with a short session of an admin and prints the response. Apps with their own
user model use `ApiArgs::request` and `cli::print_response` with their own session.

## Settings

| Variable          | Description                                                                           |
| ----------------- | ------------------------------------------------------------------------------------- |
| `AUTH_METHODS`    | Comma separated list of login methods: `password` (default), `oidc` or both           |
| `PASSWORD_RESET`  | Whether users can reset their password by mail, the default is up to the app          |
| `ADMIN_SEED`      | Whether to create an admin on first start (default `true`)                            |
| `ADMIN_EMAIL`     | Email of the admin created on first start (default `admin@example.com`)               |
| `ADMIN_PASSWORD`  | Password of the admin created on first start (default `Password123!`)                 |
| `TRUSTED_PROXIES` | Comma separated IP addresses of reverse proxies, whose forwarding headers are trusted |
| `OIDC_*`          | Issuer, client and admin group of the OIDC provider, see the README of the app        |

Mail is set up with the settings of [small-mailer](../small-mailer).

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
