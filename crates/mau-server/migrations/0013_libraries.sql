-- no-transaction
-- Catalog and Library.
--
-- A library holds books and has one or more owners, all equals. A reader's
-- Catalog is one item per book (`books`, as before: their place in Reading,
-- active, rating, notes, edited details, tags, readings), and each item is
-- in one or more of the libraries they own: wherever a library they own
-- holds its work (`holdings`). Copies belong to a library's holding, so the
-- copies a household owns stay with the household's library. Every reader
-- has a default library, where new books go: until more exist, the
-- "Personal Library" made for each reader here.
--
-- Manual entries (private works and editions) belong to the library they
-- were entered into, not to a person: whoever owns a library holding the
-- work sees it. Who entered it is kept for the admin's review queue.
--
-- Copies, works and editions are rebuilt (SQLite can't drop a column with
-- a foreign key), so foreign keys are off meanwhile: dropping the old
-- tables must not cascade into books, readings and the rest. Hence no
-- transaction from sqlx; this file makes its own.

PRAGMA foreign_keys = OFF;
BEGIN;

CREATE TABLE libraries (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    seq        INTEGER NOT NULL
) STRICT;

CREATE TABLE library_owners (
    library_id TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    added_at   INTEGER NOT NULL,
    PRIMARY KEY (library_id, user_id)
) STRICT;
CREATE INDEX library_owners_user ON library_owners(user_id);

-- One of the reader's own libraries.
ALTER TABLE users ADD COLUMN default_library_id TEXT REFERENCES libraries(id) ON DELETE SET NULL;

-- Each reader's Personal Library.
CREATE TEMP TABLE personal AS
    SELECT id AS user_id, lower(hex(randomblob(16))) AS library_id, created_at FROM users;
INSERT INTO libraries (id, name, created_at, seq)
    SELECT library_id, 'Personal Library', created_at, 0 FROM temp.personal;
INSERT INTO library_owners (library_id, user_id, added_at)
    SELECT library_id, user_id, created_at FROM temp.personal;
UPDATE users SET default_library_id =
    (SELECT library_id FROM temp.personal p WHERE p.user_id = users.id);

