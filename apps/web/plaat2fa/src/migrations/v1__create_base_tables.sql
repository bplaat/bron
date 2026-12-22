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
    token TEXT NOT NULL,
    ip_address TEXT NOT NULL,
    ip_latitude REAL,
    ip_longitude REAL,
    ip_country TEXT,
    ip_city TEXT,
    client_name TEXT,
    client_version TEXT,
    client_os TEXT,
    expires_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

CREATE TABLE groups(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    name TEXT NOT NULL,
    position INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

CREATE TABLE accounts(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    group_id BLOB,
    otp_type INTEGER NOT NULL,
    service TEXT NOT NULL,
    account TEXT NOT NULL,
    secret TEXT NOT NULL,
    algorithm INTEGER NOT NULL,
    digits INTEGER NOT NULL,
    period INTEGER NOT NULL,
    counter INTEGER NOT NULL,
    icon TEXT,
    position INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
    FOREIGN KEY (group_id) REFERENCES groups(id) ON DELETE SET NULL
) STRICT;

-- Tombstones of deleted groups and accounts, so offline clients sync deletions
CREATE TABLE deletions(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    deleted_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;
