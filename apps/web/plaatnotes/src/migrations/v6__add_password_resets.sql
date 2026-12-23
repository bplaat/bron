-- Only the hashes of session tokens are stored from now on. The existing sessions end and stay as
-- history, so everybody logs in again
UPDATE sessions SET token = hex(id), expires_at = MIN(expires_at, unixepoch());
ALTER TABLE sessions RENAME COLUMN token TO token_hash;
CREATE UNIQUE INDEX sessions_token_hash ON sessions(token_hash);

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
