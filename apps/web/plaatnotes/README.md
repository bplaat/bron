# PlaatNotes

A self-hosted note-taking web app with rich Markdown support.

## Features

- Simple self-hosted in lightweight Docker container
- Rich markdown editor support with checklists
- Google Keep style notes: quick note composer, note colors, pinning, a grid or list view and undo
- Notes search, reordering and archiving
- Drop: send files and texts to your other devices or to other users, like AirDrop
- Offline-first native [Android app](../../android/plaatnotes) that syncs with the server, with Drop as share target
- Multiple users support with user management
- Email and password and/or OpenID Connect (OIDC) login
- Password reset by mail
- Google Keep Takeout import support

## Login methods

`AUTH_METHODS` is a comma separated list of login methods: `password` (default), `oidc` or
`password,oidc`. OIDC login uses the Authorization Code flow with PKCE and a confidential client, and
needs these environment variables:

- `SERVER_ORIGIN`: public origin of PlaatNotes, e.g. `https://notes.example.com`
- `OIDC_ISSUER`: issuer URL of the provider, e.g. `https://auth.example.com/application/o/plaatnotes/`
- `OIDC_CLIENT_ID` and `OIDC_CLIENT_SECRET`: the client credentials
- `OIDC_NAME`: provider name on the login button (default `SSO`)
- `OIDC_ADMIN_GROUP`: provider group whose members are admins, e.g. `admins` (default unset)

On first OIDC login an account is linked by its email, so the seeded `ADMIN_EMAIL` account becomes
the OIDC admin. Other identities get a new account on first login, so access is managed in the
provider. Without password login the seeded admin only gets a password when `ADMIN_PASSWORD`
is set. Linking and registering require the provider to mark the email as verified. Accounts
created without a password can only log in with OIDC.

When `OIDC_ADMIN_GROUP` is set, every OIDC login sets the role from the `groups` claim: members of
the group become admin, others become normal users and lose their sessions when demoted. The roles
of linked users can then only be changed in the provider. When the provider sends no `groups` claim
the role is left unchanged. The group name must match exactly, otherwise every admin is demoted.
Set `ADMIN_SEED=false` to skip creating the `ADMIN_EMAIL` admin account on first start, so all
admins come from the group.

In [Authentik](https://goauthentik.io/) create an OAuth2/OpenID Provider with client type
_Confidential_, redirect URI `{SERVER_ORIGIN}/auth/callback` and the `openid`, `email` and `profile`
scopes. The default email scope mapping returns `email_verified: false`, so use a mapping that returns
`email_verified: true`, and only when users can't change their own email. The default profile scope
mapping already sends the `groups` claim.

## Mail and password reset

PlaatNotes can mail its users with the [Resend](https://resend.com/) API or an SMTP server, for password resets. Mail needs
`SERVER_ORIGIN` for its links, and is off until these environment variables are set:

- `MAIL_FROM`: sender address, e.g. `notes@example.com`
- `RESEND_API_KEY`: API key of Resend, `MAIL_FROM` must be on a domain verified in Resend
- `SMTP_HOST`: SMTP server, set either this or `RESEND_API_KEY`
- `SMTP_SECURITY`: `starttls` (default), `tls` or `none`. `none` is only for a relay on the same host or network
- `SMTP_PORT`: SMTP port (default `587` for `starttls`, `465` for `tls` and `25` for `none`)
- `SMTP_USERNAME` and `SMTP_PASSWORD`: login of the SMTP server, needs `starttls` or `tls`

Users can reset their password by mail, set `PASSWORD_RESET=false` to turn that off. A reset link is valid for 1 hour, works once and ends all sessions of the user. Users who only log in with OIDC get no
link. Users need their current password to change their email.

## Drop and push notifications

Drop sends files and texts through the server to the devices of a user. Every browser and Android app
that opens Drop registers itself as device. Files are stored in `DATA_PATH/drops` and deleted after 7
days. A file can be at most 64 MiB, the files and texts a user sent may together be at most 1 GiB.

Devices get push notifications through [Firebase Cloud Messaging](https://firebase.google.com/docs/cloud-messaging)
when these environment variables are set, else they refresh Drop while it is open:

- `FIREBASE_CREDENTIALS`: the service account JSON of the Firebase project, or the path to that file. Create it in the
  Firebase console under _Project settings_ > _Service accounts_ > _Generate new private key_, and keep it secret
- `FIREBASE_WEB_CONFIG`: the public config JSON of the web app of the Firebase project, like
  `{"apiKey":"...","authDomain":"...","projectId":"...","storageBucket":"...","messagingSenderId":"...","appId":"..."}`.
  Add `"vapidKey":"..."` with the key pair under _Project settings_ > _Cloud Messaging_ > _Web Push certificates_ to
  use the own key of the project

## IP Geolocation Database

PlaatNotes resolves visitor IPs to city/country with a local [DB-IP City Lite](https://db-ip.com/db/download/ip-to-city-lite) database. On first startup it downloads the current month's database to `DATA_PATH`; if that fails, sessions are saved without an IP location.

When PlaatNotes runs behind a reverse proxy, set `TRUSTED_PROXIES` to a comma-separated list of
proxy IP addresses. Forwarded client IP headers are ignored unless the direct connection comes from
one of these addresses.

## Command line

`plaatnotes help` lists the commands and `plaatnotes help <command>` shows the arguments and options of
a command. Without a command it runs `serve`, which starts the server.

The `api` command sends a request to the API as an admin, so agents and scripts can do everything
the admin pages can. It runs next to the server, with the same database, and prints the JSON of the
response. The endpoints are described in [openapi.yaml](openapi.yaml). The request uses a session of
the first admin, or of the admin of `--as <email>`, that is removed afterwards. A body of `@<file>`
is read from that file and `-` from stdin. The command fails when the response is an error.

```sh
docker exec plaatnotes /app/plaatnotes api GET /api/users
docker exec plaatnotes /app/plaatnotes api DELETE /api/users/<user-id>
```

## Docker image

Every release publishes the `ghcr.io/bplaat/plaatnotes:<version>` and `ghcr.io/bplaat/plaatnotes:latest` images on the [GitHub Container Registry](https://github.com/bplaat/bron/pkgs/container/plaatnotes), see the [releases](https://github.com/bplaat/bron/releases?q=plaatnotes&expanded=true) for the changes of each version.

Example command to build the Docker image for PlaatNotes locally (from the root of the repository):

```sh
docker build --platform linux/amd64,linux/arm64 --tag ghcr.io/bplaat/plaatnotes:latest --file apps/web/plaatnotes/Dockerfile .
```

## Screenshot

![PlaatNotes Screenshot](docs/images/screenshot.png)

## License

Copyright © 2025-2026 [Bastiaan van der Plaat](https://bplaat.nl/)

Licensed under the [MIT](../../../LICENSE) license.
