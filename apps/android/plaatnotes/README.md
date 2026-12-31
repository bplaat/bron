# PlaatNotes Android App

A native offline-first Android notes app that can sync with a self-hosted [PlaatNotes](../../web/plaatnotes) server,
with Drop to send files and texts between your devices.

## Install the app

Download the latest `apk` file from the [releases](https://github.com/bplaat/bron/releases?q=PlaatNotes+apk&expanded=true) of this app.

<a href="https://github.com/bplaat/bron/releases?q=PlaatNotes+apk&expanded=true"><img alt="Direct apk download" src="../../../docs/images/direct-apk-download.png" width="200"></a>

## Features

- Google Keep style notes in a grid or list, with pinned notes first
- Note colors, checklists that can be checked on the note card, search, archive and trash with undo
- Notes are saved on the device while you type, the app works fully without a server
- Optional two-way sync with a PlaatNotes server in Settings
- Save a text from another app as note with the share menu
- Drop: when logged in, send files and texts to your other devices or to another PlaatNotes user, also from the share menu of any app
- Push notifications for received drops
- Email and password or OpenID Connect (OIDC) login, light and dark theme, English and Dutch

## Offline and sync

All notes live in a file of the app on the device, so the app works fully without a server. When you log in to a
PlaatNotes server in Settings, the app syncs on start, on pull to refresh and after every change. Changes made offline
are kept and sent with the next sync. Logging out keeps the notes on the device and on the server.

The sync is a two-way merge: for each note the newest change wins and deletions are synced as well. The server orders
the notes, so a note that is moved on the web shows in the same place in the app.

## Push notifications

Push notifications use [Firebase Cloud Messaging](https://firebase.google.com/docs/cloud-messaging). Copy
`.env.example` to `.env` and fill in the values from the `google-services.json` of the Android app of the Firebase
project, else the app is built without push notifications. The server needs the service account of the same project,
see the [server README](../../web/plaatnotes/README.md#drop-and-push-notifications).

## Native code

Unlike [Plaat2FA](../plaat2fa), this app has no Rust code: notes need no code generation, imports or QR decoding,
and the sync merge is the same small Java code as the Plaat2FA vault, so there is no logic that is worth sharing over
JNI.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://bplaat.nl/)

Licensed under the [MIT](../../../LICENSE) license.
