-- The browsers and apps of a user that can receive drops, with their push token
CREATE TABLE devices(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    name TEXT NOT NULL,
    platform INTEGER NOT NULL,
    push_token TEXT UNIQUE,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

CREATE INDEX devices_user_id ON devices(user_id);

-- Files and texts sent to a user or one of their devices, the files are stored in DATA_PATH/drops
CREATE TABLE drops(
    id BLOB PRIMARY KEY,
    sender_id BLOB NOT NULL,
    sender_device_id BLOB,
    recipient_id BLOB NOT NULL,
    recipient_device_id BLOB,
    name TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size INTEGER NOT NULL,
    text TEXT,
    expires_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (sender_id) REFERENCES users(id) ON DELETE CASCADE,
    FOREIGN KEY (sender_device_id) REFERENCES devices(id) ON DELETE SET NULL,
    FOREIGN KEY (recipient_id) REFERENCES users(id) ON DELETE CASCADE,
    FOREIGN KEY (recipient_device_id) REFERENCES devices(id) ON DELETE CASCADE
) STRICT;

CREATE INDEX drops_sender_id ON drops(sender_id);
CREATE INDEX drops_recipient_id ON drops(recipient_id);