-- What each library holds: a work, once (while it's held).
CREATE TABLE holdings (
    id         TEXT PRIMARY KEY NOT NULL,
    library_id TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    work_id    TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    added_at   INTEGER NOT NULL,
    deleted    INTEGER NOT NULL DEFAULT 0,
    seq        INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX holdings_held ON holdings(library_id, work_id) WHERE deleted = 0;
CREATE INDEX holdings_work ON holdings(work_id);
-- Every book on a reader's list is held by their Personal Library.
INSERT INTO holdings (id, library_id, work_id, added_at, seq)
    SELECT lower(hex(randomblob(16))), p.library_id, b.work_id, MIN(b.added_at), MAX(b.seq)
    FROM books b JOIN temp.personal p ON p.user_id = b.user_id
    WHERE b.deleted = 0
    GROUP BY p.library_id, b.work_id;

-- Copies belong to a holding. Copies of removed books went with them.
CREATE TABLE copies_new (
    id         TEXT PRIMARY KEY NOT NULL,
    holding_id TEXT NOT NULL REFERENCES holdings(id) ON DELETE CASCADE,
    format     TEXT NOT NULL,
    location   TEXT NOT NULL DEFAULT '',
    edition_id TEXT REFERENCES editions(id) ON DELETE SET NULL,
    deleted    INTEGER NOT NULL DEFAULT 0,
    clock      TEXT NOT NULL DEFAULT '{}',
    seq        INTEGER NOT NULL
) STRICT;
INSERT INTO copies_new (id, holding_id, format, location, edition_id, deleted, clock, seq)
    SELECT c.id, h.id, c.format, c.location, c.edition_id, c.deleted, c.clock, c.seq
    FROM copies c
    JOIN books b ON b.id = c.book_id AND b.deleted = 0
    JOIN temp.personal p ON p.user_id = b.user_id
    JOIN holdings h ON h.library_id = p.library_id AND h.work_id = b.work_id;

-- Works: a manual entry belongs to a library (NULL: the shared catalog).
CREATE TABLE works_new (
    id          TEXT PRIMARY KEY NOT NULL,
    title       TEXT NOT NULL,
    first_year  INTEGER,
    cover       TEXT,                      -- cover hash, see covers.rs
    library_id  TEXT REFERENCES libraries(id) ON DELETE CASCADE, -- NULL: shared
    added_by    TEXT REFERENCES users(id) ON DELETE SET NULL,    -- who entered it
    suggested   INTEGER NOT NULL DEFAULT 0, -- asked to be shared
    source      TEXT,                      -- provider name, e.g. openlibrary
    source_id   TEXT,                      -- provider's ID for the work
    created_at  INTEGER NOT NULL,
    seq         INTEGER NOT NULL
) STRICT;
INSERT INTO works_new (id, title, first_year, cover, library_id, added_by, suggested, source, source_id, created_at, seq)
    SELECT w.id, w.title, w.first_year, w.cover, p.library_id, w.owner_id, w.suggested, w.source, w.source_id, w.created_at, w.seq
    FROM works w LEFT JOIN temp.personal p ON p.user_id = w.owner_id;

CREATE TABLE editions_new (
    id         TEXT PRIMARY KEY NOT NULL,
    work_id    TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    publisher  TEXT,
    binding    TEXT,                       -- Hardcover, Paperback, Ebook, Audiobook
    year       INTEGER,
    isbn13     TEXT,
    pages      INTEGER,                    -- catalog's page count (a hint only)
    cover      TEXT,
    library_id TEXT REFERENCES libraries(id) ON DELETE CASCADE, -- NULL: shared
    source     TEXT,
    source_id  TEXT,
    seq        INTEGER NOT NULL
) STRICT;
INSERT INTO editions_new (id, work_id, publisher, binding, year, isbn13, pages, cover, library_id, source, source_id, seq)
    SELECT e.id, e.work_id, e.publisher, e.binding, e.year, e.isbn13, e.pages, e.cover, p.library_id, e.source, e.source_id, e.seq
    FROM editions e LEFT JOIN temp.personal p ON p.user_id = e.owner_id;

DROP TABLE copies;
DROP TABLE editions;
DROP TABLE works;
ALTER TABLE works_new RENAME TO works;
ALTER TABLE editions_new RENAME TO editions;
ALTER TABLE copies_new RENAME TO copies;

CREATE INDEX works_source ON works(source, source_id);
CREATE INDEX works_library ON works(library_id);
CREATE INDEX works_seq ON works(seq);
CREATE INDEX editions_work ON editions(work_id);
CREATE INDEX editions_isbn ON editions(isbn13);
CREATE INDEX editions_seq ON editions(seq);
CREATE INDEX copies_holding ON copies(holding_id);
CREATE INDEX copies_seq ON copies(seq);

-- One item per book in a reader's catalog. Two devices adding the same
-- book offline could make two; they're merged into the earlier one (its
-- place in Reading stays): readings and tags move over, and of the other
-- fields, what was set on a duplicate (a rating, notes, active, edited
-- details) comes along where it's the later change. A merged item stays as
-- a removed one that points at the survivor, so devices drop it and its
-- later changes reach the survivor. Copies are the library's already.
ALTER TABLE books ADD COLUMN merged_into TEXT;
CREATE TEMP TABLE merges AS
    SELECT b.id AS dup,
           (SELECT k.id FROM books k WHERE k.user_id = b.user_id AND k.work_id = b.work_id AND k.deleted = 0
            ORDER BY k.added_at, k.id LIMIT 1) AS keep
    FROM books b WHERE b.deleted = 0;
DELETE FROM temp.merges WHERE dup = keep;
-- A change number for what's merged, if anything is.
UPDATE sync_seq SET n = n + 1 WHERE EXISTS (SELECT 1 FROM temp.merges);
-- For a field `f`, the latest value set (not a default) in an item's group.
UPDATE books SET
    active = (SELECT MAX(x.active) FROM books x WHERE x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id)),
    rating = COALESCE((SELECT x.rating FROM books x WHERE (x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id)) AND x.rating > 0
                       ORDER BY COALESCE(json_extract(x.clock, '$.rating'), '') DESC LIMIT 1), 0),
    notes = COALESCE((SELECT x.notes FROM books x WHERE (x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id)) AND x.notes != ''
                      ORDER BY COALESCE(json_extract(x.clock, '$.notes'), '') DESC LIMIT 1), ''),
    title_override = (SELECT x.title_override FROM books x WHERE (x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id)) AND x.title_override IS NOT NULL
                      ORDER BY COALESCE(json_extract(x.clock, '$.title_override'), '') DESC LIMIT 1),
    authors_override = (SELECT x.authors_override FROM books x WHERE (x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id)) AND x.authors_override IS NOT NULL
                        ORDER BY COALESCE(json_extract(x.clock, '$.authors_override'), '') DESC LIMIT 1),
    cover_override = (SELECT x.cover_override FROM books x WHERE (x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id)) AND x.cover_override IS NOT NULL
                      ORDER BY COALESCE(json_extract(x.clock, '$.cover_override'), '') DESC LIMIT 1),
    -- Each field's clock: the latest in the group, so later edits still win.
    clock = json_object(
        'rank', COALESCE(json_extract(clock, '$.rank'), ''),
        'active', (SELECT MAX(COALESCE(json_extract(x.clock, '$.active'), '')) FROM books x WHERE x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id)),
        'rating', (SELECT MAX(COALESCE(json_extract(x.clock, '$.rating'), '')) FROM books x WHERE x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id)),
        'notes', (SELECT MAX(COALESCE(json_extract(x.clock, '$.notes'), '')) FROM books x WHERE x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id)),
        'title_override', (SELECT MAX(COALESCE(json_extract(x.clock, '$.title_override'), '')) FROM books x WHERE x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id)),
        'authors_override', (SELECT MAX(COALESCE(json_extract(x.clock, '$.authors_override'), '')) FROM books x WHERE x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id)),
        'cover_override', (SELECT MAX(COALESCE(json_extract(x.clock, '$.cover_override'), '')) FROM books x WHERE x.id = books.id OR x.id IN (SELECT dup FROM temp.merges WHERE keep = books.id))),
    seq = (SELECT n FROM sync_seq)
