-- MARK: Auth
CREATE TABLE users(
    id BLOB PRIMARY KEY,
    first_name TEXT NOT NULL,
    last_name TEXT NOT NULL,
    email TEXT NOT NULL UNIQUE,
    password TEXT NOT NULL,
    theme INTEGER NOT NULL,
    language TEXT NOT NULL,
    role INTEGER NOT NULL,
    oidc_subject TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE UNIQUE INDEX users_oidc_subject ON users(oidc_subject);

CREATE TABLE sessions(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    ip_address TEXT NOT NULL,
    ip_latitude REAL,
    ip_longitude REAL,
    ip_country TEXT,
    ip_city TEXT,
    client_name TEXT,
    client_version TEXT,
    client_os TEXT,
    oidc_refresh_token TEXT,
    oidc_checked_at INTEGER,
    expires_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

-- Links that set a new password, sent to the email of the user
CREATE TABLE password_resets(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    expires_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

CREATE INDEX password_resets_user_id ON password_resets(user_id);

-- bsql:create_fts5_table users, first_name, last_name, email
-- bsql:create_fts5_table sessions, ip_address, ip_country, ip_city, client_name, client_os

-- The tables of the shared library do not know the users
CREATE TRIGGER users_delete_data AFTER DELETE ON users BEGIN
    DELETE FROM likes WHERE user_id = old.id;
    DELETE FROM plays WHERE user_id = old.id;
    DELETE FROM playlists WHERE user_id = old.id;
    DELETE FROM deletions WHERE user_id = old.id;
END;
