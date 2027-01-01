# Small-Web-Framework Rust library

A small web framework made from [small-http](../small-http), [small-router](../small-router),
[bsql](../../data/bsql) and [validate](../../data/validate).

## Features

- Request helpers that parse and validate bodies and query strings, failing with a `400 Bad Request`
  and the validation report
- Handlers stop early with `?` on an `HttpError`, like `404 Not Found` or `403 Forbidden`
- Layers for request logging, security headers, CORS and CSRF
- Serves the embedded files of a single page app (`spa` feature)
- Opens the SQLite database, serves the router, also as a CGI script (`cgi` feature), and runs
  background tasks
- Sends plain text mails with the [Resend](https://resend.com/) API or over SMTP (`mail` feature)
- Pagination of list routes
- A command line made from commands, with their help and an `api` command
- User accounts (`auth` feature):
    - Email and password and/or OpenID Connect (OIDC) login, also for native apps
    - User management with a normal and an admin role
    - Sessions with their device and location, only the hashes of their tokens are stored. They
      last 6 months, sessions of OIDC logins are checked with the provider every day with its
      refresh token (`offline_access` scope), which applies its roles and ends sessions it ended.
      OIDC users without such a check, like password logins of linked users, get 2 weeks
    - Bearer tokens for API clients and an HttpOnly session cookie for web apps, which the login
      routes set when the request has the `X-Requested-With` header. Changing requests with the
      cookie need that header too, which other sites can't send
    - Rate limits for logins and password resets, per IPv4 address and IPv6 /64 network
    - Password reset links by mail
    - Mails about logins from new devices or countries
- Test users with sessions for the tests of apps (`test-utils` feature)

The accounts are for apps that log in their own users, with a password or with OIDC. An app that
only logs in through an external identity provider sets `AUTH_METHODS=oidc`.

Apps with their own user model, like an identity provider, turn off the default `auth` feature.
They then only get the tokens, the rate limiter and the password reset tokens of the
[`auth`](src/auth.rs) module.

## Getting Started

See the [persons API example](examples/persons-api) for a REST API without accounts and the
[blog API example](examples/blog-api) for a minimal API with users that log in with their password.

An app with accounts and notes:

```rs
use bsql::{Connection, run_migrations};
use rust_embed::Embed;
use small_web_framework::auth::{Auth, AuthOptions, HasAuth, policies};
use small_web_framework::prelude::*;

#[derive(Embed)]
#[folder = "$OUT_DIR/web"]
struct WebAssets;

const AUTH_OPTIONS: AuthOptions = AuthOptions {
    app_name: "Notes",
    oidc_login_cookie: Some("notes_oidc_login"),
    session_cookie: Some("notes_session"),
    app_logins: false,
    password_reset: true,
    login_alerts: true,
};

#[derive(Clone)]
struct Context {
    database: Connection,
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
    let origin = ctx.auth.server_origin.clone();
    RouterBuilder::with(ctx)
        .log_requests()
        .cors(origin)
        .security_headers()
        .auth_optional()
        .guest_routes()
        .spa::<WebAssets>()
        .auth_required()
        .user_routes()
        .get("/api/notes/:note_id", notes_show)
        .build()
}

fn notes_show(req: &Request, ctx: &Context) -> Result<Response> {
    let auth_user = ctx.auth.require_user()?; // 401 Unauthorized
    let note = find_note(req, ctx)?; // 400 Bad Request or 404 Not Found
    authorize(policies::can_show(auth_user, &note))?; // 403 Forbidden
    Ok(Response::with_json(note))
}

fn find_note(req: &Request, ctx: &Context) -> Result<Note> {
    let note_id = req.param::<Uuid>("note_id")?; // 400 Bad Request
    Ok(ctx
        .database
        .query::<Note>("SELECT * FROM notes WHERE id = ? LIMIT 1", note_id)?
        .next()
        .transpose()?
        .ok_or(HttpError::new(Status::NotFound))?) // 404 Not Found
}

fn main() {
    let database = small_web_framework::open_database("database.db").unwrap();
    run_migrations!(database, "src/migrations").unwrap();
    let ctx = Context {
        auth: Auth::from_env(AUTH_OPTIONS, database.clone(), "*".to_string()).unwrap(),
        database,
    };
    small_web_framework::serve(small_web_framework::bind(false), router(ctx));
}
```

Layers apply to the routes added after them, so the order of the router matters.

### Validation

`RequestExt` parses the body as the generated API type and validates it as the internal type, which
is made from it with `From`:

```rs
#[derive(Validate, FromStruct)]
#[from_struct(api::NoteBody, only_from)]
struct NoteBody {
    #[validate(length(min = 1, max = 128))]
    title: String,
}

fn notes_create(req: &Request, ctx: &Context) -> Result<Response> {
    let body: NoteBody = req.validated_body::<api::NoteBody, _>()?;
    let query = req.validated_query::<IndexQuery>()?;
    // ...
}
```

`field_error` and `validation_error` make the same `400 Bad Request` for checks in the handler.

## Database

The app owns the database, so add the `users`, `sessions` and `password_resets` tables to its
migrations. Copy them from [the migrations of the tests](src/auth/test_migrations). With the
`auth` feature off only `password_resets` is needed.

The app also documents the routes in its own `openapi.yaml`, with the bodies in
[src/auth/api.rs](src/auth/api.rs).

## Command line

The [`commands`](src/commands.rs) module makes the command line of an app with
[small-args](../../sys/small-args), from commands. Each command declares its arguments and options,
`commands::cli` parses them, prints the help of the app and of each command, and loads the `.env`
file and starts the logger before a command. An app keeps a command per file in `src/commands/`:

```rs
// src/commands/import.rs
pub(crate) fn command() -> Command {
    Command::new("import", "Import notes from a file")
        .arg("path", "File with the notes")
        .required_option("email", "email", "Email of the user to import the notes for")
        .run(|args| {
            let ctx = Context::from_env()?;
            imports::run(&ctx, args.value("path"), args.value("email"))
        })
}

// src/main.rs
fn main() -> ExitCode {
    commands::cli("notes", env!("CARGO_PKG_VERSION"))
        .commands([serve::command(), import::command(), api::command()])
        .run()
}
```

The first command runs without arguments. `commands::api` is the `api` command, which sends a
request to the API as an admin and prints the response, `commands::send_as_admin` sends it with a
short session of an admin for apps with accounts.

## Settings

| Variable          | Description                                                                           |
| ----------------- | ------------------------------------------------------------------------------------- |
| `SERVER_PORT`     | Port of the HTTP server (default `8080`)                                              |
| `RUST_LOG`        | Log level: `error`, `warn`, `info` (default), `debug` or `trace`                      |
| `AUTH_METHODS`    | Comma separated list of login methods: `password` (default), `oidc` or both           |
| `PASSWORD_RESET`  | Whether users can reset their password by mail, the default is up to the app          |
| `ADMIN_SEED`      | Whether to create an admin on first start (default `true`)                            |
| `ADMIN_EMAIL`     | Email of the admin created on first start (default `admin@example.com`)               |
| `ADMIN_PASSWORD`  | Password of the admin created on first start (default random, logged once)            |
| `TRUSTED_PROXIES` | Comma separated IP addresses of reverse proxies, whose forwarding headers are trusted |
| `OIDC_*`          | Issuer, client and admin group of the OIDC provider, see the README of the app        |

OIDC login needs an `oidc_login_cookie` in the `AuthOptions` of the app, apps without one only have
password login.

### Mail

The mailer is set up with these settings and sends mails in the background, `Mailer::outbox()` keeps
them for tests to check with `sent()`. Mail is off without `RESEND_API_KEY` or `SMTP_HOST`.

| Variable         | Description                                                                                   |
| ---------------- | --------------------------------------------------------------------------------------------- |
| `RESEND_API_KEY` | Send mail with Resend and this API key                                                        |
| `SMTP_HOST`      | Send mail with SMTP instead, set either this or `RESEND_API_KEY`                              |
| `SMTP_SECURITY`  | `starttls` (default), `tls` or `none`. `none` is only for a relay on the same host or network |
| `SMTP_PORT`      | SMTP port (default `587` for `starttls`, `465` for `tls` and `25` for `none`)                 |
| `SMTP_USERNAME`  | Login of the SMTP server, only sent over TLS so it needs `starttls` or `tls`                  |
| `SMTP_PASSWORD`  | Password of the SMTP login                                                                    |
| `MAIL_FROM`      | Address the mails are sent from, needed to send mail                                          |

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
