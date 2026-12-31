-- Notes get a background color, archived notes are never pinned
ALTER TABLE notes ADD COLUMN color INTEGER NOT NULL DEFAULT 0;
UPDATE notes SET is_pinned = 0 WHERE is_archived = 1;
