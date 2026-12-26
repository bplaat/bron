# Plaat2FA Android App

A native offline-first Android 2FA app that can sync with a self-hosted [Plaat2FA](../../web/plaat2fa) server.

## Install the app

Download the latest `apk` file from the [releases](https://github.com/bplaat/bron/releases?q=Plaat2FA+apk&expanded=true) of this app.

<a href="https://github.com/bplaat/bron/releases?q=Plaat2FA+apk&expanded=true"><img alt="Direct apk download" src="../../../docs/images/direct-apk-download.png" width="200"></a>

## Features

- TOTP, HOTP and Steam Guard codes with SHA-1, SHA-256 and SHA-512 support, generated on the device
- Live codes with a countdown ring, tap an account to copy its code
- Add accounts by scanning a QR code with the camera or by entering a setup key
- Edit, delete and reorder accounts, with groups, search and custom icons
- Import [2FAuth](https://github.com/Bubka/2FAuth) backups, Google Authenticator export QR codes and otpauth link lists
- Export to a 2FAuth compatible JSON backup or an otpauth link list
- Optional two-way sync with a Plaat2FA server in Settings
- Vault encrypted with a key in the Android Keystore, optional app lock and no screenshots

## Offline and sync

All accounts and groups live in an encrypted vault on the device, so the app works fully without a server. When you
connect a Plaat2FA server in Settings, the app syncs on start, on pull to refresh and after every change. Changes made
offline are kept and sent with the next sync.

The sync is a two-way merge: for each account and group the newest change wins, and deletions are synced as well. HOTP
counters are increased on the device and synced like any other change.

## Native code

The code generation from the [otp](../../../lib/crypto/otp) crate, the imports and exports from the
[plaat2fa-shared](../../web/plaat2fa-shared) crate and the QR code decoder are Rust code, called over JNI from the
`native` crate that bob builds for every Android ABI.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://bplaat.nl/)

Licensed under the [MIT](../../../LICENSE) license.
