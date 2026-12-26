# PlaatAuth

A minimal self-hosted OpenID Connect provider and Traefik forward auth server, one small login for all the apps
on your home server.

## Features

- Simple self-hosted in a lightweight Docker container with one SQLite database
- OpenID Connect provider with the Authorization Code flow, PKCE, refresh tokens, userinfo, revocation and logout
- Traefik forward auth for apps without their own login, with user headers for the app
- Users, groups and per app access by group or user, apps are closed until access is given
- Two-factor authentication with TOTP and recovery codes
- Email verification with Resend or SMTP, the `email_verified` claim is only true for verified addresses
- Password reset by mail for users with a verified email
- Every user gets an apps page, account settings, sessions and connected apps to sign out of an app, a sign-in lasts 6 months
- Separate admin pages for users, groups, apps and the audit log
- Audit log of logins, failures and app access
- Import from Authentik, with users keeping their passwords and TOTP devices

## Configuration

| Variable          | Description                                                                                                    |
| ----------------- | -------------------------------------------------------------------------------------------------------------- |
| `SERVER_ORIGIN`   | Required, the public origin, e.g. `https://auth.example.com`. Cookies are only `Secure` with an `https` origin |
| `SERVER_PORT`     | HTTP port (default `8080`)                                                                                     |
| `RUST_LOG`        | Log level: `error`, `warn`, `info` (default), `debug` or `trace`                                               |
| `DATA_PATH`       | Directory of the SQLite database (default `.`, `/data` in Docker)                                              |
| `TRUSTED_PROXIES` | Comma separated IP addresses of reverse proxies, whose `X-Forwarded-*` headers are trusted                     |
| `ADMIN_USERNAME`  | Username of the admin created on first start (default `admin`)                                                 |
| `ADMIN_EMAIL`     | Email of the admin created on first start (default `{ADMIN_USERNAME}@localhost`)                               |
| `ADMIN_PASSWORD`  | Password of the admin created on first start, without it a random password is logged once                      |
| `MAIL_FROM`       | Sender address of mails, e.g. `auth@example.com`, required to send mail                                        |
| `RESEND_API_KEY`  | Send mail with the [Resend](https://resend.com/) API, `MAIL_FROM` must be on a domain verified in Resend       |
| `SMTP_HOST`       | Send mail with SMTP instead, set either this or `RESEND_API_KEY`                                               |
| `SMTP_SECURITY`   | `starttls` (default), `tls` or `none`. `none` is only for a relay on the same host or network                  |
| `SMTP_PORT`       | SMTP port (default `587` for `starttls`, `465` for `tls` and `25` for `none`)                                  |
| `SMTP_USERNAME`   | Login of the SMTP server, only sent over TLS so it needs `starttls` or `tls`                                   |
| `SMTP_PASSWORD`   | Password of the SMTP login                                                                                     |

## Email verification

Users verify their email with a link that is valid for 24 hours, from Settings > Account. A user changing their
email gets a link at the new address, which only replaces the current one once the link is opened, so apps never get
an address the user doesn't own. Without mail only admins change addresses, they can also mark an address as
verified, and new users or addresses an admin sets get a link right away when mail is set up. A link works without
a session, its token is in the URL fragment so it never shows up in server logs.

Mails are plain text and sent with the [Resend](https://resend.com/) API or with SMTP: `STARTTLS`, implicit TLS
or, for a relay on the same host or network, without TLS. Without either mail is off and admins mark addresses as
verified. Home connections often can't send on port 25, so use Resend, the submission server of a mail provider on
port 587 or 465, or a relay with a smarthost.

## Password reset

When mail is set up the login page has a _Forgot password?_ link. Only active users with a verified email get a reset
link, it is valid for 1 hour and works once. A reset ends all sessions and revokes all tokens of the user, and a second
factor is still needed to log in afterwards.

## OpenID Connect

Create an app of the kind _OpenID Connect_ in Manage apps and give groups or users access. The client ID and client
secret are shown once after saving, a new secret can be made later. The issuer is `SERVER_ORIGIN` for all apps, so
clients only need it and their credentials:

| Endpoint      | Path                                |
| ------------- | ----------------------------------- |
| Discovery     | `/.well-known/openid-configuration` |
| Authorization | `/oauth/authorize`                  |
| Token         | `/oauth/token`                      |
| Userinfo      | `/oauth/userinfo`                   |
| Revocation    | `/oauth/revoke`                     |
| JWKS          | `/oauth/jwks`                       |
| End session   | `/oauth/logout`                     |

- Redirect URIs are matched exactly, custom schemes like `app.immich:///oauth-callback` are allowed for native apps
- Only the `code` response type and the `S256` PKCE method are supported, public clients must use PKCE
- Clients authenticate with `client_secret_basic` or `client_secret_post`
- Scopes: `openid`, `profile` (`name`, `preferred_username`, `groups`), `email` (`email`, `email_verified`),
  `groups` (`groups`, for apps that don't want the profile) and `offline_access` for a refresh token
- The subject is a stable user id, or the username for apps that link accounts by username. In those apps a renamed
  user loses its account, and a new user with an old username gets the account of the old user
- Access tokens are valid for 1 hour, refresh tokens for 6 months and rotate on every use. Reusing an authorization
  code or refresh token revokes all tokens of its login, and tokens stop working when the user loses access
- ID tokens are signed with RS256, `prompt=none`, `prompt=login` and `max_age` are supported
- Logout finds the app by `client_id` or `id_token_hint` and only returns to an origin of its redirect URIs

## Forward auth

Apps of the kind _Forward auth_ protect a host behind Traefik. Add the middleware to Traefik and to the router of
the app, and add the IP address of Traefik to `TRUSTED_PROXIES`:

```yaml
labels:
    - traefik.http.middlewares.plaatauth.forwardauth.address=http://plaatauth:8080/forward-auth/traefik
    - traefik.http.middlewares.plaatauth.forwardauth.authResponseHeaders=X-PlaatAuth-Username,X-PlaatAuth-Email,X-PlaatAuth-Name,X-PlaatAuth-Groups
```

Users without a session on the host are sent to log in at PlaatAuth and come back with a one-time code, which
`/.plaatauth/callback` on the host exchanges for a host-only session cookie. A state cookie on the host ties the code
to the browser that started the login, so a callback link from somebody else doesn't work. `/.plaatauth/logout` on
the host ends that session. Access is checked on every request, and the session ends with the PlaatAuth session it
came from. The app gets the user in the `X-PlaatAuth-*` headers, which replace any headers the browser sent with
those names. Routes of the host that skip the middleware, like an API with its own login, must strip those headers
themselves:

```yaml
labels:
    - traefik.http.middlewares.plaatauth-strip.headers.customrequestheaders.X-PlaatAuth-Username=
    - traefik.http.middlewares.plaatauth-strip.headers.customrequestheaders.X-PlaatAuth-Email=
    - traefik.http.middlewares.plaatauth-strip.headers.customrequestheaders.X-PlaatAuth-Name=
    - traefik.http.middlewares.plaatauth-strip.headers.customrequestheaders.X-PlaatAuth-Groups=
```

## Import from Authentik

An [Authentik](https://goauthentik.io/) install can be imported into a new and empty database:

1. Export Authentik with the [export script](docs/authentik-export.py), it writes `/tmp/plaatauth-export.json` in
   the container:

    ```sh
    docker exec -i authentik-server ak shell < docs/authentik-export.py
    docker cp authentik-server:/tmp/plaatauth-export.json .
    ```

2. Import it:

    ```sh
    plaatauth import-authentik plaatauth-export.json
    ```

Users keep their passwords, subjects and TOTP devices, groups their members and apps their slugs, client
credentials, redirect URIs, subject modes and access. Apps that Authentik left open to everyone are given to all
imported users. Clients need the new issuer `SERVER_ORIGIN`, forward auth apps the new middleware and apps reading
`X-authentik-*` headers the `X-PlaatAuth-*` names. The export contains password hashes and secrets, delete it after
the import.

## Signing keys

The RSA signing key is created on first start and stored in the database. `plaatauth rotate-key` adds a new key that
is used after a restart, the previous key stays in the JWKS so tokens signed with it can still be checked.

> [!NOTE]
> The RSA signing uses [graviola](https://github.com/ctz/graviola), which needs a CPU with AES, PCLMULQDQ, BMI1/2,
> ADX and AVX2 (x86_64) or AES, PMULL, SHA2 and NEON (aarch64).

## Command line

`plaatauth help` lists the commands and `plaatauth help <command>` shows the arguments and options of
a command. Without a command it runs `serve`, which starts the server.

The `api` command sends a request to the API as an admin, so agents and scripts can do everything
the admin pages can. It runs next to the server, with the same database, and prints the JSON of the
response. The endpoints are described in [openapi.yaml](openapi.yaml). The request uses a session of
the first admin, or of the admin of `--as <email>`, that is removed afterwards. A body of `@<file>`
is read from that file and `-` from stdin. The command fails when the response is an error.

```sh
docker exec plaatauth /app/plaatauth api GET /api/admin/apps
docker exec plaatauth /app/plaatauth api POST /api/admin/apps '{"slug": "music", "name": "Music",
    "kind": "oidc", "publicClient": false, "redirectUris": ["https://music.example.com/auth/callback"],
    "subjectMode": "user_id", "groupIds": [], "userIds": []}'
docker exec plaatauth /app/plaatauth api POST /api/admin/apps/<app-id>/secret
```

## Docker image

Every release publishes the `ghcr.io/bplaat/plaatauth:<version>` and `ghcr.io/bplaat/plaatauth:latest` images on the [GitHub Container Registry](https://github.com/bplaat/bron/pkgs/container/plaatauth), see the [releases](https://github.com/bplaat/bron/releases?q=plaatauth&expanded=true) for the changes of each version.

Example command to build the Docker image for PlaatAuth locally (from the root of the repository):

```sh
docker build --platform linux/amd64,linux/arm64 --tag ghcr.io/bplaat/plaatauth:latest --file apps/web/plaatauth/Dockerfile .
```

## License

Copyright © 2026 [Bastiaan van der Plaat](https://bplaat.nl/)

Licensed under the [MIT](../../../LICENSE) license.
