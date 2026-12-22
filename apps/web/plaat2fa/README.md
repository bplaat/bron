# Plaat2FA

A self-hosted two-factor authentication (2FA) web app for all your one-time codes, inspired by
[2FAuth](https://github.com/Bubka/2FAuth).

## Features

- Simple self-hosted in lightweight Docker container
- TOTP, HOTP and Steam Guard codes with SHA-1, SHA-256 and SHA-512 support
- Live codes generated in the browser with a countdown ring and click to copy
- Add accounts by camera QR scan, QR screenshot upload, otpauth link or manually, with a live preview
- Account icons, groups, search, drag and drop reordering and a hide codes mode
- Mass import from 2FAuth backups, Google Authenticator export QR codes and otpauth link lists, with a preview that flags accounts you already have
- Export to a 2FAuth compatible JSON backup or an otpauth link list
- Multiple users support with user management
- Email and password and/or OpenID Connect (OIDC) login
- Offline-first native Android app with two-way sync, see [apps/android/plaat2fa](../../android/plaat2fa)

## Imports and exports

The importer in Settings > Imports reads these formats from a file, pasted text or scanned QR codes:

| Format               | Notes                                                                   |
| -------------------- | ----------------------------------------------------------------------- |
| 2FAuth JSON          | Both the full export (with icons) and the otpauth export                |
| Google Authenticator | `otpauth-migration://` links from scanned export QR codes, one per line |
| otpauth links        | One `otpauth://` link per line, as many apps export                     |

Settings > Exports downloads a 2FAuth compatible JSON backup with icons, which 2FAuth and Plaat2FA
can import again, or a plain list of otpauth links.

Exports contain all secrets in plain text. The secrets are also stored unencrypted in the SQLite
database in `DATA_PATH`, so keep that volume and its backups safe.

The `import` command imports a backup file for a user from the command line:

```sh
plaat2fa import backup.json --email user@example.com
```

## Sync

Clients like the Android app keep their own copy of the accounts and groups and merge their changes with
`POST /api/users/{userId}/sync`. The client sends the records it changed and deleted since its last sync, the
server keeps the change with the newest update time and returns everything that changed on the server since then.
Deletions are kept as tombstones, so they also reach clients that were offline. See `openapi.yaml` for the details.

## Login methods

`AUTH_METHODS` is a comma separated list of login methods: `password` (default), `oidc` or
`password,oidc`. OIDC login uses the Authorization Code flow with PKCE and a confidential client, and
needs these environment variables:

- `SERVER_ORIGIN`: public origin of Plaat2FA, e.g. `https://2fa.example.com`
- `OIDC_ISSUER`: issuer URL of the provider, e.g. `https://auth.example.com/application/o/plaat2fa/`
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

The Android app logs in with OIDC in the browser and needs no extra provider settings. It starts the
login with a PKCE style `appChallenge`, the callback page hands the finished login over to the app
with a one-time `appCode`, and the app collects it with its code verifier within 5 minutes. Another
app that catches the link to the app can't collect the login without that verifier.

In [Authentik](https://goauthentik.io/) create an OAuth2/OpenID Provider with client type
_Confidential_, redirect URI `{SERVER_ORIGIN}/auth/callback` and the `openid`, `email` and `profile`
scopes. The default email scope mapping returns `email_verified: false`, so use a mapping that returns
`email_verified: true`, and only when users can't change their own email. The default profile scope
mapping already sends the `groups` claim.

## IP Geolocation Database

Plaat2FA resolves visitor IPs to city/country with a local [DB-IP City Lite](https://db-ip.com/db/download/ip-to-city-lite) database. On first startup it downloads the current month's database to `DATA_PATH`; if that fails, sessions are saved without an IP location.

When Plaat2FA runs behind a reverse proxy, set `TRUSTED_PROXIES` to a comma-separated list of
proxy IP addresses. Forwarded client IP headers are ignored unless the direct connection comes from
one of these addresses.

## Docker image

Example command to build the Docker image for Plaat2FA locally (from the root of the repository):

```sh
docker build --platform linux/amd64,linux/arm64 --tag ghcr.io/bplaat/plaat2fa:latest --file apps/web/plaat2fa/Dockerfile .
```

## License

Copyright © 2025-2026 [Bastiaan van der Plaat](https://bplaat.nl/)

Licensed under the [MIT](../../../LICENSE) license.
