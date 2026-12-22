CREATE TABLE users(
    id BLOB PRIMARY KEY,
    username TEXT NOT NULL UNIQUE COLLATE NOCASE,
    email TEXT NOT NULL UNIQUE COLLATE NOCASE,
    -- Set when the user opened a verification link sent to the current email
    email_verified_at INTEGER,
    name TEXT NOT NULL,
    password TEXT NOT NULL,
    -- Stable OIDC subject, the id for new users, imported users keep the one of their old provider
    subject TEXT NOT NULL UNIQUE,
    role INTEGER NOT NULL,
    active INTEGER NOT NULL,
    theme INTEGER NOT NULL,
    language TEXT NOT NULL,
    totp_secret TEXT,
    -- Last accepted TOTP time step, so a code can't be used twice
    totp_last_step INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE TABLE recovery_codes(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    code_hash TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

CREATE INDEX recovery_codes_user_id ON recovery_codes(user_id);

-- Links that verify an email address, only for the address they were sent to
CREATE TABLE email_verifications(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    email TEXT NOT NULL COLLATE NOCASE,
    token_hash TEXT NOT NULL UNIQUE,
    expires_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

CREATE INDEX email_verifications_user_id ON email_verifications(user_id);

CREATE TABLE groups(
    id BLOB PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE TABLE group_users(
    group_id BLOB NOT NULL,
    user_id BLOB NOT NULL,
    PRIMARY KEY (group_id, user_id),
    FOREIGN KEY (group_id) REFERENCES groups(id) ON DELETE CASCADE,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

CREATE INDEX group_users_user_id ON group_users(user_id);

CREATE TABLE sessions(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    ip_address TEXT NOT NULL,
    client_name TEXT,
    client_version TEXT,
    client_os TEXT,
    mfa INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

CREATE INDEX sessions_user_id ON sessions(user_id);

CREATE TABLE apps(
    id BLOB PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    kind INTEGER NOT NULL,
    launch_url TEXT,
    category TEXT,
    icon BLOB,
    -- OIDC clients
    client_id TEXT UNIQUE,
    client_secret_hash TEXT,
    redirect_uris TEXT NOT NULL,
    subject_mode INTEGER NOT NULL,
    -- Forward auth apps
    host TEXT UNIQUE COLLATE NOCASE,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

-- Who may use an app: only the bound groups and users, an app without bindings is closed
CREATE TABLE app_bindings(
    app_id BLOB NOT NULL,
    group_id BLOB,
    user_id BLOB,
    CHECK ((group_id IS NULL) != (user_id IS NULL)),
    UNIQUE (app_id, group_id, user_id),
    FOREIGN KEY (app_id) REFERENCES apps(id) ON DELETE CASCADE,
    FOREIGN KEY (group_id) REFERENCES groups(id) ON DELETE CASCADE,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

-- One-time codes of OIDC authorizations and forward auth logins
CREATE TABLE auth_codes(
    id BLOB PRIMARY KEY,
    code_hash TEXT NOT NULL UNIQUE,
    app_id BLOB NOT NULL,
    user_id BLOB NOT NULL,
    session_id BLOB NOT NULL,
    redirect_uri TEXT NOT NULL,
    scope TEXT NOT NULL,
    nonce TEXT,
    code_challenge TEXT,
    auth_time INTEGER NOT NULL,
    mfa INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (app_id) REFERENCES apps(id) ON DELETE CASCADE,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
    FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
) STRICT;

-- Access and refresh tokens, a grant is the authorization code that started their family
CREATE TABLE tokens(
    id BLOB PRIMARY KEY,
    token_hash TEXT NOT NULL UNIQUE,
    kind INTEGER NOT NULL,
    grant_id BLOB NOT NULL,
    app_id BLOB NOT NULL,
    user_id BLOB NOT NULL,
    scope TEXT NOT NULL,
    auth_time INTEGER NOT NULL,
    mfa INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    -- Set when a refresh token is rotated, using it again revokes its whole grant
    used_at INTEGER,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (app_id) REFERENCES apps(id) ON DELETE CASCADE,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

CREATE INDEX tokens_grant_id ON tokens(grant_id);
CREATE INDEX tokens_user_id ON tokens(user_id);

-- Forward auth sessions on a protected host, they end with the browser session
CREATE TABLE proxy_sessions(
    id BLOB PRIMARY KEY,
    token_hash TEXT NOT NULL UNIQUE,
    app_id BLOB NOT NULL,
    user_id BLOB NOT NULL,
    session_id BLOB NOT NULL,
    expires_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (app_id) REFERENCES apps(id) ON DELETE CASCADE,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
    FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
) STRICT;

CREATE TABLE signing_keys(
    id TEXT PRIMARY KEY,
    private_key BLOB NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE events(
    id BLOB PRIMARY KEY,
    kind INTEGER NOT NULL,
    user_id BLOB,
    app_id BLOB,
    ip_address TEXT NOT NULL,
    detail TEXT,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE SET NULL,
    FOREIGN KEY (app_id) REFERENCES apps(id) ON DELETE SET NULL
) STRICT;

CREATE INDEX events_created_at ON events(created_at);
