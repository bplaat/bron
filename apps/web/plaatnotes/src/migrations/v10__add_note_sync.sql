-- The server time of the last change of a note, which syncing clients ask for. Imported notes keep
-- their older edit time in updated_at, so that can't be used
ALTER TABLE notes ADD COLUMN changed_at INTEGER NOT NULL DEFAULT 0;
UPDATE notes SET changed_at = unixepoch();

CREATE INDEX notes_user_id_changed_at ON notes(user_id, changed_at);

CREATE TRIGGER notes_changed_after_insert AFTER INSERT ON notes BEGIN
    UPDATE notes SET changed_at = unixepoch() WHERE id = NEW.id;
END;

-- Positions are not a change, syncing clients get the order of all notes every time
CREATE TRIGGER notes_changed_after_update
AFTER UPDATE OF user_id, title, body, color, is_pinned, is_archived, is_trashed, updated_at ON notes BEGIN
    UPDATE notes SET changed_at = unixepoch() WHERE id = NEW.id;
END;

-- Tombstones of deleted notes, so offline clients sync deletions
CREATE TABLE deletions(
    id BLOB PRIMARY KEY,
    user_id BLOB NOT NULL,
    deleted_at INTEGER NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) STRICT;

CREATE INDEX deletions_user_id_deleted_at ON deletions(user_id, deleted_at);
