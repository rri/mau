-- no-transaction
-- A published item can be "shelved" (unfinished books not being read) or
-- one of the reader's libraries. One of each per reader, counting each tag
-- and each library separately. The kind check widens, so the table is
-- rebuilt (nothing refers to it).
PRAGMA foreign_keys = OFF;
BEGIN;
CREATE TABLE publications_new (
    id              TEXT PRIMARY KEY NOT NULL,
    user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind            TEXT NOT NULL
        CHECK (kind IN ('active', 'shelved', 'finished', 'catalog', 'library', 'tag')),
    tag             TEXT,
    library_id      TEXT REFERENCES libraries(id) ON DELETE CASCADE,
    include_ratings INTEGER NOT NULL DEFAULT 0,
    include_notes   INTEGER NOT NULL DEFAULT 0,
    token           TEXT NOT NULL UNIQUE,
    created_at      INTEGER NOT NULL
) STRICT;
INSERT INTO publications_new (id, user_id, kind, tag, include_ratings, include_notes, token, created_at)
    SELECT id, user_id, kind, tag, include_ratings, include_notes, token, created_at FROM publications;
DROP TABLE publications;
ALTER TABLE publications_new RENAME TO publications;
CREATE UNIQUE INDEX publications_user
    ON publications(user_id, kind, COALESCE(tag, ''), COALESCE(library_id, ''));
COMMIT;
PRAGMA foreign_keys = ON;
