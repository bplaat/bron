# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

### Added

- Add an `api` command that sends requests to the API as an admin, for agents and scripts.
- Show the arguments and options of each command with `help <command>`.
- Add note colors, a quick note composer, checklists that can be checked on the note card, a list view and undo after archiving or trashing a note.
- Add Drop, which sends files and texts to your other devices or to other users, with Firebase push notifications.
- Hand OIDC logins over to the new Android app.
- Add a two-way sync endpoint for offline clients like the Android app, which also syncs deletions.

### Changed

- Show the note cards in columns in reading order, with the actions always visible on touch screens.

### Fixed

- Skip Dutch name particles like "van der" and "vd" in avatar initials, so Bastiaan van der Plaat gives BP.
- Finish an OIDC login also when the browser is already logged in.
- Unpin a note when it is archived, so it no longer shows on both the notes and the archive page.
- Move a pinned or unpinned note to the top of its section.
- Show the title of a note with a heading only once on its card.
- Keep the checkboxes of Google Keep checklists when a note is edited in the rich editor.
- Sort notes that are changed in the app the same as the server, newest first.

## [0.3.0] - 2026-12-31

### Added

- Listen on IPv6 as well as IPv4, and rate limit IPv6 clients per network.
- Answer HEAD requests.
- Set the log level with the `RUST_LOG` option.

### Changed

- Keep sessions for 6 months and check OIDC sessions with the provider every day, which applies role changes and ends the session when the access is taken away.
- Seed the admin with a random password that is logged once, instead of `Password123!`.
- Log failed logins, refused rate limits, ended sessions and the status of each request.

### Fixed

- Parse requests by the HTTP/1.1 rules and stop slow requests after a minute.
- Read the `.env` file only from the working directory.

## [0.2.0] - 2026-12-23

### Added

- Add OpenID Connect login that creates an account on the first login and syncs the admin role from a group.
- Add a password reset by mail.
- Add the `ADMIN_EMAIL`, `ADMIN_PASSWORD` and `ADMIN_SEED` options to configure or skip the seeded admin account.
- Let admins log in as another user.
- Import Google Keep checklists and trashed notes.
- Add a web manifest, a new squircle app icon and more icon sizes.
- Leave the note editor with Shift+Tab and use the rich editor toolbar with the keyboard.
- Add a robots.txt file and serve Swagger UI without external resources.

### Changed

- Restyle the web app with its own stylesheet and the shared PlaatUI components instead of Tailwind.
- Rework the REST API, see the updated `openapi.yaml`.
- Follow the browser language by default.
- Expire sessions after 3 months, extend them while in use, keep revoked sessions as history and revoke all sessions when a password is changed.
- Store session tokens hashed, so everybody has to log in once again.
- Download the DB-IP location database on startup and look up session locations only in that local database.
- Use full-text search for sessions and store data in a `/data` volume in the Docker image.

### Fixed

- Rate limit logins, mask the login timing of unknown accounts, zeroize passwords and send security headers.
- Limit the length of note titles and bodies and sanitize search queries.
- Do not crash on an invalid bearer token or UUID.
- Tell when saving fails, keep edits made while a note is created and keep typed text that looks like HTML in the rich editor.
- Show the last name initial of Dutch names with particles correctly.
- Name the form fields and announce errors for screen readers.

## [0.1.3] - 2026-03-05

### Added

- Add full-text search for notes and users.
- Publish the Docker image also with the `latest` tag.
- Add Watchtower to the Docker Compose example.

## [0.1.2] - 2026-03-02

### Added

- Add reordering of notes by dragging.
- Add a search form.
- Add an endpoint to clear the trash.
- Show validation errors in forms.

### Fixed

- Fix the pagination and reordering of notes.
- Always scroll the page body.

## [0.1.1] - 2026-03-01

### Added

- Add a Markdown rich text editor.
- Add a Google Keep Takeout import to the web app.

### Changed

- Show the IP location of sessions behind a proxy.
- Show more notes per page.
- Improve the styling and layout.

### Fixed

- Fix updating a user with the same email.
- Fix the error messages when editing notes.
- Add the missing icon to the delete button of the confirmation dialog.

## [0.1.0] - 2026-03-01

_Initial release_

[Unreleased]: https://github.com/bplaat/bron/compare/plaatnotes%2Fv0.3.0...HEAD
[0.3.0]: https://github.com/bplaat/bron/releases/tag/plaatnotes%2Fv0.3.0
[0.2.0]: https://github.com/bplaat/bron/releases/tag/plaatnotes%2Fv0.2.0
[0.1.3]: https://github.com/bplaat/bron/releases/tag/plaatnotes%2Fv0.1.3
[0.1.2]: https://github.com/bplaat/bron/releases/tag/plaatnotes%2Fv0.1.2
[0.1.1]: https://github.com/bplaat/bron/releases/tag/plaatnotes%2Fv0.1.1
[0.1.0]: https://github.com/bplaat/bron/releases/tag/plaatnotes%2Fv0.1.0
