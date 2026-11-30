-- Invites to co-own a library: a link each, with a note saying who it's
-- for. One use; good for 7 days; revocable; declining it ends it too.
CREATE TABLE library_invites (
    id          TEXT PRIMARY KEY NOT NULL,
    library_id  TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    token       TEXT NOT NULL UNIQUE,
    note        TEXT NOT NULL,
    created_by  TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_at  INTEGER NOT NULL,
    expires_at  INTEGER NOT NULL,
    state       TEXT NOT NULL DEFAULT 'pending'
        CHECK (state IN ('pending', 'accepted', 'declined', 'revoked')),
    answered_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    answered_at INTEGER
) STRICT;
CREATE INDEX library_invites_library ON library_invites(library_id, created_at);
