# PlaatNotes

A self-hosted note-taking web app with rich Markdown support.

## Features

- Simple self-hosted in lightweight Docker container
- Rich markdown editor support
- Notes search, reordering and archiving
- Multiple users support with user management
- Email and password and/or OpenID Connect (OIDC) login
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

## IP Geolocation Database

PlaatNotes resolves visitor IPs to city/country with a local [DB-IP City Lite](https://db-ip.com/db/download/ip-to-city-lite) database. On first startup it downloads the current month's database to `DATA_PATH`; if that fails, sessions are saved without an IP location.

When PlaatNotes runs behind a reverse proxy, set `TRUSTED_PROXIES` to a comma-separated list of
proxy IP addresses. Forwarded client IP headers are ignored unless the direct connection comes from
one of these addresses.

## Docker image

Example command to build the Docker image for PlaatNotes locally (from the root of the repository):

```sh
docker build --platform linux/amd64,linux/arm64 --tag ghcr.io/bplaat/plaatnotes:latest --file apps/web/plaatnotes/Dockerfile .
```

## Screenshot

![PlaatNotes Screenshot](docs/images/screenshot.png)

## License

Copyright © 2025-2026 [Bastiaan van der Plaat](https://bplaat.nl/)

Licensed under the [MIT](../../../LICENSE) license.