WHERE id IN (SELECT keep FROM temp.merges);
UPDATE readings SET book_id = (SELECT keep FROM temp.merges WHERE dup = readings.book_id), seq = (SELECT n FROM sync_seq)
WHERE book_id IN (SELECT dup FROM temp.merges);
INSERT INTO book_tags (book_id, user_id, tag, present, clock, seq)
    SELECT m.keep, t.user_id, t.tag, t.present, t.clock, (SELECT n FROM sync_seq)
    FROM book_tags t JOIN temp.merges m ON m.dup = t.book_id WHERE true
    ON CONFLICT(book_id, tag) DO UPDATE SET present = excluded.present, clock = excluded.clock, seq = excluded.seq
    WHERE excluded.clock > book_tags.clock;
UPDATE book_tags SET present = 0, seq = (SELECT n FROM sync_seq) WHERE book_id IN (SELECT dup FROM temp.merges);
UPDATE books SET deleted = 1, notes = '', rating = 0, seq = (SELECT n FROM sync_seq),
    merged_into = (SELECT keep FROM temp.merges WHERE dup = books.id)
WHERE id IN (SELECT dup FROM temp.merges);
DROP TABLE temp.merges;
CREATE UNIQUE INDEX books_one_per_work ON books(user_id, work_id) WHERE deleted = 0;

-- Every new reader gets a Personal Library, their default.
CREATE TRIGGER users_personal_library AFTER INSERT ON users
BEGIN
    INSERT INTO libraries (id, name, created_at, seq)
        VALUES (lower(hex(randomblob(16))), 'Personal Library', NEW.created_at, 0);
    INSERT INTO library_owners (library_id, user_id, added_at)
        VALUES ((SELECT id FROM libraries WHERE rowid = last_insert_rowid()), NEW.id, NEW.created_at);
    UPDATE users SET default_library_id =
        (SELECT library_id FROM library_owners WHERE user_id = NEW.id)
        WHERE id = NEW.id;
END;

-- A library nobody owns any more goes, with its holdings and copies.
CREATE TRIGGER library_owners_last_out AFTER DELETE ON library_owners
WHEN NOT EXISTS (SELECT 1 FROM library_owners WHERE library_id = OLD.library_id)
BEGIN
    DELETE FROM libraries WHERE id = OLD.library_id;
END;

-- A manual entry still held by another library passes to it rather than
-- going with the library it was entered into (an edition, to a library
-- with a copy of it).
CREATE TRIGGER libraries_hand_on_entries BEFORE DELETE ON libraries
BEGIN
    UPDATE works SET library_id = (
        SELECT h.library_id FROM holdings h
        WHERE h.work_id = works.id AND h.deleted = 0 AND h.library_id != OLD.id
        ORDER BY h.added_at LIMIT 1)
    WHERE library_id = OLD.id AND EXISTS (
        SELECT 1 FROM holdings h WHERE h.work_id = works.id AND h.deleted = 0 AND h.library_id != OLD.id);
    -- A handed-on entry's editions go with it.
    UPDATE editions SET library_id = (SELECT w.library_id FROM works w WHERE w.id = editions.work_id)
    WHERE library_id = OLD.id AND EXISTS (
        SELECT 1 FROM works w WHERE w.id = editions.work_id AND w.library_id IS NOT NULL AND w.library_id != OLD.id);
    UPDATE editions SET library_id = (
        SELECT h.library_id FROM copies c JOIN holdings h ON h.id = c.holding_id
        WHERE c.edition_id = editions.id AND c.deleted = 0 AND h.library_id != OLD.id
        ORDER BY h.added_at LIMIT 1)
    WHERE library_id = OLD.id AND EXISTS (
        SELECT 1 FROM copies c JOIN holdings h ON h.id = c.holding_id
        WHERE c.edition_id = editions.id AND c.deleted = 0 AND h.library_id != OLD.id);
END;

DROP TABLE temp.personal;
COMMIT;
PRAGMA foreign_keys = ON;
