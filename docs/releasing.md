# Releasing

Every Android app and Docker web app is released as a GitHub release of this repo. The release notes come from the `CHANGELOG.md` of the app, which is only written when a release is made.

## Changelogs

Each app has a `CHANGELOG.md` next to its `bob.toml` or `Cargo.toml`, in the [Keep a Changelog](https://keepachangelog.com/) style, just like [simple-useragent](../lib/net/simple-useragent/CHANGELOG.md). Don't touch the changelog when changing an app: `[Unreleased]` always keeps its `_Placeholder_`. The section of a version is written from the commits when its release is made, with `Added`, `Changed`, `Removed` and `Fixed` sections, as short sentences that say what changed for the user of the app.

The changelogs go back to the very first version of each app, also from before the apps moved into this monorepo. Older versions link to the code of the commit that set their version, because they never had a release here.

## Making a release

1. Raise the version in the `bob.toml` or `Cargo.toml` of the app
2. Look through the commits of the app since its previous release, write their changes in a new section for that version below `[Unreleased]`, dated today, and add its link at the bottom
3. Commit and push it
4. Start the `android-release` or `web-docker-release` workflow for the app

The workflow builds the app and creates its tag and release, with the changelog section of that version as release notes. `cargo xtask release-notes <folder>` prints those notes, and a test fails the CI when an app in these workflows has no changelog, or no section for its current version.

- An Android release has the signed `.apk` file, signed with the `<APP>_KEYSTORE` secret
- BassieMusic and PlaatPlaces are also released on Google Play: the workflow uploads their App Bundle and rolls it out to everyone on the production track, with the changelog lines that fit in Play's 500 characters as release notes. `cargo xtask play-release-notes <folder>` prints them. It logs in with the service account key in the `PLAY_SERVICE_ACCOUNT` secret, the account only has release and store listing rights in Play Console
- A web release pushes the `ghcr.io/bplaat/<app>:<version>` and `latest` images for `linux/amd64` and `linux/arm64`

## Tags

An app is released with a `<app>/v<version>` tag. When an app has variants for more platforms, the web app keeps the clean name and the others get the platform as suffix:

- Web: `<app>/v<version>`
- Android: `<app>-android/v<version>`
- Desktop: `<app>-desktop/v<version>`, desktop apps are not released yet

`cargo xtask release-android` adds the suffix when `apps/web/<app>` has a `Dockerfile`, and then also adds `Android` to the title of the release. The link of the update alert in the Android app and the links in its changelog must use the same tag.

## Bible app

The Bible app is released locally instead, signed with the `keystore.jks` in its folder, because its assets are not public:

```sh
cargo xtask release-android bible
```

<a href="../README.md">&lt;&lt; Go back to the README</a>
