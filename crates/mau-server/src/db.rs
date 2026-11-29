//! SQLite connection pool and migrations.

use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, Result};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

/// Opens (creating if needed) the database at `path` and runs migrations.
pub async fn open(path: &Path) -> Result<SqlitePool> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await
        .with_context(|| format!("opening database {}", path.display()))?;
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("running database migrations")?;
    Ok(pool)
}

#[cfg(test)]
mod tests {
    use sqlx::sqlite::SqlitePoolOptions;

    /// Migration 12 renames `shares:*` to `publishing:*` in permissions
    /// already given, so connected apps and tokens keep what they had, and
    /// allows one published item of each kind (and tag) per person.
    #[tokio::test]
    async fn publishing_migration_renames_stored_scopes() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let migrator = sqlx::migrate!("./migrations");
        migrator.run_to(11, &pool).await.unwrap();
        for q in [
            "INSERT INTO users (id, username, display_name, time_zone, created_at) VALUES ('u', 'rri', 'R', 'UTC', 0)",
            "INSERT INTO oauth_clients (id, origin, first_seen) VALUES ('https://app.example', 'https://app.example', 0)",
            "INSERT INTO oauth_grants (id, user_id, client_id, scopes, created_at) VALUES ('g', 'u', 'https://app.example', 'books:read shares:read shares:write', 0)",
            "INSERT INTO api_tokens (id, user_id, kind, token_hash, hint, scopes, created_at) VALUES ('t', 'u', 'personal', 'h', 'mau_pat_x', 'shares:read notes:read', 0)",
            "INSERT INTO shares (id, user_id, kind, include_ratings, token, created_at) VALUES ('s', 'u', 'finished', 1, 'tok', 0)",
            // A duplicate the old check-then-insert could let through.
            "INSERT INTO shares (id, user_id, kind, include_ratings, token, created_at) VALUES ('s2', 'u', 'finished', 0, 'tok2', 1)",
            "INSERT INTO shares (id, user_id, kind, tag, include_ratings, token, created_at) VALUES ('s3', 'u', 'tag', 'sf', 0, 'tok3', 2)",
        ] {
            sqlx::query(q).execute(&pool).await.unwrap();
        }
        migrator.run(&pool).await.unwrap();
        let grant: String = sqlx::query_scalar("SELECT scopes FROM oauth_grants")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(grant, "books:read publishing:read publishing:write");
        let token: String = sqlx::query_scalar("SELECT scopes FROM api_tokens")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(token, "publishing:read notes:read");
        let rows: Vec<(String, bool, bool)> = sqlx::query_as(
            "SELECT token, include_ratings, include_notes FROM publications ORDER BY created_at",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            rows,
            [("tok".into(), true, false), ("tok3".into(), false, false)],
            "the first of a duplicate pair is kept"
        );
        // And no second one can be made.
        let dup = sqlx::query("INSERT INTO publications (id, user_id, kind, tag, include_ratings, token, created_at) VALUES ('s4', 'u', 'tag', 'sf', 0, 'tok4', 3)")
            .execute(&pool)
            .await;
        assert!(
            dup.unwrap_err()
                .as_database_error()
                .unwrap()
                .is_unique_violation()
        );
    }

    /// Migration 13 puts every reader's books in a Personal Library (their
    /// default), copies in its holdings, manual entries in the library,
    /// and loses nothing: rows, values, foreign keys.
    #[tokio::test]
    async fn libraries_migration_keeps_every_book_and_its_history() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&pool)
            .await
            .unwrap();
        let migrator = sqlx::migrate!("./migrations");
        migrator.run_to(12, &pool).await.unwrap();
        for q in [
            "INSERT INTO users (id, username, display_name, time_zone, created_at) VALUES ('u1', 'rri', 'R', 'UTC', 5), ('u2', 'juno', 'J', 'UTC', 6)",
            "INSERT INTO works (id, title, owner_id, suggested, created_at, seq) VALUES ('w', 'Piranesi', NULL, 0, 0, 0), ('m', 'Recipes', 'u1', 1, 0, 0)",
            "INSERT INTO editions (id, work_id, owner_id, seq) VALUES ('e', 'w', NULL, 0), ('me', 'm', 'u1', 0), ('pe', 'w', 'u1', 0)",
            // rri: Piranesi (live, with a copy and a removed copy), the
            // manual entry; juno: Piranesi removed, with its old copy.
            "INSERT INTO books (id, user_id, work_id, rank, rating, notes, added_at, deleted, clock, seq) VALUES
                ('b1', 'u1', 'w', 'V', 4, 'kind', 7, 0, '{\"rank\":\"h\"}', 9),
                ('b2', 'u1', 'm', 'W', 0, '', 8, 0, '{}', 9),
                ('b3', 'u2', 'w', 'V', 0, '', 8, 1, '{}', 3),
                ('b4', 'u1', 'w', 'X', 0, 'later notes', 10, 0, '{\"rating\":\"z\",\"notes\":\"z\"}', 9)",
            // b4: Piranesi again (two devices offline), with a later empty
            // rating that mustn't erase b1's, and later notes that win.
            "UPDATE books SET active = 1 WHERE id = 'b4'",
            "INSERT INTO copies (id, book_id, user_id, format, location, edition_id, deleted, clock, seq) VALUES
                ('k1', 'b1', 'u1', 'Hardcover', 'Hall', 'pe', 0, '{}', 9),
                ('k2', 'b1', 'u1', 'Ebook', '', NULL, 1, '{}', 9),
                ('k3', 'b3', 'u2', 'Paperback', '', NULL, 1, '{}', 3),
                ('k4', 'b4', 'u1', 'Paperback', 'Bedside', NULL, 0, '{}', 9)",
            "INSERT INTO book_tags (book_id, user_id, tag, present, clock, seq) VALUES ('b1', 'u1', 'sf', 1, 'h', 9), ('b4', 'u1', 'fav', 1, 'h', 9)",
            "INSERT INTO readings (id, book_id, user_id, started_on, total, pos, seq) VALUES ('r', 'b1', 'u1', '2026-10-01', 245, 100, 9), ('r4', 'b4', 'u1', '2026-11-01', 245, 10, 9)",
        ] {
            sqlx::query(q).execute(&pool).await.unwrap();
        }
        migrator.run(&pool).await.unwrap();

        let fk: Vec<(String,)> = sqlx::query_as("SELECT \"table\" FROM pragma_foreign_key_check")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert!(fk.is_empty(), "{fk:?}");
        let on: bool = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(on, "foreign keys are back on");
        // Each reader: one Personal Library, theirs alone, their default.
        let libs: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT u.username, l.name, l.created_at FROM users u JOIN libraries l ON l.id = u.default_library_id
             JOIN library_owners o ON o.library_id = l.id AND o.user_id = u.id ORDER BY u.username",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            libs,
            [
                ("juno".into(), "Personal Library".into(), 6),
                ("rri".into(), "Personal Library".into(), 5)
            ]
        );
        // Books are as they were, but the duplicate: merged into the first,
        // which keeps its rating (the duplicate's was only a default) and its
        // place, and takes the later notes, active, readings and tags.
        let books: Vec<(String, String, bool, i64, String, bool, Option<String>)> = sqlx::query_as(
            "SELECT id, rank, active, rating, notes, deleted, merged_into FROM books ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            books,
            [
                (
                    "b1".into(),
                    "V".into(),
                    true,
                    4,
                    "later notes".into(),
                    false,
                    None
                ),
                ("b2".into(), "W".into(), false, 0, "".into(), false, None),
                ("b3".into(), "V".into(), false, 0, "".into(), true, None),
                (
                    "b4".into(),
                    "X".into(),
                    true,
                    0,
                    "".into(),
                    true,
                    Some("b1".into())
                )
            ]
        );
        let moved: Vec<(String, String)> =
            sqlx::query_as("SELECT id, book_id FROM readings ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            moved,
            [("r".into(), "b1".into()), ("r4".into(), "b1".into())]
        );
        let tags: Vec<(String, String, bool)> =
            sqlx::query_as("SELECT book_id, tag, present FROM book_tags ORDER BY book_id, tag")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            tags,
            [
                ("b1".into(), "fav".into(), true),
                ("b1".into(), "sf".into(), true),
                ("b4".into(), "fav".into(), false)
            ]
        );
        let one_per_work = sqlx::query(
            "INSERT INTO books (id, user_id, work_id, rank, added_at, seq) VALUES ('b5', 'u1', 'w', 'V', 0, 0)",
        )
        .execute(&pool)
        .await;
        assert!(
            one_per_work
                .unwrap_err()
                .as_database_error()
                .unwrap()
                .is_unique_violation()
        );
        let held: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT u.username, h.work_id, h.added_at FROM holdings h
             JOIN users u ON u.default_library_id = h.library_id ORDER BY u.username, h.work_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            held,
            [("rri".into(), "m".into(), 8), ("rri".into(), "w".into(), 7)]
        );
        // Copies of live books are in the holding, removed ones too; a
        // removed book's went with it.
        let copies: Vec<(String, String, bool, Option<String>)> = sqlx::query_as(
            "SELECT c.id, h.work_id, c.deleted, c.edition_id FROM copies c JOIN holdings h ON h.id = c.holding_id ORDER BY c.id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            copies,
            [
                ("k1".into(), "w".into(), false, Some("pe".into())),
                ("k2".into(), "w".into(), true, None),
                ("k4".into(), "w".into(), false, None)
            ]
        );
        // The manual entry and private editions belong to rri's library;
        // rri entered them; the suggestion stands.
        let entry: (String, String, bool) = sqlx::query_as(
            "SELECT l.name, w.added_by, w.suggested FROM works w JOIN libraries l ON l.id = w.library_id WHERE w.id = 'm'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(entry, ("Personal Library".into(), "u1".into(), true));
        let editions: Vec<(String, bool)> = sqlx::query_as(
            "SELECT e.id, e.library_id = (SELECT default_library_id FROM users WHERE id = 'u1') FROM editions e
             WHERE e.library_id IS NOT NULL ORDER BY e.id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(editions, [("me".into(), true), ("pe".into(), true)]);
        let shared: (Option<String>, Option<String>) = sqlx::query_as(
            "SELECT w.library_id, e.library_id FROM works w JOIN editions e ON e.id = 'e' WHERE w.id = 'w'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(shared, (None, None));
        let rest: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM book_tags), (SELECT COUNT(*) FROM readings)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(rest, (3, 2));
    }
}
