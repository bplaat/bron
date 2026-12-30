-- Sessions of OIDC users keep a refresh token, to check them with the provider every day. Older
-- sessions of OIDC users have none, so like other unchecked sessions they end 2 weeks after login
ALTER TABLE sessions ADD COLUMN oidc_refresh_token TEXT;
ALTER TABLE sessions ADD COLUMN oidc_checked_at INTEGER;
UPDATE sessions SET expires_at = MIN(expires_at, created_at + 14 * 24 * 60 * 60)
    WHERE user_id IN (SELECT id FROM users WHERE oidc_subject IS NOT NULL);
