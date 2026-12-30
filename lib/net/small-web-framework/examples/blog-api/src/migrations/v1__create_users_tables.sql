CREATE TABLE users(
    id BLOB PRIMARY KEY,
    first_name TEXT NOT NULL,
    last_name TEXT NOT NULL,
    email TEXT NOT NULL UNIQUE,
    password TEXT NOT NULL,
    theme INTEGER NOT NULL,
    language TEXT NOT NULL,
    role INTEGER NOT NULL,
    oidc_subject TEXT UNIQUE,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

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

CREATE TABLE password_resets(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    expires_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

-- bsql:create_fts5_table users, first_name, last_name, email
-- bsql:create_fts5_table sessions, ip_address, ip_country, ip_city, client_name, client_os
